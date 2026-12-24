use crate::{
    bridge::{
        self, BridgeRequest, ClipboardListResponse, ClipboardReadResponse, CwdQueryResponse,
        LoopbackTarget,
    },
    cmd,
    daemon::{
        SubsystemHealth, lock_mutex,
        server::{prepare_socket_path, read_bounded_line, write_error, write_ok},
    },
};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use std::{
    collections::HashMap,
    io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    time::Instant,
};
use tokio::{
    fs,
    io::BufReader,
    net::{UnixListener, UnixStream},
    sync::watch,
};

const MAX_BRIDGE_LINE_BYTES: usize = 48 * 1024 * 1024;
const MAX_CLIPBOARD_BYTES: usize = 32 * 1024 * 1024;

#[derive(Default)]
struct BridgeState {
    /// Local port by control socket and remote port.
    forwarded: HashMap<(PathBuf, u16), u16>,
    last_cwd: HashMap<PathBuf, (String, Instant)>,
}

pub async fn run(mut shutdown: watch::Receiver<bool>, health: SubsystemHealth) -> crate::Result<()> {
    let socket_path = bridge::local_socket_path()?;
    prepare_socket_path(&socket_path).await?;
    let listener = UnixListener::bind(&socket_path)?;
    std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(0o600))?;
    health.set_running("ssh bridge");

    let state = Arc::new(Mutex::new(BridgeState::default()));

    let result: crate::Result<()> = async {
        loop {
            tokio::select! {
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        return Ok(());
                    }
                }
                accepted = listener.accept() => {
                    match accepted {
                        Ok((stream, _)) => {
                            let state = Arc::clone(&state);
                            tokio::spawn(async move {
                                let _ = handle_client(stream, state).await;
                            });
                        }
                        Err(error) => {
                            tracing::warn!(error = %error, "bridge socket accept failed");
                            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                        }
                    }
                }
            }
        }
    }
    .await;

    let _ = fs::remove_file(&socket_path).await;
    result
}

async fn handle_client(stream: UnixStream, state: Arc<Mutex<BridgeState>>) -> io::Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);

    let Some(line) = (match read_bounded_line(&mut reader, MAX_BRIDGE_LINE_BYTES).await {
        Ok(line) => line,
        Err(error) => {
            let _ = write_error(&mut writer, error.to_string()).await;
            return Ok(());
        }
    }) else {
        return Ok(());
    };
    if line.trim().is_empty() {
        return Ok(());
    }

    let request: BridgeRequest = match serde_json::from_str(&line) {
        Ok(req) => req,
        Err(error) => {
            write_error(&mut writer, format!("invalid bridge request: {error}")).await?;
            return Ok(());
        }
    };

    let result = tokio::task::spawn_blocking(move || dispatch(request, &state))
        .await
        .map_err(|error| error.to_string())
        .and_then(|res| res.map_err(|error| error.to_string()));

    match result {
        Ok(data) => write_ok(&mut writer, data).await,
        Err(error) => write_error(&mut writer, error).await,
    }
}

fn dispatch(request: BridgeRequest, state: &Arc<Mutex<BridgeState>>) -> crate::Result<serde_json::Value> {
    match request {
        BridgeRequest::Open {
            url,
            ssh_connection,
            control_path,
        } => {
            handle_open(&url, ssh_connection.as_deref(), control_path, state)?;
            Ok(serde_json::json!({ "opened": true }))
        }
        BridgeRequest::ClipboardList { primary } => {
            let types = bridge::wl_paste_types(primary)?;
            Ok(serde_json::to_value(ClipboardListResponse { types })?)
        }
        BridgeRequest::ClipboardRead { mime, primary } => {
            let data = bridge::wl_paste(&mime, primary)?;
            Ok(serde_json::to_value(ClipboardReadResponse {
                found: data.is_some(),
                data_b64: BASE64.encode(within_limit(data.unwrap_or_default())?),
            })?)
        }
        BridgeRequest::ClipboardWrite {
            mime,
            primary,
            clear,
            data_b64,
        } => {
            let mut args = Vec::new();
            args.extend(primary.then_some("--primary"));
            args.extend(clear.then_some("--clear"));
            if let Some(mime) = &mime {
                args.extend(["--type", mime]);
            }
            bridge::wl_copy(&args, &within_limit(BASE64.decode(data_b64)?)?)?;
            Ok(serde_json::json!({}))
        }
        BridgeRequest::CwdReport { cwd, ssh_connection } => {
            handle_cwd_report(cwd, ssh_connection.as_deref(), state);
            Ok(serde_json::json!({}))
        }
        BridgeRequest::CwdQuery { control_path } => {
            let resp = handle_cwd_query(control_path.as_deref(), state);
            Ok(serde_json::to_value(resp)?)
        }
    }
}

fn handle_open(
    url: &str,
    ssh_connection: Option<&str>,
    control_path: Option<PathBuf>,
    state: &Arc<Mutex<BridgeState>>,
) -> crate::Result<()> {
    bridge::validate_http_url(url).map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err))?;

    let cm = control_path.or_else(|| bridge::resolve_control_path_from_ssh_connection(ssh_connection));
    let url = match (bridge::extract_loopback_target(url), cm) {
        (Some(LoopbackTarget::Direct(port)), Some(cm)) => {
            bridge::rewrite_url_port(url, forwarded_port(cm, port, state)?)
        }
        // The provider sends the browser to this exact port, so it can't move.
        (Some(LoopbackTarget::Callback(port)), Some(cm)) => {
            if !bridge::loopback_port_listening(port) {
                ssh_forward(&cm, port, port)?;
            }
            url.to_owned()
        }
        _ => url.to_owned(),
    };
    cmd::spawn_detached(["xdg-open", &url])
}

/// The local port reaching `port` on the remote: the same number, unless
/// something local already answers there.
fn forwarded_port(cm: PathBuf, port: u16, state: &Mutex<BridgeState>) -> crate::Result<u16> {
    let key = (cm, port);
    let open = lock_mutex(state, "ssh bridge")?
        .forwarded
        .get(&key)
        .copied()
        .filter(|local| bridge::loopback_port_listening(*local));
    if let Some(local) = open {
        return Ok(local);
    }
    let wanted = if bridge::loopback_port_listening(port) {
        0
    } else {
        port
    };
    let local = ssh_forward(&key.0, wanted, port)?;
    lock_mutex(state, "ssh bridge")?.forwarded.insert(key, local);
    Ok(local)
}

/// Forwards a local port, any free one for 0, and returns it.
fn ssh_forward(cm: &Path, local: u16, remote: u16) -> crate::Result<u16> {
    let output = Command::new("ssh")
        .arg("-S")
        .arg(cm)
        .args(["-O", "forward", "-L"])
        .arg(format!("{local}:127.0.0.1:{remote}"))
        .arg("_")
        .output()?;
    if !output.status.success() {
        return Err(cmd::command_error("ssh -O forward", &output).into());
    }
    if local != 0 {
        return Ok(local);
    }
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .map_err(|_| io::Error::other("ssh -O forward did not return an allocated port").into())
}

fn within_limit(data: Vec<u8>) -> crate::Result<Vec<u8>> {
    if data.len() > MAX_CLIPBOARD_BYTES {
        return Err(crate::invalid_data("clipboard payload exceeds 32 MiB").into());
    }
    Ok(data)
}

fn handle_cwd_report(
    cwd: String,
    ssh_connection: Option<&str>,
    state: &Arc<Mutex<BridgeState>>,
) {
    let Some(cm) = bridge::resolve_control_path_from_ssh_connection(ssh_connection) else {
        return;
    };
    if let Ok(mut guard) = state.lock() {
        guard.last_cwd.insert(cm, (cwd, Instant::now()));
    }
}

fn handle_cwd_query(
    control_path: Option<&Path>,
    state: &Arc<Mutex<BridgeState>>,
) -> CwdQueryResponse {
    let Ok(mut guard) = state.lock() else {
        return CwdQueryResponse {
            control_path: None,
            cwd: None,
        };
    };
    guard.last_cwd.retain(|cm, _| cm.exists());
    let control_path = control_path.map(Path::to_path_buf).or_else(|| {
        let latest = guard.last_cwd.iter().max_by_key(|(_, (_, at))| *at);
        latest.map(|(cm, _)| cm.clone())
    });
    let cwd = control_path
        .as_ref()
        .and_then(|cm| guard.last_cwd.get(cm))
        .map(|(cwd, _)| cwd.clone());
    CwdQueryResponse { control_path, cwd }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn bridge_socket_rejects_non_http_open_and_serves_cwd_query() {
        let (client, server) = UnixStream::pair().expect("socket pair");
        let state = Arc::new(Mutex::new(BridgeState::default()));
        let server_task = tokio::spawn(async move {
            handle_client(server, state)
                .await
                .expect("bridge handler should finish");
        });

        let (reader, mut writer) = client.into_split();
        writer
            .write_all(b"{\"method\":\"open\",\"params\":{\"url\":\"file:///etc/passwd\"}}\n")
            .await
            .expect("write request");
        writer.shutdown().await.expect("shutdown writer");

        let mut lines = BufReader::new(reader).lines();
        let line = lines
            .next_line()
            .await
            .expect("read response")
            .expect("response line");
        let resp: serde_json::Value = serde_json::from_str(&line).expect("json");
        assert_eq!(resp["ok"], serde_json::json!(false));
        assert!(
            resp["error"]
                .as_str()
                .expect("error")
                .contains("http://")
        );

        server_task.await.expect("server task");
    }

    #[test]
    fn cwd_query_prunes_missing_control_sockets_and_picks_most_recent() {
        let temp = crate::test_support::TempDir::new("desktopctl-bridge-cwd").expect("temp dir");
        let live_old = temp.path().join("ssh-cm-old");
        let live_new = temp.path().join("ssh-cm-new");
        let dead = temp.path().join("ssh-cm-dead");
        std::fs::write(&live_old, b"").expect("write old");
        std::fs::write(&live_new, b"").expect("write new");

        let now = Instant::now();
        let state = Arc::new(Mutex::new(BridgeState {
            forwarded: HashMap::new(),
            last_cwd: HashMap::from([
                (live_old, ("/tmp/old".to_owned(), now)),
                (
                    live_new.clone(),
                    ("/tmp/new".to_owned(), now + std::time::Duration::from_secs(5)),
                ),
                (
                    dead,
                    ("/tmp/dead".to_owned(), now + std::time::Duration::from_secs(10)),
                ),
            ]),
        }));

        let resp = handle_cwd_query(None, &state);
        assert_eq!(resp.control_path, Some(live_new));
        assert_eq!(resp.cwd, Some("/tmp/new".to_owned()));
        assert_eq!(state.lock().expect("lock").last_cwd.len(), 2);
    }
}
