//! Finds AirPods through BlueZ: cases in reach through a passive advertisement
//! monitor, and a connected pair, which gets an AAP channel ([[airpods]]).

use crate::{
    airpods::{self, Link, Nearby, NoiseMode, Reach},
    daemon::{bluez_objects_proxy, lock_mutex, server::Events},
    fs_util::{read_json_or_default, write_json},
    l2cap::Channel,
};
use futures_util::{FutureExt, StreamExt};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    io,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{Notify, watch},
    task::JoinHandle,
};
use zbus::{
    MatchRule, MessageStream, OwnedObjectPath, OwnedVariant,
    fdo::{ManagedObjects, ObjectManager},
};

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const MONITOR_MANAGER: &str = "org.bluez.AdvertisementMonitorManager1";
const MONITORS: &str = "/desktopctl/airpods";
const MONITOR: &str = "/desktopctl/airpods/proximity";
/// Signals arrive one property at a time; one look covers the burst.
const SETTLE: Duration = Duration::from_millis(150);
const RETRY: Duration = Duration::from_secs(30);
const ADMIT_SAMPLES: u8 = 2;

#[derive(Clone)]
pub struct AirPodsController {
    shared: Arc<Mutex<Shared>>,
    wake: Arc<Notify>,
    events: Events,
}

#[derive(Default)]
struct Shared {
    link: Option<Link>,
    channel: Option<Arc<Channel>>,
    /// Devices the monitor last reported in reach.
    near: HashSet<OwnedObjectPath>,
    nearby: Option<Nearby>,
    /// Consecutive near adverts above `floor`; stays at `ADMIT_SAMPLES` while in range.
    admitted: HashMap<OwnedObjectPath, u8>,
    monitor_released: bool,
    reach: Reach,
    published: Value,
}

impl Shared {
    fn status(&self) -> Value {
        serde_json::json!({ "link": self.link, "nearby": self.nearby, "reach": self.reach })
    }
}

impl AirPodsController {
    pub fn new(events: Events) -> Self {
        let reach = load_reach().unwrap_or_else(|error| {
            eprintln!("desktopctl: airpods: reading the reach setting: {error}");
            Reach::default()
        });
        Self {
            shared: Arc::new(Mutex::new(Shared {
                reach,
                ..Shared::default()
            })),
            wake: Arc::default(),
            events,
        }
    }

    pub fn status(&self) -> crate::Result<Value> {
        Ok(lock_mutex(&self.shared, "airpods state")?.status())
    }

    /// Settles when the pair echoes the setting, as `airpods.changed`.
    pub async fn set_noise(&self, mode: NoiseMode) -> crate::Result<Value> {
        self.send(&airpods::set_noise(mode)).await
    }

    pub async fn set_awareness(&self, enabled: bool) -> crate::Result<Value> {
        self.send(&airpods::set_awareness(enabled)).await
    }

    pub fn set_reach(&self, reach: Reach) -> crate::Result<Value> {
        write_json(&reach_path()?, &serde_json::json!({ "reach": reach }))?;
        self.update(|shared| shared.reach = reach);
        self.wake.notify_one();
        Ok(Value::Object(Default::default()))
    }

    async fn send(&self, packet: &[u8]) -> crate::Result<Value> {
        let channel = lock_mutex(&self.shared, "airpods state")?.channel.clone();
        let channel = channel.ok_or_else(|| io::Error::other("no AirPods are connected"))?;
        channel.send(packet).await?;
        Ok(Value::Object(Default::default()))
    }

    fn update(&self, change: impl FnOnce(&mut Shared)) {
        let Ok(mut shared) = lock_mutex(&self.shared, "airpods state") else {
            return;
        };
        change(&mut shared);
        let status = shared.status();
        if status != shared.published {
            shared.published = status.clone();
            self.events.publish("airpods.changed", status);
        }
    }

    fn take_monitor_released(&self) -> bool {
        lock_mutex(&self.shared, "airpods state")
            .map(|mut shared| std::mem::take(&mut shared.monitor_released))
            .unwrap_or(false)
    }
}

/// BlueZ calls this back: which proximity adverts are strong enough to count.
struct Monitor(AirPodsController);

#[zbus::interface(name = "org.bluez.AdvertisementMonitor1")]
impl Monitor {
    fn release(&self) {
        if let Ok(mut shared) = lock_mutex(&self.0.shared, "airpods state") {
            shared.monitor_released = true;
            shared.near.clear();
            shared.admitted.clear();
        }
        self.0.wake.notify_one();
    }

    fn activate(&self) {}

    fn device_found(&self, device: OwnedObjectPath) {
        self.near(device, true);
    }

    fn device_lost(&self, device: OwnedObjectPath) {
        self.near(device, false);
    }

    #[zbus(property, name = "Type")]
    fn kind(&self) -> &str {
        "or_patterns"
    }

    #[zbus(property)]
    fn patterns(&self) -> Vec<(u8, u8, Vec<u8>)> {
        let [low, high] = airpods::APPLE.to_le_bytes();
        vec![(0, 0xff, vec![low, high, airpods::PROXIMITY])]
    }

    // Roughly arm's length, as an iPhone shows its card.
    #[zbus(property, name = "RSSIHighThreshold")]
    fn rssi_high_threshold(&self) -> i16 {
        -60
    }

    #[zbus(property, name = "RSSIHighTimeout")]
    fn rssi_high_timeout(&self) -> u16 {
        1
    }

    #[zbus(property, name = "RSSILowThreshold")]
    fn rssi_low_threshold(&self) -> i16 {
        -80
    }

    #[zbus(property, name = "RSSILowTimeout")]
    fn rssi_low_timeout(&self) -> u16 {
        5
    }

    /// Every advert, so a lid closing or a pod leaving the case shows at once.
    #[zbus(property, name = "RSSISamplingPeriod")]
    fn rssi_sampling_period(&self) -> u16 {
        0
    }
}

impl Monitor {
    fn near(&self, device: OwnedObjectPath, found: bool) {
        if let Ok(mut shared) = lock_mutex(&self.0.shared, "airpods state") {
            match found {
                true => shared.near.insert(device),
                false => shared.near.remove(&device),
            };
        }
        self.0.wake.notify_one();
    }
}

#[zbus::proxy(
    interface = "org.bluez.AdvertisementMonitorManager1",
    default_service = "org.bluez"
)]
trait MonitorManager {
    fn register_monitor(&self, application: &zbus::ObjectPath<'_>) -> zbus::Result<()>;
}

pub async fn run(
    controller: AirPodsController,
    system_bus: Option<zbus::Connection>,
    mut shutdown: watch::Receiver<bool>,
    health: crate::daemon::SubsystemHealth,
) -> crate::Result<()> {
    let Some(connection) = system_bus else {
        health.set_degraded("airpods watcher", "system D-Bus unavailable");
        return Ok(());
    };
    let server = connection.object_server();
    server.at(MONITORS, ObjectManager).await?;
    server.at(MONITOR, Monitor(controller.clone())).await?;
    let bus = zbus::fdo::DBusProxy::new(&connection).await?;
    let bluez = bluez_objects_proxy(&connection).await?;
    let bluez_name: zbus::names::BusName<'_> = BLUEZ.try_into()?;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(BLUEZ)
        .build()?;
    let mut signals = MessageStream::for_match_rule(rule, &connection, None).await?;
    // SocketReader uses a 64-item non-overflowing channel; pausing consumption during SETTLE or
    // D-Bus calls deadlocks the shared system_bus, so drain continuously into `wake` ([[desktopctl]]).
    let wake = Arc::clone(&controller.wake);
    let mut drain = tokio::spawn(async move {
        while let Some(item) = signals.next().await {
            if item.is_err() {
                break;
            }
            wake.notify_one();
        }
    });
    let mut watcher = Watcher::default();

    loop {
        let notified = controller.wake.notified();
        tokio::pin!(notified);
        let _ = notified.now_or_never();

        let owner = bus.get_name_owner(bluez_name.clone()).await;
        let healthy = match (owner, bluez.get_managed_objects().await) {
            (Ok(owner), Ok(objects)) => {
                watcher
                    .reconcile(&connection, owner.as_str(), &objects, &controller)
                    .await;
                health.set_running("airpods watcher");
                true
            }
            (Err(error), _) | (_, Err(error)) => {
                tracing::warn!(error = %error, "airpods: BlueZ unreadable");
                health.set_degraded("airpods watcher", format!("BlueZ unreadable: {error}"));
                false
            }
        };
        tokio::select! {
            _ = &mut drain => {
                watcher.drop_link(&controller);
                return Ok(());
            }
            () = controller.wake.notified() => {}
            () = tokio::time::sleep(RETRY), if !healthy => {}
            _ = shutdown.changed() => {
                drain.abort();
                watcher.drop_link(&controller);
                return Ok(());
            }
        }
        tokio::select! {
            () = tokio::time::sleep(SETTLE) => {}
            _ = &mut drain => {
                watcher.drop_link(&controller);
                return Ok(());
            }
            _ = shutdown.changed() => {
                drain.abort();
                watcher.drop_link(&controller);
                return Ok(());
            }
        }
    }
}

#[derive(Default)]
struct Watcher {
    /// bluetoothd's unique name and the adapter the monitor went to. A
    /// restarted bluetoothd keeps the adapter path but forgets the monitor.
    registered: Option<(String, OwnedObjectPath)>,
    link: Option<(OwnedObjectPath, JoinHandle<()>)>,
}

impl Watcher {
    async fn reconcile(
        &mut self,
        connection: &zbus::Connection,
        owner: &str,
        objects: &ManagedObjects,
        controller: &AirPodsController,
    ) {
        let has = |interfaces: &HashMap<_, _>, wanted: &str| {
            interfaces
                .keys()
                .any(|name: &zbus::names::OwnedInterfaceName| name.as_str() == wanted)
        };
        let adapter = objects.iter().find_map(|(path, interfaces)| {
            let adapter = interfaces
                .iter()
                .find(|(name, _)| name.as_str() == ADAPTER)?
                .1;
            Some((
                path,
                flag(adapter, "Powered"),
                has(interfaces, MONITOR_MANAGER),
            ))
        });
        if controller.take_monitor_released() {
            self.registered = None;
        }
        let key = adapter.map(|(path, ..)| (owner.to_owned(), path.clone()));
        // bluetoothd drops a monitor added while the adapter is off ([[airpods]]).
        let ready = adapter.is_none_or(|(_, powered, _)| powered);
        if key != self.registered && ready {
            match adapter {
                Some((path, _, true)) => match register(connection, path).await {
                    Ok(()) => self.registered = key,
                    Err(error) => {
                        tracing::warn!(%path, error = %error, "airpods: no proximity monitor");
                        self.registered = None;
                    }
                },
                Some((path, _, false)) => {
                    tracing::warn!(
                        %path,
                        "airpods: bluetoothd is not running with Experimental = true"
                    );
                    self.registered = None;
                }
                None => self.registered = None,
            }
        }

        let devices: HashMap<&OwnedObjectPath, &HashMap<String, OwnedVariant>> = objects
            .iter()
            .filter_map(|(path, interfaces)| {
                let device = interfaces
                    .iter()
                    .find(|(name, _)| name.as_str() == DEVICE)?
                    .1;
                Some((path, device))
            })
            .collect();

        let connected = devices.iter().find(|(_, device)| {
            flag(device, "Connected")
                && strings(device, "UUIDs")
                    .iter()
                    .any(|uuid| uuid == airpods::SERVICE_UUID)
        });
        let current = self.link.as_ref().map(|(path, _)| path);
        if current != connected.map(|(path, _)| *path) {
            self.drop_link(controller);
            if let Some((path, device)) = connected
                && let Some(address) = string(device, "Address")
            {
                let name = string(device, "Alias").unwrap_or_else(|| "AirPods".to_owned());
                let task = tokio::spawn(hold(controller.clone(), address, name));
                self.link = Some(((*path).clone(), task));
            }
        }

        let paired: HashMap<u16, String> = devices
            .values()
            .filter(|device| flag(device, "Paired"))
            .filter_map(|device| {
                let product = airpods::modalias_product(&string(device, "Modalias")?)?;
                Some((product, string(device, "Address")?))
            })
            .collect();
        controller.update(|shared| {
            let floor = shared.reach.floor();
            let mut next_admitted = HashMap::new();
            let mut admitted_nearby = Vec::new();
            for path in &shared.near {
                let Some(device) = devices.get(path) else {
                    continue;
                };
                let Some(rssi) = device
                    .get("RSSI")
                    .and_then(|v| v.downcast_ref::<i16>().ok())
                else {
                    continue;
                };
                let Some(mut nearby) =
                    manufacturer(device).and_then(|m| airpods::proximity(&m, rssi))
                else {
                    continue;
                };
                let prior = shared.admitted.get(path).copied().unwrap_or(0);
                let count = next_admit_samples(prior, rssi, floor);
                if count > 0 {
                    next_admitted.insert(path.clone(), count);
                }
                if count >= ADMIT_SAMPLES {
                    nearby.paired = paired.get(&nearby.product).cloned();
                    admitted_nearby.push(nearby);
                }
            }
            shared.admitted = next_admitted;
            shared.nearby = admitted_nearby.into_iter().max_by_key(|nearby| nearby.rssi);
        });
    }

    fn drop_link(&mut self, controller: &AirPodsController) {
        if let Some((_, task)) = self.link.take() {
            task.abort();
            controller.update(|shared| {
                shared.link = None;
                shared.channel = None;
            });
        }
    }
}

async fn register(connection: &zbus::Connection, adapter: &OwnedObjectPath) -> zbus::Result<()> {
    MonitorManagerProxy::builder(connection)
        .path(adapter.clone())
        .build()
        .await?
        .register_monitor(&zbus::ObjectPath::try_from(MONITORS)?)
        .await
}

/// Holds the channel for as long as BlueZ reports the pair connected; the
/// watcher aborts it when that ends. The channel can lag the ACL link coming
/// up, so failures retry.
async fn hold(controller: AirPodsController, address: String, name: String) {
    let mut backoff = Duration::from_secs(1);
    loop {
        let mut established = false;
        if let Err(error) = session(&controller, &address, &name, &mut established).await {
            tracing::warn!(%address, error = %error, "airpods: channel error");
        }
        if established {
            backoff = Duration::from_secs(1);
        }
        controller.update(|shared| {
            shared.link = None;
            shared.channel = None;
        });
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(RETRY);
    }
}

async fn session(
    controller: &AirPodsController,
    address: &str,
    name: &str,
    established: &mut bool,
) -> io::Result<()> {
    let channel = Arc::new(Channel::connect(address, airpods::PSM).await?);
    for packet in [
        &airpods::HANDSHAKE[..],
        &airpods::FEATURES,
        &airpods::NOTIFY,
    ] {
        channel.send(packet).await?;
    }
    *established = true;
    controller.update(|shared| {
        shared.link = Some(Link {
            address: address.to_owned(),
            name: name.to_owned(),
            ..Link::default()
        });
        shared.channel = Some(channel.clone());
    });
    let mut buffer = [0; 1024];
    loop {
        let read = channel.recv(&mut buffer).await?;
        if read == 0 {
            return Ok(());
        }
        if let Some(update) = airpods::parse(&buffer[..read]) {
            controller.update(|shared| {
                if let Some(link) = &mut shared.link {
                    link.apply(update);
                }
            });
        }
    }
}

fn flag(device: &HashMap<String, OwnedVariant>, key: &str) -> bool {
    device
        .get(key)
        .and_then(|value| value.downcast_ref::<bool>().ok())
        .unwrap_or(false)
}

fn string(device: &HashMap<String, OwnedVariant>, key: &str) -> Option<String> {
    device.get(key)?.downcast_ref::<String>().ok()
}

fn strings(device: &HashMap<String, OwnedVariant>, key: &str) -> Vec<String> {
    device
        .get(key)
        .and_then(|value| <Vec<String>>::try_from(value.try_clone().ok()?).ok())
        .unwrap_or_default()
}

fn manufacturer(device: &HashMap<String, OwnedVariant>) -> Option<Vec<u8>> {
    let data =
        <HashMap<u16, OwnedVariant>>::try_from(device.get("ManufacturerData")?.try_clone().ok()?)
            .ok()?;
    <Vec<u8>>::try_from(data.get(&airpods::APPLE)?.try_clone().ok()?).ok()
}

fn reach_path() -> io::Result<std::path::PathBuf> {
    Ok(crate::paths::xdg_data_home()?.join("desktopctl/airpods.json"))
}

fn load_reach() -> crate::Result<Reach> {
    #[derive(Default, serde::Deserialize)]
    struct Saved {
        reach: Reach,
    }
    Ok(read_json_or_default::<Saved>(&reach_path()?)?.reach)
}

/// A case shows once two consecutive adverts fall inside the floor, and stays
/// while the monitor holds it: adverts jitter by several dB, and a card must not flicker.
fn next_admit_samples(samples: u8, rssi: i16, floor: Option<i16>) -> u8 {
    let Some(floor) = floor else {
        return 0;
    };
    if samples >= ADMIT_SAMPLES {
        ADMIT_SAMPLES
    } else if rssi >= floor {
        samples + 1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::{ADMIT_SAMPLES, flag, manufacturer, next_admit_samples, string, strings};
    use std::collections::HashMap;
    use zbus::{OwnedVariant, Variant};

    #[test]
    fn a_case_must_come_close_twice_and_then_stays() {
        assert_eq!(next_admit_samples(0, -55, Some(-48)), 0);
        let first = next_admit_samples(0, -45, Some(-48));
        assert!(first < ADMIT_SAMPLES);
        let second = next_admit_samples(first, -45, Some(-48));
        assert_eq!(second, ADMIT_SAMPLES);
        assert_eq!(next_admit_samples(second, -70, Some(-48)), ADMIT_SAMPLES);
        assert_eq!(next_admit_samples(first, -70, Some(-48)), 0);
        assert_eq!(next_admit_samples(ADMIT_SAMPLES, -30, None), 0);
    }

    #[test]
    fn bluez_properties_decode_from_owned_variants() {
        let mut device: HashMap<String, OwnedVariant> = HashMap::new();
        device.insert("Paired".to_owned(), OwnedVariant::from(true));
        device.insert(
            "Address".to_owned(),
            Variant::from("04:9D:05:75:39:12").try_into().unwrap(),
        );
        device.insert(
            "Modalias".to_owned(),
            Variant::from("bluetooth:v004Cp2014d242F")
                .try_into()
                .unwrap(),
        );
        device.insert(
            "UUIDs".to_owned(),
            Variant::from(vec![crate::airpods::SERVICE_UUID])
                .try_into()
                .unwrap(),
        );
        let mut mfr = HashMap::<u16, OwnedVariant>::new();
        mfr.insert(
            crate::airpods::APPLE,
            Variant::from(vec![0x07u8, 0x19, 0x07]).try_into().unwrap(),
        );
        device.insert("ManufacturerData".to_owned(), OwnedVariant::from(mfr));

        assert!(flag(&device, "Paired"));
        assert!(!flag(&device, "Connected"));
        assert_eq!(
            string(&device, "Address").as_deref(),
            Some("04:9D:05:75:39:12")
        );
        assert_eq!(
            string(&device, "Modalias").as_deref(),
            Some("bluetooth:v004Cp2014d242F")
        );
        assert_eq!(strings(&device, "UUIDs"), vec![crate::airpods::SERVICE_UUID]);
        assert_eq!(manufacturer(&device), Some(vec![0x07, 0x19, 0x07]));
    }
}
