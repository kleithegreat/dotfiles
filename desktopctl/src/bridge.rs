use crate::{
    Result, hypr,
    ipc::{self, ResponseEnvelope},
    paths, proc_util,
};
use clap::Subcommand;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream},
    os::unix::{
        fs::PermissionsExt,
        net::UnixStream,
        process::ExitStatusExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

const BRIDGE_TIMEOUT: Duration = Duration::from_secs(10);
const CWD_TIMEOUT: Duration = Duration::from_millis(300);
const PORT_PROBE_TIMEOUT: Duration = Duration::from_millis(50);

#[derive(Debug, Subcommand)]
pub(crate) enum BridgeCommand {
    /// Open an http/https URL on the local machine via the SSH bridge.
    Open {
        /// URL to open in the local browser.
        url: String,
    },
    /// Shim for wl-paste that reads the local Wayland clipboard over the bridge.
    #[command(name = "wl-paste")]
    WlPaste {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Shim for wl-copy that writes the local Wayland clipboard over the bridge.
    #[command(name = "wl-copy")]
    WlCopy {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Report the remote shell's current working directory over the bridge.
    Cwd {
        /// Remote working directory path.
        path: String,
    },
    /// Open a clicked terminal URL, auto-forwarding remote loopback ports first.
    OpenUrl {
        /// URL clicked or selected in the terminal.
        url: String,
    },
    /// Upload local files or the clipboard image into the active remote terminal's cwd.
    Upload {
        /// Local paths to upload; omit to upload files or an image from the clipboard.
        paths: Vec<PathBuf>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub(crate) enum BridgeRequest {
    #[serde(rename = "open")]
    Open {
        url: String,
        #[serde(default)]
        ssh_connection: Option<String>,
        #[serde(default)]
        control_path: Option<PathBuf>,
    },
    #[serde(rename = "clipboard.list")]
    ClipboardList {
        #[serde(default)]
        primary: bool,
    },
    #[serde(rename = "clipboard.read")]
    ClipboardRead {
        #[serde(default)]
        mime: Option<String>,
        #[serde(default)]
        primary: bool,
        #[serde(default)]
        no_newline: bool,
    },
    #[serde(rename = "clipboard.write")]
    ClipboardWrite {
        #[serde(default)]
        mime: Option<String>,
        #[serde(default)]
        primary: bool,
        #[serde(default)]
        clear: bool,
        #[serde(default)]
        data_b64: String,
    },
    #[serde(rename = "cwd.report")]
    CwdReport {
        cwd: String,
        #[serde(default)]
        ssh_connection: Option<String>,
    },
    #[serde(rename = "cwd.query")]
    CwdQuery {
        #[serde(default)]
        control_path: Option<PathBuf>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ClipboardListResponse {
    pub types: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ClipboardReadResponse {
    pub found: bool,
    pub data_b64: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CwdQueryResponse {
    pub control_path: Option<PathBuf>,
    pub cwd: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoopbackTarget {
    Direct(u16),
    Callback(u16),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SshCmdTarget {
    ControlPath(PathBuf),
    Destination { args_for_g: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct WlPasteArgs {
    pub list_types: bool,
    pub mime: Option<String>,
    pub primary: bool,
    pub no_newline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct WlCopyArgs {
    pub mime: Option<String>,
    pub primary: bool,
    pub clear: bool,
    pub trim_newline: bool,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TcpSocketEntry {
    pub local_ip: IpAddr,
    pub local_port: u16,
    pub remote_ip: IpAddr,
    pub remote_port: u16,
    pub state: u8,
    pub inode: u64,
}

pub(crate) fn local_socket_path() -> io::Result<PathBuf> {
    Ok(paths::xdg_runtime_dir()?.join("desktopctl-bridge.sock"))
}

pub(crate) fn remote_socket_path() -> io::Result<PathBuf> {
    if let Some(path) = env::var_os("DESKTOPCTL_BRIDGE_SOCK")
        && !path.is_empty()
    {
        return Ok(PathBuf::from(path));
    }
    Ok(paths::xdg_cache_home()?.join("desktopctl-bridge.sock"))
}

pub(crate) fn run(command: BridgeCommand) -> Result<()> {
    match command {
        BridgeCommand::Open { url } => run_open(&url),
        BridgeCommand::WlPaste { args } => run_wl_paste(&args),
        BridgeCommand::WlCopy { args } => run_wl_copy(&args),
        BridgeCommand::Cwd { path } => run_cwd(&path),
        BridgeCommand::OpenUrl { url } => run_open_url(&url),
        BridgeCommand::Upload { paths } => run_upload(&paths),
    }
}

fn run_open(url: &str) -> Result<()> {
    validate_http_url(url).map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err))?;
    let socket = remote_socket_path()?;
    let request = BridgeRequest::Open {
        url: url.to_owned(),
        ssh_connection: env::var("SSH_CONNECTION").ok(),
        control_path: None,
    };
    match send_bridge::<serde_json::Value>(&socket, &request, BRIDGE_TIMEOUT) {
        Ok(_) => Ok(()),
        Err(error) if ipc::socket_unavailable(error.as_ref()) => {
            exec_real_command("xdg-open", &[url.to_owned()])
        }
        Err(error) => Err(error),
    }
}

fn run_wl_paste(args: &[String]) -> Result<()> {
    let parsed = match parse_wl_paste_args(args) {
        Ok(parsed) => parsed,
        Err(_) => return exec_real_command("wl-paste", args),
    };
    let socket = remote_socket_path()?;
    if parsed.list_types {
        let request = BridgeRequest::ClipboardList {
            primary: parsed.primary,
        };
        match send_bridge::<ClipboardListResponse>(&socket, &request, BRIDGE_TIMEOUT) {
            Ok(resp) => {
                if resp.types.is_empty() {
                    std::process::exit(1);
                }
                let mut stdout = io::stdout().lock();
                for mime in resp.types {
                    writeln!(stdout, "{mime}")?;
                }
                Ok(())
            }
            Err(error) if ipc::socket_unavailable(error.as_ref()) => {
                exec_real_command("wl-paste", args)
            }
            Err(error) => Err(error),
        }
    } else {
        let request = BridgeRequest::ClipboardRead {
            mime: parsed.mime,
            primary: parsed.primary,
            no_newline: parsed.no_newline,
        };
        match send_bridge::<ClipboardReadResponse>(&socket, &request, BRIDGE_TIMEOUT) {
            Ok(resp) => {
                if !resp.found {
                    std::process::exit(1);
                }
                let bytes = base64_decode(&resp.data_b64)?;
                let mut stdout = io::stdout().lock();
                stdout.write_all(&bytes)?;
                stdout.flush()?;
                Ok(())
            }
            Err(error) if ipc::socket_unavailable(error.as_ref()) => {
                exec_real_command("wl-paste", args)
            }
            Err(error) => Err(error),
        }
    }
}

fn run_wl_copy(args: &[String]) -> Result<()> {
    let parsed = match parse_wl_copy_args(args) {
        Ok(parsed) => parsed,
        Err(_) => return exec_real_command("wl-copy", args),
    };
    let socket = remote_socket_path()?;

    // Probe socket availability before consuming stdin so local fallback keeps stdin intact.
    if let Err(error) = UnixStream::connect(&socket)
        && is_io_unavailable(&error)
    {
        return exec_real_command("wl-copy", args);
    }

    let mut raw = if parsed.clear {
        Vec::new()
    } else if let Some(text) = parsed.text {
        text.into_bytes()
    } else {
        let mut buf = Vec::new();
        io::stdin().read_to_end(&mut buf)?;
        buf
    };

    if parsed.trim_newline && raw.ends_with(b"\n") {
        raw.pop();
        if raw.ends_with(b"\r") {
            raw.pop();
        }
    }

    let request = BridgeRequest::ClipboardWrite {
        mime: parsed.mime,
        primary: parsed.primary,
        clear: parsed.clear,
        data_b64: base64_encode(&raw),
    };
    match send_bridge::<serde_json::Value>(&socket, &request, BRIDGE_TIMEOUT) {
        Ok(_) => Ok(()),
        Err(error) if ipc::socket_unavailable(error.as_ref()) => {
            exec_real_command("wl-copy", args)
        }
        Err(error) => Err(error),
    }
}

fn run_cwd(path: &str) -> Result<()> {
    let Ok(socket) = remote_socket_path() else {
        return Ok(());
    };
    let request = BridgeRequest::CwdReport {
        cwd: path.to_owned(),
        ssh_connection: env::var("SSH_CONNECTION").ok(),
    };
    let _ = send_bridge::<serde_json::Value>(&socket, &request, CWD_TIMEOUT);
    Ok(())
}

fn run_open_url(url: &str) -> Result<()> {
    if validate_http_url(url).is_err() {
        return crate::cmd::spawn_detached(["xdg-open", url]);
    }

    if let Some(LoopbackTarget::Direct(port)) = extract_loopback_target(url)
        && loopback_port_listening(port)
    {
        return crate::cmd::spawn_detached(["xdg-open", url]);
    }

    let control_path = hypr::active_window()
        .ok()
        .and_then(|win| resolve_control_path_from_pid(win.pid));

    if let Some(cm) = control_path
        && extract_loopback_target(url).is_some()
        && let Ok(socket) = local_socket_path()
    {
        let request = BridgeRequest::Open {
            url: url.to_owned(),
            ssh_connection: None,
            control_path: Some(cm),
        };
        if send_bridge::<serde_json::Value>(&socket, &request, BRIDGE_TIMEOUT).is_ok() {
            return Ok(());
        }
    }

    crate::cmd::spawn_detached(["xdg-open", url])
}

fn run_upload(paths: &[PathBuf]) -> Result<()> {
    let cm = resolve_active_remote_control_path()?
        .ok_or_else(|| io::Error::other("no active remote SSH session found"))?;
    let remote_cwd = query_remote_cwd(&cm).unwrap_or_else(|| "~".to_owned());

    if !paths.is_empty() {
        upload_local_paths(&cm, &remote_cwd, paths)
    } else {
        upload_from_clipboard(&cm, &remote_cwd)
    }
}

fn query_remote_cwd(cm: &Path) -> Option<String> {
    let socket = local_socket_path().ok()?;
    let resp = send_bridge::<CwdQueryResponse>(
        &socket,
        &BridgeRequest::CwdQuery {
            control_path: Some(cm.to_path_buf()),
        },
        BRIDGE_TIMEOUT,
    )
    .ok()?;
    resp.cwd
}

fn upload_local_paths(cm: &Path, remote_cwd: &str, paths: &[PathBuf]) -> Result<()> {
    let mut missing = Vec::new();
    for path in paths {
        if !path.exists() {
            missing.push(path.display().to_string());
        }
    }
    if !missing.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("cannot upload missing path(s): {}", missing.join(", ")),
        )
        .into());
    }

    let dest_dir = remote_cwd.trim_end_matches('/');
    let remote_target = if dest_dir.is_empty() {
        "_:/".to_owned()
    } else {
        format!("_:{dest_dir}/")
    };
    run_scp(cm, paths, &remote_target)?;

    let uploaded: Vec<String> = paths
        .iter()
        .filter_map(|path| path.file_name())
        .map(|name| join_remote_path(remote_cwd, &name.to_string_lossy()))
        .collect();
    if !uploaded.is_empty() {
        copy_local_clipboard_text(&uploaded.join("\n"))?;
    }
    Ok(())
}

fn upload_from_clipboard(cm: &Path, remote_cwd: &str) -> Result<()> {
    let types = local_wl_paste_list_types()?;
    if types.iter().any(|mime| mime == "text/uri-list") {
        let raw = local_wl_paste_bytes("text/uri-list")?;
        let text = String::from_utf8_lossy(&raw);
        let paths = parse_file_uri_list(&text);
        if !paths.is_empty() {
            return upload_local_paths(cm, remote_cwd, &paths);
        }
    }

    let image_mime = ["image/png", "image/jpeg", "image/webp"]
        .into_iter()
        .find(|candidate| types.iter().any(|t| t == candidate));
    if let Some(mime) = image_mime {
        let bytes = local_wl_paste_bytes(mime)?;
        let ext = match mime {
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            _ => "png",
        };
        let filename = format!(
            "clipboard-{}.{ext}",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        );
        let temp_path = env::temp_dir().join(&filename);
        fs::write(&temp_path, &bytes)?;
        let remote_path = format!("/tmp/{filename}");
        let result = run_scp(cm, std::slice::from_ref(&temp_path), &format!("_:{remote_path}"));
        let _ = fs::remove_file(&temp_path);
        result?;
        copy_local_clipboard_text(&remote_path)?;
        return Ok(());
    }

    Err(io::Error::other("clipboard has no files or image to upload").into())
}

fn run_scp(cm: &Path, local_paths: &[PathBuf], remote_target: &str) -> Result<()> {
    let cm_arg = format!("ControlPath={}", cm.display());
    let mut cmd = Command::new("scp");
    cmd.args(["-q", "-r", "-o", &cm_arg, "--"]);
    cmd.args(local_paths);
    cmd.arg(remote_target);
    let output = cmd.output()?;
    if output.status.success() {
        return Ok(());
    }
    Err(crate::cmd::command_error("scp", &output).into())
}

fn local_wl_paste_list_types() -> Result<Vec<String>> {
    let output = Command::new("wl-paste").arg("--list-types").output()?;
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

fn local_wl_paste_bytes(mime: &str) -> Result<Vec<u8>> {
    let output = Command::new("wl-paste").args(["--type", mime]).output()?;
    if !output.status.success() {
        return Err(crate::cmd::command_error("wl-paste", &output).into());
    }
    Ok(output.stdout)
}

pub(crate) fn copy_local_clipboard_text(text: &str) -> Result<()> {
    // wl-copy forks a background helper that holds stdout/stderr open unless redirected.
    let mut child = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(text.as_bytes())?;
    let status = child.wait()?;
    if !status.success() {
        return Err(io::Error::other(format!("wl-copy exited with status {status}")).into());
    }
    Ok(())
}

fn join_remote_path(dir: &str, name: &str) -> String {
    if dir == "/" {
        format!("/{name}")
    } else {
        format!("{}/{name}", dir.trim_end_matches('/'))
    }
}

fn resolve_active_remote_control_path() -> Result<Option<PathBuf>> {
    if let Ok(active) = hypr::active_window()
        && let Some(cm) = resolve_control_path_from_pid(active.pid)
    {
        return Ok(Some(cm));
    }

    if let Ok(socket) = local_socket_path()
        && let Ok(resp) = send_bridge::<CwdQueryResponse>(
            &socket,
            &BridgeRequest::CwdQuery { control_path: None },
            BRIDGE_TIMEOUT,
        )
        && let Some(cm) = resp.control_path
        && cm.exists()
    {
        return Ok(Some(cm));
    }

    if let Ok(windows) = hypr::query_windows() {
        for win in windows {
            if matches!(
                win.class.as_str(),
                "Alacritty" | "com.mitchellh.ghostty" | "ghostty"
            ) && let Some(cm) = resolve_control_path_from_pid(win.pid)
            {
                return Ok(Some(cm));
            }
        }
    }

    if let Ok(runtime_dir) = paths::xdg_runtime_dir() {
        let mut live = live_control_sockets(&runtime_dir);
        if live.len() == 1 {
            return Ok(live.pop());
        }
    }

    Ok(None)
}

fn send_bridge<T: DeserializeOwned>(
    socket_path: &Path,
    request: &BridgeRequest,
    timeout: Duration,
) -> Result<T> {
    let mut stream = UnixStream::connect(socket_path).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("failed to connect to {}: {error}", socket_path.display()),
        )
    })?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;

    let payload = serde_json::to_string(request)?;
    stream.write_all(payload.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "desktopctl bridge closed the socket without responding",
        )
        .into());
    }

    let response: ResponseEnvelope<T> = serde_json::from_str(line.trim_end()).map_err(|error| {
        crate::invalid_data(format!("invalid response from desktopctl bridge: {error}"))
    })?;
    if response.ok {
        return response.data.ok_or_else(|| {
            crate::invalid_data("desktopctl bridge returned success without data").into()
        });
    }
    Err(io::Error::other(
        response
            .error
            .unwrap_or_else(|| "desktopctl bridge request failed".to_owned()),
    )
    .into())
}

fn is_io_unavailable(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::ConnectionReset
    )
}

fn exec_real_command(name: &str, args: &[String]) -> Result<()> {
    let shim_dir = env::var_os("DESKTOPCTL_SHIM_DIR").map(PathBuf::from);
    let real_bin = find_command_excluding(name, shim_dir.as_deref()).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("{name} not found in PATH outside bridge shims"),
        )
    })?;

    let mut cmd = Command::new(real_bin);
    cmd.args(args);
    if env::var_os("WAYLAND_DISPLAY").is_some_and(|v| v == "desktopctl-bridge") {
        if let Some(real_display) = detect_real_wayland_display() {
            cmd.env("WAYLAND_DISPLAY", real_display);
        } else {
            cmd.env_remove("WAYLAND_DISPLAY");
        }
    }

    let status = cmd.status()?;
    if status.success() {
        return Ok(());
    }
    if let Some(code) = status.code() {
        std::process::exit(code);
    }
    if let Some(sig) = status.signal() {
        std::process::exit(128 + sig);
    }
    std::process::exit(1);
}

fn find_command_excluding(name: &str, excluded_dir: Option<&Path>) -> Option<PathBuf> {
    let excluded_canon = excluded_dir.and_then(|d| fs::canonicalize(d).ok());
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        if let Some(excl) = excluded_dir
            && (dir == excl
                || excluded_canon
                    .as_ref()
                    .is_some_and(|ec| fs::canonicalize(&dir).ok().as_ref() == Some(ec)))
        {
            continue;
        }
        let candidate = dir.join(name);
        if fs::metadata(&candidate)
            .map(|meta| meta.is_file() && (meta.permissions().mode() & 0o111) != 0)
            .unwrap_or(false)
        {
            return Some(candidate);
        }
    }
    None
}

fn detect_real_wayland_display() -> Option<String> {
    let runtime_dir = paths::xdg_runtime_dir().ok()?;
    let mut entries: Vec<String> = fs::read_dir(runtime_dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            if name.starts_with("wayland-") && !name.ends_with(".lock") {
                Some(name)
            } else {
                None
            }
        })
        .collect();
    entries.sort();
    entries.into_iter().next()
}

pub(crate) fn loopback_port_listening(port: u16) -> bool {
    let v4 = SocketAddr::from(([127, 0, 0, 1], port));
    if TcpStream::connect_timeout(&v4, PORT_PROBE_TIMEOUT).is_ok() {
        return true;
    }
    let v6 = SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], port));
    TcpStream::connect_timeout(&v6, PORT_PROBE_TIMEOUT).is_ok()
}

pub(crate) fn validate_http_url(url: &str) -> std::result::Result<(), String> {
    let lower = url.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
        .ok_or_else(|| "only http:// and https:// URLs are permitted".to_owned())?;
    if rest.is_empty() || rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#') {
        return Err("URL is missing a host".to_owned());
    }
    if url.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return Err("URL must not contain whitespace or control characters".to_owned());
    }
    Ok(())
}

pub(crate) fn extract_loopback_target(url: &str) -> Option<LoopbackTarget> {
    if let Some(port) = parse_http_authority_loopback_port(url) {
        return Some(LoopbackTarget::Direct(port));
    }

    let (_, query_and_frag) = url.split_once('?')?;
    let query = query_and_frag.split('#').next().unwrap_or(query_and_frag);
    for pair in query.split('&') {
        let Some((key, raw_val)) = pair.split_once('=') else {
            continue;
        };
        let is_callback = [
            "redirect_uri",
            "redirect_url",
            "callback",
            "callback_uri",
            "return_to",
        ]
        .iter()
        .any(|candidate| key.eq_ignore_ascii_case(candidate));
        if !is_callback {
            continue;
        }
        let decoded = percent_decode(raw_val);
        if let Some(port) = parse_http_authority_loopback_port(&decoded) {
            return Some(LoopbackTarget::Callback(port));
        }
    }
    None
}

fn parse_http_authority_loopback_port(url: &str) -> Option<u16> {
    let (_, after_scheme) = split_http_scheme(url)?;
    let auth_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..auth_end];
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, hp)| hp);

    let (host, port_str) = split_host_port(host_port)?;
    let port: u16 = port_str?.parse().ok()?;
    if port == 0 {
        return None;
    }
    let is_loopback =
        host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]";
    is_loopback.then_some(port)
}

fn split_http_scheme(url: &str) -> Option<(&str, &str)> {
    if url.len() >= 7 && url[..7].eq_ignore_ascii_case("http://") {
        Some((&url[..7], &url[7..]))
    } else if url.len() >= 8 && url[..8].eq_ignore_ascii_case("https://") {
        Some((&url[..8], &url[8..]))
    } else {
        None
    }
}

fn split_host_port(host_port: &str) -> Option<(&str, Option<&str>)> {
    if host_port.starts_with('[') {
        let end = host_port.find(']')?;
        let host = &host_port[..=end];
        let rest = &host_port[end + 1..];
        if rest.is_empty() {
            Some((host, None))
        } else {
            let port = rest.strip_prefix(':')?;
            Some((host, Some(port)))
        }
    } else if let Some((host, port)) = host_port.split_once(':') {
        Some((host, Some(port)))
    } else {
        Some((host_port, None))
    }
}

pub(crate) fn rewrite_url_port(url: &str, new_port: u16) -> String {
    let Some((scheme, after_scheme)) = split_http_scheme(url) else {
        return url.to_owned();
    };
    let auth_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..auth_end];
    let suffix = &after_scheme[auth_end..];
    let (userinfo, host_port) = match authority.rsplit_once('@') {
        Some((u, hp)) => (Some(u), hp),
        None => (None, authority),
    };
    let Some((host, _)) = split_host_port(host_port) else {
        return url.to_owned();
    };

    let mut out = String::with_capacity(url.len() + 8);
    out.push_str(scheme);
    if let Some(u) = userinfo {
        out.push_str(u);
        out.push('@');
    }
    out.push_str(host);
    out.push(':');
    out.push_str(&new_port.to_string());
    out.push_str(suffix);
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_file_uri_list(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| {
            let rest = line.strip_prefix("file://")?;
            let path_part = rest.strip_prefix("localhost").unwrap_or(rest);
            if !path_part.starts_with('/') {
                return None;
            }
            let decoded = percent_decode_strict(path_part);
            Some(PathBuf::from(decoded))
        })
        .filter(|path| path.exists())
        .collect()
}

fn percent_decode_strict(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub(crate) fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub(crate) fn base64_decode(input: &str) -> Result<Vec<u8>> {
    let bytes: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if bytes.len() % 4 != 0 {
        return Err(crate::invalid_data("invalid base64 length").into());
    }

    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for (idx, chunk) in bytes.chunks_exact(4).enumerate() {
        let is_last = idx + 1 == bytes.len() / 4;
        let v0 = b64_val(chunk[0])?;
        let v1 = b64_val(chunk[1])?;
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';
        if (pad2 && !pad3) || ((pad2 || pad3) && !is_last) {
            return Err(crate::invalid_data("invalid base64 padding").into());
        }
        let v2 = if pad2 { 0 } else { b64_val(chunk[2])? };
        let v3 = if pad3 { 0 } else { b64_val(chunk[3])? };
        let triple = (u32::from(v0) << 18)
            | (u32::from(v1) << 12)
            | (u32::from(v2) << 6)
            | u32::from(v3);
        out.push(((triple >> 16) & 0xff) as u8);
        if !pad2 {
            out.push(((triple >> 8) & 0xff) as u8);
        }
        if !pad3 {
            out.push((triple & 0xff) as u8);
        }
    }
    Ok(out)
}

fn b64_val(byte: u8) -> Result<u8> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(crate::invalid_data("invalid base64 character").into()),
    }
}

pub(crate) fn parse_wl_paste_args(args: &[String]) -> std::result::Result<WlPasteArgs, String> {
    let mut parsed = WlPasteArgs::default();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if let Some(mime) = arg.strip_prefix("--type=") {
            parsed.mime = Some(mime.to_owned());
        } else {
            match arg.as_str() {
                "-l" | "--list-types" => parsed.list_types = true,
                "-p" | "--primary" => parsed.primary = true,
                "-n" | "--no-newline" => parsed.no_newline = true,
                "-t" | "--type" => {
                    i += 1;
                    let mime = args
                        .get(i)
                        .ok_or_else(|| "wl-paste: --type requires an argument".to_owned())?;
                    parsed.mime = Some(mime.clone());
                }
                "--" => break,
                other if other.starts_with('-') && other.len() > 2 && !other.starts_with("--") => {
                    for (idx, ch) in other[1..].char_indices() {
                        match ch {
                            'l' => parsed.list_types = true,
                            'p' => parsed.primary = true,
                            'n' => parsed.no_newline = true,
                            't' => {
                                let rest = &other[1 + idx + ch.len_utf8()..];
                                if rest.is_empty() {
                                    i += 1;
                                    let mime = args.get(i).ok_or_else(|| {
                                        "wl-paste: -t requires an argument".to_owned()
                                    })?;
                                    parsed.mime = Some(mime.clone());
                                } else {
                                    parsed.mime = Some(rest.to_owned());
                                }
                                break;
                            }
                            _ => return Err(format!("unsupported wl-paste flag: -{ch}")),
                        }
                    }
                }
                other => return Err(format!("unsupported wl-paste argument: {other}")),
            }
        }
        i += 1;
    }
    Ok(parsed)
}

pub(crate) fn parse_wl_copy_args(args: &[String]) -> std::result::Result<WlCopyArgs, String> {
    let mut parsed = WlCopyArgs::default();
    let mut positional = Vec::new();
    let mut end_of_opts = false;
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if end_of_opts || !arg.starts_with('-') || arg == "-" {
            positional.push(arg.clone());
            i += 1;
            continue;
        }
        if let Some(mime) = arg.strip_prefix("--type=") {
            parsed.mime = Some(mime.to_owned());
        } else {
            match arg.as_str() {
                "-p" | "--primary" => parsed.primary = true,
                "-c" | "--clear" => parsed.clear = true,
                "-n" | "--trim-newline" => parsed.trim_newline = true,
                "-f" | "--foreground" | "-o" | "--paste-once" => {}
                "-t" | "--type" => {
                    i += 1;
                    let mime = args
                        .get(i)
                        .ok_or_else(|| "wl-copy: --type requires an argument".to_owned())?;
                    parsed.mime = Some(mime.clone());
                }
                "--" => end_of_opts = true,
                other if !other.starts_with("--") => {
                    for (idx, ch) in other[1..].char_indices() {
                        match ch {
                            'p' => parsed.primary = true,
                            'c' => parsed.clear = true,
                            'n' => parsed.trim_newline = true,
                            'f' | 'o' => {}
                            't' => {
                                let rest = &other[1 + idx + ch.len_utf8()..];
                                if rest.is_empty() {
                                    i += 1;
                                    let mime = args.get(i).ok_or_else(|| {
                                        "wl-copy: -t requires an argument".to_owned()
                                    })?;
                                    parsed.mime = Some(mime.clone());
                                } else {
                                    parsed.mime = Some(rest.to_owned());
                                }
                                break;
                            }
                            _ => return Err(format!("unsupported wl-copy flag: -{ch}")),
                        }
                    }
                }
                other => return Err(format!("unsupported wl-copy argument: {other}")),
            }
        }
        i += 1;
    }
    if !positional.is_empty() {
        parsed.text = Some(positional.join(" "));
    }
    Ok(parsed)
}

pub(crate) fn parse_ssh_connection(raw: &str) -> Option<(IpAddr, u16, IpAddr, u16)> {
    let mut parts = raw.split_whitespace();
    let local_ip: IpAddr = parts.next()?.parse().ok()?;
    let local_port: u16 = parts.next()?.parse().ok()?;
    let remote_ip: IpAddr = parts.next()?.parse().ok()?;
    let remote_port: u16 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((local_ip, local_port, remote_ip, remote_port))
}

pub(crate) fn parse_proc_net_tcp(contents: &str, ipv6: bool) -> Vec<TcpSocketEntry> {
    let mut entries = Vec::new();
    for line in contents.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 10 {
            continue;
        }
        let Some((local_ip, local_port)) = parse_proc_addr(fields[1], ipv6) else {
            continue;
        };
        let Some((remote_ip, remote_port)) = parse_proc_addr(fields[2], ipv6) else {
            continue;
        };
        let Ok(state) = u8::from_str_radix(fields[3], 16) else {
            continue;
        };
        let Ok(inode) = fields[9].parse::<u64>() else {
            continue;
        };
        entries.push(TcpSocketEntry {
            local_ip,
            local_port,
            remote_ip,
            remote_port,
            state,
            inode,
        });
    }
    entries
}

fn parse_proc_addr(field: &str, ipv6: bool) -> Option<(IpAddr, u16)> {
    let (ip_hex, port_hex) = field.split_once(':')?;
    let port = u16::from_str_radix(port_hex, 16).ok()?;
    let ip = if ipv6 {
        if ip_hex.len() != 32 {
            return None;
        }
        let mut bytes = [0u8; 16];
        for (i, chunk) in ip_hex.as_bytes().chunks_exact(8).enumerate() {
            let chunk_str = std::str::from_utf8(chunk).ok()?;
            let word = u32::from_str_radix(chunk_str, 16).ok()?;
            bytes[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        IpAddr::V6(Ipv6Addr::from(bytes))
    } else {
        if ip_hex.len() != 8 {
            return None;
        }
        let word = u32::from_str_radix(ip_hex, 16).ok()?;
        IpAddr::V4(Ipv4Addr::from(word.to_le_bytes()))
    };
    Some((ip, port))
}

pub(crate) fn parse_proc_net_unix(contents: &str) -> HashMap<u64, PathBuf> {
    let mut map = HashMap::new();
    for line in contents.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 8 {
            continue;
        }
        let Ok(inode) = fields[6].parse::<u64>() else {
            continue;
        };
        let path = fields[7];
        if path.starts_with('/') {
            map.insert(inode, PathBuf::from(path));
        }
    }
    map
}

pub(crate) fn resolve_control_path_from_ssh_connection(ssh_conn: Option<&str>) -> Option<PathBuf> {
    let runtime_dir = paths::xdg_runtime_dir().ok()?;
    let unix_map = fs::read_to_string("/proc/net/unix")
        .ok()
        .map(|s| parse_proc_net_unix(&s))
        .unwrap_or_default();

    if let Some((local_ip, local_port, remote_ip, remote_port)) =
        ssh_conn.and_then(parse_ssh_connection)
    {
        let mut tcp_entries = Vec::new();
        if let Ok(v4) = fs::read_to_string("/proc/net/tcp") {
            tcp_entries.extend(parse_proc_net_tcp(&v4, false));
        }
        if let Ok(v6) = fs::read_to_string("/proc/net/tcp6") {
            tcp_entries.extend(parse_proc_net_tcp(&v6, true));
        }

        let exact_inodes: HashSet<u64> = tcp_entries
            .iter()
            .filter(|e| {
                e.local_ip == local_ip
                    && e.local_port == local_port
                    && e.remote_ip == remote_ip
                    && e.remote_port == remote_port
            })
            .map(|e| e.inode)
            .collect();

        let fallback_inodes: HashSet<u64> = if exact_inodes.is_empty() {
            tcp_entries
                .iter()
                .filter(|e| {
                    e.state == 0x01 && e.remote_ip == remote_ip && e.remote_port == remote_port
                })
                .map(|e| e.inode)
                .collect()
        } else {
            exact_inodes
        };

        if !fallback_inodes.is_empty()
            && let Some(cm) = find_ssh_control_socket_by_tcp_inode(
                &fallback_inodes,
                &unix_map,
                &runtime_dir,
            )
        {
            return Some(cm);
        }
    }

    let mut live = live_control_sockets(&runtime_dir);
    (live.len() == 1).then(|| live.pop()).flatten()
}

fn find_ssh_control_socket_by_tcp_inode(
    tcp_inodes: &HashSet<u64>,
    unix_map: &HashMap<u64, PathBuf>,
    runtime_dir: &Path,
) -> Option<PathBuf> {
    let entries = fs::read_dir("/proc").ok()?;
    for entry in entries.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|s| s.parse::<i64>().ok()) else {
            continue;
        };
        if !is_ssh_pid(pid) {
            continue;
        }
        let inodes = process_socket_inodes(pid);
        if inodes.iter().any(|inode| tcp_inodes.contains(inode))
            && let Some(cm) = control_socket_from_inodes(&inodes, unix_map, runtime_dir)
        {
            return Some(cm);
        }
    }
    None
}

fn live_control_sockets(runtime_dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(runtime_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| is_control_socket_path(path, runtime_dir))
        .collect()
}

fn is_control_socket_path(path: &Path, runtime_dir: &Path) -> bool {
    path.parent() == Some(runtime_dir)
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("ssh-cm-"))
}

fn is_ssh_pid(pid: i64) -> bool {
    fs::read_to_string(format!("/proc/{pid}/comm"))
        .map(|comm| comm.trim() == "ssh")
        .unwrap_or(false)
}

fn process_socket_inodes(pid: i64) -> Vec<u64> {
    fs::read_dir(format!("/proc/{pid}/fd"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let target = fs::read_link(entry.path()).ok()?;
            let text = target.to_str()?;
            text.strip_prefix("socket:[")
                .and_then(|s| s.strip_suffix(']'))
                .and_then(|s| s.parse::<u64>().ok())
        })
        .collect()
}

fn control_socket_from_inodes(
    inodes: &[u64],
    unix_map: &HashMap<u64, PathBuf>,
    runtime_dir: &Path,
) -> Option<PathBuf> {
    inodes
        .iter()
        .filter_map(|inode| unix_map.get(inode))
        .find(|path| is_control_socket_path(path, runtime_dir))
        .cloned()
}

pub(crate) fn resolve_control_path_from_pid(root_pid: i64) -> Option<PathBuf> {
    let runtime_dir = paths::xdg_runtime_dir().ok()?;
    let unix_map = fs::read_to_string("/proc/net/unix")
        .ok()
        .map(|s| parse_proc_net_unix(&s))
        .unwrap_or_default();

    for pid in proc_util::descendants(root_pid) {
        if !is_ssh_pid(pid) {
            continue;
        }
        let inodes = process_socket_inodes(pid);
        if let Some(cm) = control_socket_from_inodes(&inodes, &unix_map, &runtime_dir)
            && cm.exists()
        {
            return Some(cm);
        }
        let args = read_proc_cmdline(pid);
        if let Some(target) = extract_ssh_destination(&args) {
            match target {
                SshCmdTarget::ControlPath(path) => {
                    if path.exists() {
                        return Some(path);
                    }
                }
                SshCmdTarget::Destination { args_for_g } => {
                    if let Some(path) = ssh_resolve_control_path(&args_for_g)
                        && path.exists()
                    {
                        return Some(path);
                    }
                }
            }
        }
    }
    None
}

fn read_proc_cmdline(pid: i64) -> Vec<String> {
    let Ok(bytes) = fs::read(format!("/proc/{pid}/cmdline")) else {
        return Vec::new();
    };
    bytes
        .split(|byte| *byte == 0)
        .filter(|slice| !slice.is_empty())
        .map(|slice| String::from_utf8_lossy(slice).into_owned())
        .collect()
}

fn ssh_resolve_control_path(args_for_g: &[String]) -> Option<PathBuf> {
    let output = Command::new("ssh")
        .arg("-G")
        .args(args_for_g)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout.lines().find_map(|line| {
        let value = line.strip_prefix("controlpath ")?.trim();
        (!value.is_empty() && value != "none").then(|| PathBuf::from(value))
    })
}

pub(crate) fn extract_ssh_destination(args: &[String]) -> Option<SshCmdTarget> {
    const VALUE_OPTS: &[char] = &[
        'B', 'b', 'c', 'D', 'E', 'e', 'F', 'I', 'i', 'J', 'L', 'l', 'm', 'O', 'o', 'P', 'p', 'Q',
        'R', 'S', 'W', 'w',
    ];
    const KEEP_OPTS: &[char] = &['l', 'p', 'F', 'J', 'o'];

    let mut args_for_g = Vec::new();
    let mut i = 1;
    let mut end_of_opts = false;

    while i < args.len() {
        let arg = &args[i];
        if !end_of_opts && arg == "--" {
            end_of_opts = true;
            i += 1;
            continue;
        }
        if !end_of_opts && arg.starts_with('-') && arg.len() > 1 {
            let mut chars = arg[1..].char_indices();
            while let Some((idx, ch)) = chars.next() {
                if VALUE_OPTS.contains(&ch) {
                    let rest = &arg[1 + idx + ch.len_utf8()..];
                    let val = if rest.is_empty() {
                        i += 1;
                        args.get(i)?.clone()
                    } else {
                        rest.to_owned()
                    };
                    if ch == 'S' && val != "none" {
                        return Some(SshCmdTarget::ControlPath(PathBuf::from(val)));
                    }
                    if KEEP_OPTS.contains(&ch) {
                        args_for_g.push(format!("-{ch}"));
                        args_for_g.push(val);
                    }
                    break;
                }
            }
            i += 1;
            continue;
        }

        args_for_g.push(arg.clone());
        return Some(SshCmdTarget::Destination { args_for_g });
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrips_binary_and_padding_lengths() {
        for payload in [
            b"".as_slice(),
            b"f",
            b"fo",
            b"foo",
            b"foob",
            b"fooba",
            b"foobar",
            &[0x00, 0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0xff],
        ] {
            let encoded = base64_encode(payload);
            let decoded = base64_decode(&encoded).expect("valid base64");
            assert_eq!(decoded, payload);
        }
        assert!(base64_decode("abc").is_err());
        assert!(base64_decode("ab=d").is_err());
        assert!(base64_decode("ab$d").is_err());
    }

    #[test]
    fn validate_http_url_accepts_http_and_rejects_bad_schemes_or_controls() {
        assert!(validate_http_url("http://localhost:3000/test?a=1").is_ok());
        assert!(validate_http_url("HTTPS://example.com/auth").is_ok());
        assert!(validate_http_url("file:///etc/passwd").is_err());
        assert!(validate_http_url("javascript:alert(1)").is_err());
        assert!(validate_http_url("https://example.com/foo\nbar").is_err());
        assert!(validate_http_url("https://example.com/foo bar").is_err());
        assert!(validate_http_url("http://").is_err());
    }

    #[test]
    fn extract_loopback_target_handles_direct_and_oauth_callbacks() {
        assert_eq!(
            extract_loopback_target("http://localhost:3000/app"),
            Some(LoopbackTarget::Direct(3000))
        );
        assert_eq!(
            extract_loopback_target("http://127.0.0.1:8080"),
            Some(LoopbackTarget::Direct(8080))
        );
        assert_eq!(
            extract_loopback_target("http://[::1]:5173/vite"),
            Some(LoopbackTarget::Direct(5173))
        );
        assert_eq!(
            extract_loopback_target("https://localhost/no-port"),
            None
        );

        let oauth = "https://accounts.google.com/o/oauth2/v2/auth?client_id=123&redirect_uri=http%3A%2F%2Flocalhost%3A1455%2Fauth%2Fcallback&response_type=code";
        assert_eq!(
            extract_loopback_target(oauth),
            Some(LoopbackTarget::Callback(1455))
        );
        assert_eq!(
            extract_loopback_target("https://example.com/login?callback=http://127.0.0.1:9999/cb"),
            Some(LoopbackTarget::Callback(9999))
        );
    }

    #[test]
    fn rewrite_url_port_updates_ipv4_hostname_and_ipv6() {
        assert_eq!(
            rewrite_url_port("http://localhost:3000/path?q=1#top", 41234),
            "http://localhost:41234/path?q=1#top"
        );
        assert_eq!(
            rewrite_url_port("http://user@127.0.0.1:8080/api", 50000),
            "http://user@127.0.0.1:50000/api"
        );
        assert_eq!(
            rewrite_url_port("http://[::1]:5173/", 49152),
            "http://[::1]:49152/"
        );
    }

    #[test]
    fn proc_net_tcp_and_unix_parsers_decode_addresses_and_inodes() {
        let tcp4 = "\
  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 02004064:D431 01004064:0016 01 00000000:00000000 00:00000000 00000000  1000        0 123456 1 00000000 20 4 30 10 -1
";
        let parsed4 = parse_proc_net_tcp(tcp4, false);
        assert_eq!(parsed4.len(), 1);
        assert_eq!(parsed4[0].local_ip, IpAddr::V4(Ipv4Addr::new(100, 64, 0, 2)));
        assert_eq!(parsed4[0].local_port, 0xD431);
        assert_eq!(parsed4[0].remote_ip, IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1)));
        assert_eq!(parsed4[0].remote_port, 22);
        assert_eq!(parsed4[0].state, 0x01);
        assert_eq!(parsed4[0].inode, 123456);

        let tcp6 = "\
  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000000000000000000001000000:1F90 00000000000000000000000001000000:0016 01 00000000:00000000 00:00000000 00000000  1000        0 654321 1 00000000 20 4 30 10 -1
";
        let parsed6 = parse_proc_net_tcp(tcp6, true);
        assert_eq!(parsed6.len(), 1);
        assert_eq!(parsed6[0].local_ip, IpAddr::V6(Ipv6Addr::LOCALHOST));
        assert_eq!(parsed6[0].local_port, 8080);
        assert_eq!(parsed6[0].remote_port, 22);
        assert_eq!(parsed6[0].inode, 654321);

        let unix = "\
Num       RefCount Protocol Flags    Type St Inode Path
0000000000000000: 00000002 00000000 00010000 0001 01 77777 /run/user/1000/ssh-cm-abc123
0000000000000000: 00000002 00000000 00000000 0001 03 88888 @abstract
";
        let unix_map = parse_proc_net_unix(unix);
        assert_eq!(
            unix_map.get(&77777),
            Some(&PathBuf::from("/run/user/1000/ssh-cm-abc123"))
        );
        assert!(!unix_map.contains_key(&88888));
    }

    #[test]
    fn extract_ssh_destination_handles_flags_clustered_opts_and_explicit_socket() {
        let args: Vec<String> = ["ssh", "-tt", "-p2222", "-l", "kevin", "desktop", "tmux"]
            .into_iter()
            .map(ToOwned::to_owned)
            .collect();
        assert_eq!(
            extract_ssh_destination(&args),
            Some(SshCmdTarget::Destination {
                args_for_g: vec![
                    "-p".into(),
                    "2222".into(),
                    "-l".into(),
                    "kevin".into(),
                    "desktop".into(),
                ],
            })
        );

        let explicit: Vec<String> = ["ssh", "-S", "/run/user/1000/ssh-cm-xyz", "desktop"]
            .into_iter()
            .map(ToOwned::to_owned)
            .collect();
        assert_eq!(
            extract_ssh_destination(&explicit),
            Some(SshCmdTarget::ControlPath(PathBuf::from(
                "/run/user/1000/ssh-cm-xyz"
            )))
        );
    }

    #[test]
    fn wl_paste_and_wl_copy_arg_parsers_handle_common_flags() {
        let paste_args: Vec<String> = ["-pn", "--type=image/png"]
            .into_iter()
            .map(ToOwned::to_owned)
            .collect();
        assert_eq!(
            parse_wl_paste_args(&paste_args).expect("valid paste args"),
            WlPasteArgs {
                list_types: false,
                mime: Some("image/png".to_owned()),
                primary: true,
                no_newline: true,
            }
        );

        let copy_args: Vec<String> = ["-t", "text/plain", "-n", "hello", "world"]
            .into_iter()
            .map(ToOwned::to_owned)
            .collect();
        assert_eq!(
            parse_wl_copy_args(&copy_args).expect("valid copy args"),
            WlCopyArgs {
                mime: Some("text/plain".to_owned()),
                primary: false,
                clear: false,
                trim_newline: true,
                text: Some("hello world".to_owned()),
            }
        );
    }
}
