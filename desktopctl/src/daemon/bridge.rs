use crate::{
    bridge::{
        self, BridgeRequest, ClipboardListResponse, ClipboardReadResponse, CwdQueryResponse,
        LoopbackTarget,
    },
    cmd,
    daemon::{
        SubsystemHealth,
        server::{prepare_socket_path, read_bounded_line, write_error, write_ok},
    },
};
use std::{
    collections::{HashMap, HashSet},
    io::{self, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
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
    forwarded: HashSet<(PathBuf, u16)>,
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
            let types = handle_clipboard_list(primary)?;
            Ok(serde_json::to_value(ClipboardListResponse { types })?)
        }
        BridgeRequest::ClipboardRead {
            mime,
            primary,
            no_newline,
        } => {
            let resp = handle_clipboard_read(mime.as_deref(), primary, no_newline)?;
            Ok(serde_json::to_value(resp)?)
        }
        BridgeRequest::ClipboardWrite {
            mime,
            primary,
            clear,
            data_b64,
        } => {
            handle_clipboard_write(mime.as_deref(), primary, clear, &data_b64)?;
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
    let mut final_url = url.to_owned();

    if let (Some(target), Some(cm)) = (bridge::extract_loopback_target(url), cm) {
        let port = match target {
            LoopbackTarget::Direct(p) | LoopbackTarget::Callback(p) => p,
        };
        let already_ours = state
            .lock()
            .map(|guard| guard.forwarded.contains(&(cm.clone(), port)))
            .unwrap_or(false);

        if already_ours && bridge::loopback_port_listening(port) {
            // Forward is already active for this ControlPath and reachable locally.
        } else if matches!(target, LoopbackTarget::Direct(_)) && bridge::loopback_port_listening(port) {
            let allocated = ssh_forward_dynamic(&cm, port)?;
            final_url = bridge::rewrite_url_port(url, allocated);
            if let Ok(mut guard) = state.lock() {
                guard.forwarded.insert((cm, allocated));
            }
        } else if !bridge::loopback_port_listening(port) {
            ssh_forward_port(&cm, port)?;
            if let Ok(mut guard) = state.lock() {
                guard.forwarded.insert((cm, port));
            }
        }
    }

    cmd::spawn_detached(["xdg-open", &final_url])
}

fn ssh_forward_port(cm: &Path, port: u16) -> crate::Result<()> {
    let spec = format!("{port}:127.0.0.1:{port}");
    let output = Command::new("ssh")
        .arg("-S")
        .arg(cm)
        .args(["-O", "forward", "-L", &spec, "_"])
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    Err(cmd::command_error("ssh -O forward", &output).into())
}

fn ssh_forward_dynamic(cm: &Path, remote_port: u16) -> crate::Result<u16> {
    let spec = format!("0:127.0.0.1:{remote_port}");
    let output = Command::new("ssh")
        .arg("-S")
        .arg(cm)
        .args(["-O", "forward", "-L", &spec, "_"])
        .output()?;
    if !output.status.success() {
        return Err(cmd::command_error("ssh -O forward", &output).into());
    }
    let allocated: u16 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .map_err(|_| io::Error::other("ssh -O forward did not return an allocated port"))?;
    if allocated == 0 {
        return Err(io::Error::other("ssh -O forward returned port 0").into());
    }
    Ok(allocated)
}

fn handle_clipboard_list(primary: bool) -> crate::Result<Vec<String>> {
    let mut cmd = Command::new("wl-paste");
    cmd.arg("--list-types");
    if primary {
        cmd.arg("--primary");
    }
    let output = cmd.output()?;
    if !output.status.success() {
        return Ok(Vec::new());
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect())
}

fn handle_clipboard_read(
    mime: Option<&str>,
    primary: bool,
    no_newline: bool,
) -> crate::Result<ClipboardReadResponse> {
    let mut cmd = Command::new("wl-paste");
    if primary {
        cmd.arg("--primary");
    }
    if no_newline {
        cmd.arg("--no-newline");
    }
    if let Some(mime) = mime {
        cmd.args(["--type", mime]);
    }
    let output = cmd.output()?;
    if !output.status.success() {
        return Ok(ClipboardReadResponse {
            found: false,
            data_b64: String::new(),
        });
    }
    if output.stdout.len() > MAX_CLIPBOARD_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "clipboard payload exceeds 32 MiB",
        )
        .into());
    }
    Ok(ClipboardReadResponse {
        found: true,
        data_b64: bridge::base64_encode(&output.stdout),
    })
}

fn handle_clipboard_write(
    mime: Option<&str>,
    primary: bool,
    clear: bool,
    data_b64: &str,
) -> crate::Result<()> {
    // wl-copy forks a background helper that inherits stdout/stderr; piping either hangs wait().
    let mut cmd = Command::new("wl-copy");
    if primary {
        cmd.arg("--primary");
    }
    if clear {
        cmd.arg("--clear");
        let status = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if !status.success() {
            return Err(io::Error::other(format!("wl-copy --clear failed: {status}")).into());
        }
        return Ok(());
    }

    let bytes = bridge::base64_decode(data_b64)?;
    if bytes.len() > MAX_CLIPBOARD_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "clipboard payload exceeds 32 MiB",
        )
        .into());
    }
    if let Some(mime) = mime {
        cmd.args(["--type", mime]);
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(&bytes)?;
    let status = child.wait()?;
    if !status.success() {
        return Err(io::Error::other(format!("wl-copy failed: {status}")).into());
    }
    Ok(())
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

    if let Some(cm) = control_path {
        let cwd = guard.last_cwd.get(cm).map(|(cwd, _)| cwd.clone());
        return CwdQueryResponse {
            control_path: Some(cm.to_path_buf()),
            cwd,
        };
    }

    match guard
        .last_cwd
        .iter()
        .max_by_key(|(_, (_, ts))| *ts)
        .map(|(cm, (cwd, _))| (cm.clone(), cwd.clone()))
    {
        Some((cm, cwd)) => CwdQueryResponse {
            control_path: Some(cm),
            cwd: Some(cwd),
        },
        None => CwdQueryResponse {
            control_path: None,
            cwd: None,
        },
    }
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
            forwarded: HashSet::new(),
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
