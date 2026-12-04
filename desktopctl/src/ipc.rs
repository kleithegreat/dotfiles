//! Client transport and wire envelopes for the desktopctl daemon socket.
//!
//! Newline-delimited JSON over a Unix socket: requests are
//! `{"method": ..., "params"?: ...}`, replies `{"ok": ..., "data"|"error": ...}`,
//! and server-initiated events `{"event": ..., "data": ...}`.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    io::{self, BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

use crate::{airpods, night_light, paths};

/// Timeout for requests the daemon answers from memory or quick probes.
pub(crate) const DEFAULT_TIMEOUT: Duration = Duration::from_secs(3);
/// Timeout for requests that block on a full theme apply (possibly a lutgen pass).
pub(crate) const APPLY_TIMEOUT: Duration = Duration::from_secs(120);

const RETRY_INTERVAL: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum StepDirection {
    Up,
    Down,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub(crate) enum RpcRequest {
    #[serde(rename = "ping")]
    Ping,
    #[serde(rename = "daemon.status")]
    DaemonStatus,
    #[serde(rename = "subscribe")]
    Subscribe {
        #[serde(default)]
        topics: Vec<String>,
    },
    #[serde(rename = "night_light.status")]
    NightLightStatus,
    #[serde(rename = "night_light.set")]
    NightLightSet {
        mode: night_light::NightLightMode,
        #[serde(default)]
        temperature: Option<i32>,
    },
    #[serde(rename = "night_light.toggle")]
    NightLightToggle,
    #[serde(rename = "theme.status")]
    ThemeStatus,
    #[serde(rename = "theme.set")]
    ThemeSet {
        key: String,
        value: serde_json::Value,
    },
    #[serde(rename = "theme.apply")]
    ThemeApply {
        scope: String,
        #[serde(default)]
        target: Option<String>,
    },
    #[serde(rename = "theme.preset_apply")]
    ThemePresetApply { name: String },
    #[serde(rename = "theme.preset_save")]
    ThemePresetSave {
        name: String,
        payload: serde_json::Value,
    },
    #[serde(rename = "theme.preset_delete")]
    ThemePresetDelete { name: String },
    #[serde(rename = "hypr.input_status")]
    HyprInputStatus,
    #[serde(rename = "hypr.input_set")]
    HyprInputSet { key: String, value: String },
    #[serde(rename = "hypr.monitors_status")]
    HyprMonitorsStatus,
    #[serde(rename = "hypr.monitors_primary")]
    HyprMonitorsPrimary { selector: String },
    #[serde(rename = "hypr.monitors_layout")]
    HyprMonitorsLayout { outputs: serde_json::Value },
    #[serde(rename = "session.status")]
    SessionStatus,
    #[serde(rename = "session.automatic")]
    SessionAutomatic { automatic: bool },
    #[serde(rename = "session.restore")]
    SessionRestore {
        #[serde(default)]
        if_automatic: bool,
    },
    #[serde(rename = "brightness.status")]
    BrightnessStatus,
    #[serde(rename = "brightness.set")]
    BrightnessSet {
        #[serde(default)]
        device: Option<String>,
        percent: u16,
    },
    #[serde(rename = "brightness.step")]
    BrightnessStep {
        #[serde(default)]
        device: Option<String>,
        direction: StepDirection,
    },
    #[serde(rename = "brightness.dim")]
    BrightnessDim {
        #[serde(default)]
        device: Option<String>,
    },
    #[serde(rename = "brightness.restore")]
    BrightnessRestore {
        #[serde(default)]
        device: Option<String>,
    },
    #[serde(rename = "airdrop.status")]
    AirDropStatus,
    #[serde(rename = "airdrop.visible")]
    AirDropVisible { enabled: bool },
    #[serde(rename = "airdrop.answer")]
    AirDropAnswer { id: u64, accept: bool },
    #[serde(rename = "airdrop.share")]
    AirDropShare {
        #[serde(default)]
        paths: Vec<PathBuf>,
        #[serde(default)]
        urls: Vec<String>,
        #[serde(default)]
        text: Option<String>,
    },
    #[serde(rename = "airdrop.send")]
    AirDropSend { receiver: String },
    #[serde(rename = "airdrop.cancel")]
    AirDropCancel,
    #[serde(rename = "airpods.status")]
    AirPodsStatus,
    #[serde(rename = "airpods.noise")]
    AirPodsNoise { mode: airpods::NoiseMode },
    #[serde(rename = "airpods.awareness")]
    AirPodsAwareness { enabled: bool },
    #[serde(rename = "airpods.reach")]
    AirPodsReach { reach: airpods::Reach },
    #[serde(rename = "fn_lock.announce")]
    FnLockAnnounce,
}

impl RpcRequest {
    pub(crate) fn from_line(line: &str) -> Result<Self, String> {
        let mut value: serde_json::Value =
            serde_json::from_str(line).map_err(|error| format!("invalid request: {error}"))?;
        let first_err = match serde_json::from_value(value.clone()) {
            Ok(rpc) => return Ok(rpc),
            Err(error) => error,
        };
        // Clients such as Quickshell omit `"params"` on defaulted methods like `subscribe`.
        if value.get("params").is_none_or(serde_json::Value::is_null) {
            let had_null = value.get("params").is_some();
            if let Some(obj) = value.as_object_mut() {
                obj.insert("params".to_owned(), serde_json::json!({}));
            }
            if let Ok(rpc) = serde_json::from_value(value.clone()) {
                return Ok(rpc);
            }
            if had_null {
                if let Some(obj) = value.as_object_mut() {
                    obj.remove("params");
                }
                if let Ok(rpc) = serde_json::from_value(value) {
                    return Ok(rpc);
                }
            }
        }
        Err(first_err.to_string())
    }
}

/// Topics a subscriber can select; each event name is `<topic>.<what>`.
pub(crate) const TOPICS: &[&str] = &[
    "theme",
    "night_light",
    "brightness",
    "hypr_input",
    "hypr_monitors",
    "session",
    "airpods",
    "airdrop",
    "fn_lock",
    "power",
    "focus",
    "daemon",
];

#[derive(Debug, Deserialize)]
pub(crate) struct ResponseEnvelope<T> {
    pub ok: bool,
    pub data: Option<T>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct EventEnvelope {
    pub event: String,
    pub data: serde_json::Value,
}

impl EventEnvelope {
    /// The topic prefix of the event name (`theme.changed` -> `theme`).
    pub fn topic(&self) -> &str {
        self.event.split('.').next().unwrap_or(&self.event)
    }
}

pub(crate) fn socket_path() -> crate::Result<PathBuf> {
    Ok(paths::xdg_runtime_dir()?.join("desktopctl.sock"))
}

pub(crate) fn daemon_unavailable_message(cause: &dyn std::fmt::Display) -> String {
    let socket = socket_path()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| "$XDG_RUNTIME_DIR/desktopctl.sock".to_owned());
    format!(
        "desktopctl daemon is unavailable at {socket}: {cause}; \
         desktop mutations require the running daemon (`systemctl --user status desktopctl.service`)"
    )
}

fn connect_and_send<T: DeserializeOwned>(
    request: &RpcRequest,
    read_timeout: Option<Duration>,
) -> crate::Result<(BufReader<UnixStream>, T)> {
    let socket_path = socket_path()?;
    let mut stream = UnixStream::connect(&socket_path).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("failed to connect to {}: {error}", socket_path.display()),
        )
    })?;
    stream.set_read_timeout(read_timeout)?;
    stream.set_write_timeout(Some(read_timeout.unwrap_or(DEFAULT_TIMEOUT)))?;

    let payload = serde_json::to_string(request)?;
    stream.write_all(payload.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "desktopctl daemon closed the socket without responding",
        )
        .into());
    }

    let response: ResponseEnvelope<T> = serde_json::from_str(line.trim_end()).map_err(|error| {
        crate::invalid_data(format!("invalid response from desktopctl daemon: {error}"))
    })?;
    if response.ok {
        let data = response.data.ok_or_else(|| {
            crate::invalid_data("desktopctl daemon returned success without data")
        })?;
        return Ok((reader, data));
    }

    Err(io::Error::other(
        response
            .error
            .unwrap_or_else(|| "desktopctl daemon request failed".to_owned()),
    )
    .into())
}

pub(crate) fn send<T: DeserializeOwned>(request: &RpcRequest, timeout: Duration) -> crate::Result<T> {
    connect_and_send(request, Some(timeout)).map(|(_, data)| data)
}

/// Retry connect failures until `wait` elapses; reachable daemon errors are final.
pub(crate) fn send_with_retry<T: DeserializeOwned>(
    request: &RpcRequest,
    timeout: Duration,
    wait: Duration,
) -> crate::Result<T> {
    let deadline = Instant::now() + wait;
    loop {
        match send(request, timeout) {
            Err(error) if socket_unavailable(error.as_ref()) && Instant::now() < deadline => {
                thread::sleep(RETRY_INTERVAL);
            }
            result => return result,
        }
    }
}

pub(crate) fn mutate<T: DeserializeOwned>(
    request: &RpcRequest,
    timeout: Duration,
    wait: Duration,
) -> crate::Result<T> {
    send_with_retry(request, timeout, wait).map_err(|error| {
        if socket_unavailable(error.as_ref()) {
            io::Error::other(daemon_unavailable_message(&error)).into()
        } else {
            error
        }
    })
}

pub(crate) fn call(request: &RpcRequest) -> crate::Result<()> {
    mutate::<serde_json::Value>(request, DEFAULT_TIMEOUT, Duration::ZERO).map(drop)
}

pub(crate) fn query_or<T: DeserializeOwned>(
    request: &RpcRequest,
    fallback: impl FnOnce() -> crate::Result<T>,
) -> crate::Result<T> {
    match send(request, DEFAULT_TIMEOUT) {
        Err(error) if socket_unavailable(error.as_ref()) => fallback(),
        result => result,
    }
}

pub(crate) fn stream_events(
    topics: Vec<String>,
    mut on_event: impl FnMut(&str) -> crate::Result<bool>,
) -> crate::Result<()> {
    let (mut reader, _) = connect_and_send::<serde_json::Value>(
        &RpcRequest::Subscribe { topics },
        None,
    )
    .map_err(|error| {
        if socket_unavailable(error.as_ref()) {
            io::Error::other(daemon_unavailable_message(&error)).into()
        } else {
            error
        }
    })?;

    let mut event_line = String::new();
    loop {
        event_line.clear();
        if reader.read_line(&mut event_line)? == 0 {
            return Ok(());
        }
        let trimmed = event_line.trim();
        if !trimmed.is_empty() && !on_event(trimmed)? {
            return Ok(());
        }
    }
}

pub(crate) fn socket_unavailable(error: &(dyn std::error::Error + 'static)) -> bool {
    error.downcast_ref::<io::Error>().is_some_and(|io_error| {
        matches!(
            io_error.kind(),
            io::ErrorKind::NotFound
                | io::ErrorKind::ConnectionRefused
                | io::ErrorKind::ConnectionReset
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_line_accepts_omitted_and_null_params_for_defaulted_and_unit_variants() {
        assert_eq!(
            RpcRequest::from_line(r#"{"method":"subscribe"}"#).expect("subscribe without params"),
            RpcRequest::Subscribe { topics: Vec::new() }
        );
        assert_eq!(
            RpcRequest::from_line(r#"{"method":"subscribe","params":null}"#)
                .expect("subscribe with null params"),
            RpcRequest::Subscribe { topics: Vec::new() }
        );
        assert_eq!(
            RpcRequest::from_line(r#"{"method":"session.restore"}"#)
                .expect("session.restore without params"),
            RpcRequest::SessionRestore {
                if_automatic: false
            }
        );
        assert_eq!(
            RpcRequest::from_line(r#"{"method":"ping"}"#).expect("ping"),
            RpcRequest::Ping
        );
        assert_eq!(
            RpcRequest::from_line(r#"{"method":"ping","params":null}"#).expect("ping null params"),
            RpcRequest::Ping
        );
    }

    #[test]
    fn send_with_retry_gives_up_after_the_deadline() {
        let _lock = crate::test_support::env_lock();
        let temp =
            crate::test_support::TempDir::new("desktopctl-ipc-retry").expect("create temp dir");
        let _runtime = crate::test_support::ScopedEnvVar::set(
            "XDG_RUNTIME_DIR",
            temp.path().to_str().expect("temp path utf-8"),
        );

        let start = Instant::now();
        let result = send_with_retry::<serde_json::Value>(
            &RpcRequest::Ping,
            DEFAULT_TIMEOUT,
            Duration::from_millis(450),
        );
        let elapsed = start.elapsed();

        let error = result.expect_err("no daemon is listening");
        assert!(socket_unavailable(error.as_ref()));
        assert!(
            elapsed >= Duration::from_millis(400),
            "retried until deadline"
        );
    }

    #[test]
    fn send_with_retry_succeeds_once_a_listener_appears() {
        let _lock = crate::test_support::env_lock();
        let temp =
            crate::test_support::TempDir::new("desktopctl-ipc-late").expect("temp dir");
        let _runtime = crate::test_support::ScopedEnvVar::set(
            "XDG_RUNTIME_DIR",
            temp.path().to_str().expect("temp path utf-8"),
        );

        let socket = temp.path().join("desktopctl.sock");
        let listener_socket = socket.clone();
        let listener = thread::spawn(move || {
            // Appear late: the client should be retrying by the time we bind.
            thread::sleep(Duration::from_millis(300));
            let listener =
                std::os::unix::net::UnixListener::bind(&listener_socket).expect("bind socket");
            let (mut stream, _) = listener.accept().expect("accept client");
            let mut line = String::new();
            BufReader::new(&stream)
                .read_line(&mut line)
                .expect("read request");
            stream
                .write_all(b"{\"ok\":true,\"data\":{\"pong\":true}}\n")
                .expect("write response");
        });

        let response: serde_json::Value =
            send_with_retry(&RpcRequest::Ping, DEFAULT_TIMEOUT, Duration::from_secs(5))
                .expect("retry should reach the late listener");
        assert_eq!(response, serde_json::json!({ "pong": true }));
        listener.join().expect("listener thread");
    }
}
