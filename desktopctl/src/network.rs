//! NetworkManager link details, enterprise Wi-Fi and link diagnostics for the shell.

use crate::{Result, cmd};
use clap::Subcommand;
use futures_util::StreamExt;
use serde::Serialize;
use std::{
    collections::HashMap,
    fs, io,
    net::Ipv4Addr,
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::{io::AsyncWriteExt, net::UdpSocket, process::Command, time::timeout};
use zbus::{ObjectPath, OwnedObjectPath, OwnedVariant, Variant};

const INTERNET: &str = "1.1.1.1";
const DOWNLOAD_URL: &str = "https://speed.cloudflare.com/__down?bytes=25000000";
const UPLOAD_URL: &str = "https://speed.cloudflare.com/__up";
const UPLOAD_BYTES: usize = 10 * 1024 * 1024;
const ACTIVATION_TIMEOUT: Duration = Duration::from_secs(90);
const DNS_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Subcommand)]
pub(crate) enum NetworkCommand {
    /// Print a device's connection, addresses and link as JSON.
    Status { device: String },
    /// Override a connection's DNS server; `auto` restores the network's own.
    Dns {
        uuid: String,
        device: String,
        server: String,
    },
    /// Join a WPA-Enterprise network, reading the password from stdin.
    JoinEnterprise {
        device: String,
        ssid: String,
        identity: String,
    },
    /// Measure latency to the gateway, the internet and the resolver, as JSON.
    Probe,
    /// Measure throughput, and latency under that load, as JSON.
    SpeedTest,
}

pub(crate) fn run(command: NetworkCommand) -> Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            match command {
                NetworkCommand::Status { device } => print_json(&status(&device).await?),
                NetworkCommand::Dns {
                    uuid,
                    device,
                    server,
                } => set_dns(&uuid, &device, &server),
                NetworkCommand::JoinEnterprise {
                    device,
                    ssid,
                    identity,
                } => join_enterprise(&device, &ssid, &identity).await,
                NetworkCommand::Probe => print_json(&probe().await),
                NetworkCommand::SpeedTest => print_json(&speed_test().await),
            }
        })
}

fn print_json(value: &impl Serialize) -> Result<()> {
    println!("{}", serde_json::to_string(value)?);
    Ok(())
}

// ── NetworkManager ───────────────────────────────────────────────────────

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/org/freedesktop/NetworkManager"
)]
trait NetworkManager {
    fn get_device_by_ip_iface(&self, iface: &str) -> zbus::Result<OwnedObjectPath>;
    fn add_and_activate_connection(
        &self,
        connection: HashMap<&str, HashMap<&str, Variant<'_>>>,
        device: &ObjectPath<'_>,
        specific_object: &ObjectPath<'_>,
    ) -> zbus::Result<(OwnedObjectPath, OwnedObjectPath)>;
    #[zbus(property)]
    fn primary_connection(&self) -> zbus::Result<OwnedObjectPath>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.Device",
    default_service = "org.freedesktop.NetworkManager"
)]
trait Device {
    #[zbus(property)]
    fn interface(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn active_connection(&self) -> zbus::Result<OwnedObjectPath>;
    #[zbus(property)]
    fn ip4_config(&self) -> zbus::Result<OwnedObjectPath>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.Device.Wireless",
    default_service = "org.freedesktop.NetworkManager"
)]
trait Wireless {
    #[zbus(property)]
    fn active_access_point(&self) -> zbus::Result<OwnedObjectPath>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.AccessPoint",
    default_service = "org.freedesktop.NetworkManager"
)]
trait AccessPoint {
    #[zbus(property)]
    fn strength(&self) -> zbus::Result<u8>;
    /// MHz.
    #[zbus(property)]
    fn frequency(&self) -> zbus::Result<u32>;
    /// Kbit/s.
    #[zbus(property)]
    fn max_bitrate(&self) -> zbus::Result<u32>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.IP4Config",
    default_service = "org.freedesktop.NetworkManager"
)]
trait Ip4Config {
    #[zbus(property)]
    fn address_data(&self) -> zbus::Result<Vec<HashMap<String, OwnedVariant>>>;
    #[zbus(property)]
    fn gateway(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn nameserver_data(&self) -> zbus::Result<Vec<HashMap<String, OwnedVariant>>>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.Connection.Active",
    default_service = "org.freedesktop.NetworkManager"
)]
trait ActiveConnection {
    #[zbus(property)]
    fn id(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn uuid(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn devices(&self) -> zbus::Result<Vec<OwnedObjectPath>>;
    #[zbus(property(emits_changed_signal = "false"), name = "State")]
    fn current_state(&self) -> zbus::Result<u32>;
    #[zbus(signal)]
    fn state_changed(&self, state: u32, reason: u32) -> zbus::Result<()>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.Settings.Connection",
    default_service = "org.freedesktop.NetworkManager"
)]
trait Profile {
    fn delete(&self) -> zbus::Result<()>;
}

#[derive(Debug, Serialize)]
struct Link {
    device: String,
    connection: String,
    uuid: String,
    /// With its prefix length.
    address: Option<String>,
    gateway: Option<String>,
    dns: Vec<String>,
    duplex: Option<String>,
    wifi: Option<Wifi>,
}

#[derive(Debug, Serialize)]
struct Wifi {
    signal: u8,
    frequency_mhz: u32,
    channel: Option<u32>,
    rate_mbps: u32,
}

/// NetworkManager's spelling of a null object.
fn present(path: OwnedObjectPath) -> Option<OwnedObjectPath> {
    (path.as_str() != "/").then_some(path)
}

async fn status(device: &str) -> Result<Link> {
    let bus = zbus::Connection::system().await?;
    let device = NetworkManagerProxy::new(&bus)
        .await?
        .get_device_by_ip_iface(device)
        .await?;
    link(&bus, device).await
}

/// The link carrying the default route.
async fn primary_link(bus: &zbus::Connection) -> Result<Option<Link>> {
    let manager = NetworkManagerProxy::new(bus).await?;
    let Some(connection) = present(manager.primary_connection().await?) else {
        return Ok(None);
    };
    let devices = ActiveConnectionProxy::new(bus, connection)
        .await?
        .devices()
        .await?;
    match devices.into_iter().next() {
        Some(device) => Ok(Some(link(bus, device).await?)),
        None => Ok(None),
    }
}

async fn link(bus: &zbus::Connection, path: OwnedObjectPath) -> Result<Link> {
    let device = DeviceProxy::new(bus, path.clone()).await?;
    let mut link = Link {
        device: device.interface().await?,
        connection: String::new(),
        uuid: String::new(),
        address: None,
        gateway: None,
        dns: Vec::new(),
        duplex: None,
        wifi: wifi(bus, path).await?,
    };
    link.duplex = fs::read_to_string(format!("/sys/class/net/{}/duplex", link.device))
        .ok()
        .map(|duplex| duplex.trim().to_owned());
    if let Some(connection) = present(device.active_connection().await?) {
        let connection = ActiveConnectionProxy::new(bus, connection).await?;
        link.connection = connection.id().await?;
        link.uuid = connection.uuid().await?;
    }
    if let Some(config) = present(device.ip4_config().await?) {
        let config = Ip4ConfigProxy::new(bus, config).await?;
        link.address = config.address_data().await?.first().and_then(cidr);
        link.gateway = Some(config.gateway().await?).filter(|gateway| !gateway.is_empty());
        link.dns = config
            .nameserver_data()
            .await?
            .iter()
            .filter_map(address)
            .collect();
    }
    Ok(link)
}

/// `None` for a wired device or an unassociated radio.
async fn wifi(bus: &zbus::Connection, device: OwnedObjectPath) -> Result<Option<Wifi>> {
    let wireless = WirelessProxy::new(bus, device).await?;
    let Some(access_point) = wireless.active_access_point().await.ok().and_then(present) else {
        return Ok(None);
    };
    let access_point = AccessPointProxy::new(bus, access_point).await?;
    let frequency_mhz = access_point.frequency().await?;
    Ok(Some(Wifi {
        signal: access_point.strength().await?,
        frequency_mhz,
        channel: channel(frequency_mhz),
        rate_mbps: access_point.max_bitrate().await? / 1000,
    }))
}

fn address(entry: &HashMap<String, OwnedVariant>) -> Option<String> {
    entry.get("address")?.downcast_ref::<String>().ok()
}

fn cidr(entry: &HashMap<String, OwnedVariant>) -> Option<String> {
    let prefix = entry.get("prefix")?.downcast_ref::<u32>().ok()?;
    Some(format!("{}/{prefix}", address(entry)?))
}

fn channel(mhz: u32) -> Option<u32> {
    match mhz {
        2484 => Some(14),
        2412..=2472 => Some((mhz - 2407) / 5),
        5160..=5895 => Some((mhz - 5000) / 5),
        5935 => Some(2),
        5955..=7115 => Some((mhz - 5950) / 5),
        _ => None,
    }
}

/// Through nmcli: a D-Bus update rewrites the whole profile.
fn set_dns(uuid: &str, device: &str, server: &str) -> Result<()> {
    let (server, ignore_network) = match server {
        "auto" => ("", "no"),
        server => (server, "yes"),
    };
    cmd::run([
        "nmcli",
        "connection",
        "modify",
        "uuid",
        uuid,
        "ipv4.dns",
        server,
        "ipv4.ignore-auto-dns",
        ignore_network,
    ])?;
    cmd::run(["nmcli", "device", "reapply", device])
}

async fn join_enterprise(device: &str, ssid: &str, identity: &str) -> Result<()> {
    let mut password = String::new();
    io::stdin().read_line(&mut password)?;
    let password = password.trim_end_matches(['\r', '\n']);

    let bus = zbus::Connection::system().await?;
    let manager = NetworkManagerProxy::new(&bus).await?;
    let device = manager.get_device_by_ip_iface(device).await?;
    let (profile, connection) = manager
        .add_and_activate_connection(
            enterprise_profile(ssid, identity, password),
            &device,
            &ObjectPath::try_from("/")?,
        )
        .await?;

    let outcome = match timeout(ACTIVATION_TIMEOUT, activated(&bus, connection)).await {
        Ok(outcome) => outcome,
        Err(_) => Err(io::Error::other("the network did not answer in time").into()),
    };
    if outcome.is_err() {
        // A kept profile makes the network "known", so the shell would never ask again.
        ProfileProxy::new(&bus, profile).await?.delete().await?;
    }
    outcome
}

fn enterprise_profile<'a>(
    ssid: &'a str,
    identity: &'a str,
    password: &'a str,
) -> HashMap<&'a str, HashMap<&'a str, Variant<'a>>> {
    HashMap::from([
        (
            "connection",
            HashMap::from([
                ("id", Variant::from(ssid)),
                ("type", Variant::from("802-11-wireless")),
            ]),
        ),
        (
            "802-11-wireless",
            HashMap::from([("ssid", Variant::from(ssid.as_bytes().to_vec()))]),
        ),
        (
            "802-11-wireless-security",
            HashMap::from([("key-mgmt", Variant::from("wpa-eap"))]),
        ),
        (
            "802-1x",
            HashMap::from([
                ("eap", Variant::from(vec!["peap"])),
                ("phase2-auth", Variant::from("mschapv2")),
                ("identity", Variant::from(identity)),
                ("password", Variant::from(password)),
            ]),
        ),
    ])
}

async fn activated(bus: &zbus::Connection, connection: OwnedObjectPath) -> Result<()> {
    const ACTIVATED: u32 = 2;
    const DEACTIVATED: u32 = 4;

    let connection = ActiveConnectionProxy::new(bus, connection).await?;
    // Subscribed before the read, so no transition falls between them.
    let mut changes = connection.receive_state_changed().await?;
    let mut state = connection.current_state().await?;
    let mut reason = 0;
    loop {
        match state {
            ACTIVATED => return Ok(()),
            DEACTIVATED => return Err(io::Error::other(failure(reason)).into()),
            _ => {}
        }
        let change = changes
            .next()
            .await
            .ok_or_else(|| io::Error::other("NetworkManager went away"))?;
        let args = change.args()?;
        (state, reason) = (args.state, args.reason);
    }
}

/// NMActiveConnectionStateReason.
fn failure(reason: u32) -> String {
    match reason {
        6 => "the network did not answer in time".to_owned(),
        9 | 10 => "the network rejected the username or password".to_owned(),
        _ => format!("activation failed (NetworkManager reason {reason})"),
    }
}

// ── Diagnostics ──────────────────────────────────────────────────────────

/// Milliseconds and percent; `None` where nothing answered.
#[derive(Debug, Default, PartialEq, Serialize)]
struct Latency {
    average: Option<f64>,
    jitter: Option<f64>,
    loss: Option<f64>,
}

#[derive(Debug, Serialize)]
struct Probe {
    link: Option<Link>,
    gateway: Latency,
    internet: Latency,
    dns_ms: Option<f64>,
}

async fn probe() -> Probe {
    let link = current_link().await;
    let gateway = link.as_ref().and_then(|link| link.gateway.as_deref());
    let resolver = link
        .as_ref()
        .and_then(|link| link.dns.first())
        .map_or(INTERNET, String::as_str);
    let (gateway, internet, dns_ms) = tokio::join!(
        gateway_latency(gateway),
        latency(INTERNET),
        resolve(resolver)
    );
    Probe {
        gateway,
        internet,
        dns_ms,
        link,
    }
}

async fn current_link() -> Option<Link> {
    let bus = zbus::Connection::system().await.ok()?;
    primary_link(&bus).await.ok().flatten()
}

async fn gateway_latency(gateway: Option<&str>) -> Latency {
    match gateway {
        Some(gateway) => latency(gateway).await,
        None => Latency::default(),
    }
}

async fn latency(host: &str) -> Latency {
    let output = ping(host, 5, "0.2").output().await;
    output.map_or_else(
        |_| Latency::default(),
        |output| parse_ping(&String::from_utf8_lossy(&output.stdout)),
    )
}

/// Short flags are the only ones iputils and inetutils share.
fn ping(host: &str, count: u32, interval: &str) -> Command {
    let mut command = Command::new("ping");
    command
        .args(["-c", &count.to_string(), "-i", interval, "-W", "1", host])
        .stdin(Stdio::null())
        .kill_on_drop(true);
    command
}

/// The summary both pings end with, `… min/avg/max/<deviation> = a/b/c/d ms`.
fn parse_ping(output: &str) -> Latency {
    let mut latency = Latency::default();
    for line in output.lines() {
        if let Some((before, _)) = line.split_once("% packet loss") {
            latency.loss = before
                .rsplit([' ', ','])
                .next()
                .and_then(|loss| loss.parse().ok());
        } else if let Some((_, values)) = line
            .split_once(" = ")
            .filter(|(names, _)| names.contains("min/avg/max"))
        {
            let mut values = values
                .trim_end_matches(" ms")
                .split('/')
                .map(|value| value.parse().ok());
            latency.average = values.nth(1).flatten();
            latency.jitter = values.nth(1).flatten();
        }
    }
    latency
}

/// How long `server` takes to answer an A query for example.com, in milliseconds.
async fn resolve(server: &str) -> Option<f64> {
    const QUERY: &[u8] =
        b"\x51\x53\x01\x00\x00\x01\x00\x00\x00\x00\x00\x00\x07example\x03com\x00\x00\x01\x00\x01";

    let server: Ipv4Addr = server.parse().ok()?;
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
    socket.connect((server, 53)).await.ok()?;
    let started = Instant::now();
    socket.send(QUERY).await.ok()?;
    let mut answer = [0; 512];
    let received = timeout(DNS_TIMEOUT, socket.recv(&mut answer))
        .await
        .ok()?
        .ok()?;
    answer[..received]
        .starts_with(&QUERY[..2])
        .then(|| started.elapsed().as_secs_f64() * 1000.0)
}

#[derive(Debug, Serialize)]
struct SpeedTest {
    download_mbps: Option<f64>,
    upload_mbps: Option<f64>,
    idle_ms: Option<f64>,
    loaded_ms: Option<f64>,
}

async fn speed_test() -> SpeedTest {
    let gateway = current_link().await.and_then(|link| link.gateway);
    let idle_ms = gateway_latency(gateway.as_deref()).await.average;
    // Bufferbloat: this ping runs during the transfers, not around them.
    let load = gateway.and_then(|gateway| {
        ping(&gateway, 60, "0.5")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    });
    let download_mbps = transfer("%{speed_download}", &[DOWNLOAD_URL], &[]).await;
    let upload_mbps = transfer(
        "%{speed_upload}",
        &[
            "--data-binary",
            "@-",
            "--header",
            "Content-Type: application/octet-stream",
            UPLOAD_URL,
        ],
        &vec![0; UPLOAD_BYTES],
    )
    .await;
    SpeedTest {
        download_mbps,
        upload_mbps,
        idle_ms,
        loaded_ms: match load {
            Some(load) => finish_ping(load).await.average,
            None => None,
        },
    }
}

/// SIGINT makes ping print its summary early.
async fn finish_ping(ping: tokio::process::Child) -> Latency {
    if let Some(pid) = ping.id() {
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGINT) };
    }
    ping.wait_with_output().await.map_or_else(
        |_| Latency::default(),
        |output| parse_ping(&String::from_utf8_lossy(&output.stdout)),
    )
}

/// Mbit/s, or `None` when the transfer failed. A slow one cut short still counts.
async fn transfer(speed: &str, args: &[&str], body: &[u8]) -> Option<f64> {
    const TIMED_OUT: i32 = 28;

    let mut curl = Command::new("curl")
        .args(["--fail", "--silent", "--max-time", "15"])
        .args(["--output", "/dev/null", "--write-out", speed])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let mut stdin = curl.stdin.take().expect("piped stdin");
    let _ = stdin.write_all(body).await;
    drop(stdin);
    let output = curl.wait_with_output().await.ok()?;
    if !output.status.success() && output.status.code() != Some(TIMED_OUT) {
        return None;
    }
    let bytes_per_second: f64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .ok()?;
    Some(bytes_per_second * 8.0 / 1e6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_both_ping_implementations() {
        let inetutils = "--- 1.1.1.1 ping statistics ---\n\
            3 packets transmitted, 3 packets received, 0% packet loss\n\
            round-trip min/avg/max/stddev = 14.464/20.262/30.092/6.988 ms\n";
        assert_eq!(
            parse_ping(inetutils),
            Latency {
                average: Some(20.262),
                jitter: Some(6.988),
                loss: Some(0.0),
            }
        );

        let iputils = "5 packets transmitted, 4 received, 20% packet loss, time 804ms\n\
            rtt min/avg/max/mdev = 1.100/2.200/3.300/0.400 ms\n";
        assert_eq!(
            parse_ping(iputils),
            Latency {
                average: Some(2.2),
                jitter: Some(0.4),
                loss: Some(20.0),
            }
        );
    }

    #[test]
    fn a_silent_host_has_loss_but_no_latency() {
        assert_eq!(
            parse_ping("5 packets transmitted, 0 received, 100% packet loss, time 4100ms\n"),
            Latency {
                loss: Some(100.0),
                ..Latency::default()
            }
        );
        assert_eq!(parse_ping(""), Latency::default());
    }

    #[test]
    fn maps_frequencies_to_channels_in_every_band() {
        for (mhz, expected) in [
            (2412, Some(1)),
            (2472, Some(13)),
            (2484, Some(14)),
            (5180, Some(36)),
            (5785, Some(157)),
            (5935, Some(2)),
            (5955, Some(1)),
            (7115, Some(233)),
            (0, None),
        ] {
            assert_eq!(channel(mhz), expected, "{mhz} MHz");
        }
    }

    #[test]
    fn enterprise_ssid_is_sent_as_bytes() {
        let profile = enterprise_profile("café", "kevin", "secret");
        assert_eq!(
            profile["802-11-wireless"]["ssid"]
                .value_signature()
                .to_string(),
            "ay"
        );
        assert_eq!(profile["802-1x"]["eap"].value_signature().to_string(), "as");
    }
}
