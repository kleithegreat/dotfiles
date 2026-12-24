use crate::{
    Result,
    bridge::{self, BRIDGE_TIMEOUT, BridgeRequest, ClipboardListResponse, ClipboardReadResponse},
    paths,
};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use std::{
    collections::{HashMap, VecDeque},
    env,
    fs::{self, Permissions},
    io::{self, Read, Write},
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

const WAYLAND_DISPLAY_ID: u32 = 1;
const SERVER_ID_START: u32 = 0xFF00_0000;
const MAX_CLIPBOARD_BYTES: usize = 32 * 1024 * 1024;
const MAX_MESSAGE_BYTES: usize = 64 * 1024;

const DISPLAY_OP_SYNC: u16 = 0;
const DISPLAY_OP_GET_REGISTRY: u16 = 1;
const DISPLAY_EVT_ERROR: u16 = 0;
const DISPLAY_EVT_DELETE_ID: u16 = 1;

const REGISTRY_OP_BIND: u16 = 0;
const REGISTRY_EVT_GLOBAL: u16 = 0;

const CALLBACK_EVT_DONE: u16 = 0;

const SEAT_OP_GET_POINTER: u16 = 0;
const SEAT_OP_GET_KEYBOARD: u16 = 1;
const SEAT_OP_GET_TOUCH: u16 = 2;
const SEAT_OP_RELEASE: u16 = 3;
const SEAT_EVT_CAPABILITIES: u16 = 0;
const SEAT_EVT_NAME: u16 = 1;

const MANAGER_OP_CREATE_DATA_SOURCE: u16 = 0;
const MANAGER_OP_GET_DATA_DEVICE: u16 = 1;
const MANAGER_OP_DESTROY: u16 = 2;

const DEVICE_OP_SET_SELECTION: u16 = 0;
const DEVICE_OP_DESTROY: u16 = 1;
const DEVICE_OP_SET_PRIMARY_SELECTION: u16 = 2;
const DEVICE_EVT_DATA_OFFER: u16 = 0;
const DEVICE_EVT_SELECTION: u16 = 1;
const DEVICE_EVT_PRIMARY_SELECTION: u16 = 3;

const SOURCE_OP_OFFER: u16 = 0;
const SOURCE_OP_DESTROY: u16 = 1;
const SOURCE_EVT_SEND: u16 = 0;
const SOURCE_EVT_CANCELLED: u16 = 1;

const OFFER_OP_RECEIVE: u16 = 0;
const OFFER_OP_DESTROY: u16 = 1;
const OFFER_EVT_OFFER: u16 = 0;

static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_shutdown_signal(_sig: libc::c_int) {
    SHUTDOWN_REQUESTED.store(true, Ordering::SeqCst);
}

fn install_signal_handlers() {
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = handle_shutdown_signal as *const () as usize;
        libc::sigemptyset(&mut action.sa_mask);
        action.sa_flags = 0;
        libc::sigaction(libc::SIGINT, &action, std::ptr::null_mut());
        libc::sigaction(libc::SIGTERM, &action, std::ptr::null_mut());
    }
}

pub(crate) fn run(socket: Option<PathBuf>, bridge_socket: Option<PathBuf>) -> Result<()> {
    SHUTDOWN_REQUESTED.store(false, Ordering::SeqCst);
    install_signal_handlers();

    let (listener, owned_socket_path) = acquire_listener(socket)?;
    let _cleanup = SocketCleanup(owned_socket_path);
    let bridge_socket = Arc::new(match bridge_socket {
        Some(path) => path,
        None => bridge::remote_socket_path()?,
    });

    serve_listener(&listener, &bridge_socket, &SHUTDOWN_REQUESTED)
}

struct SocketCleanup(Option<PathBuf>);

impl Drop for SocketCleanup {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_file(path);
        }
    }
}

fn acquire_listener(socket: Option<PathBuf>) -> Result<(UnixListener, Option<PathBuf>)> {
    if socket.is_none()
        && let Some(listener) = take_systemd_socket()?
    {
        return Ok((listener, None));
    }

    let path = match socket {
        Some(path) => path,
        None => paths::xdg_runtime_dir()?.join("desktopctl-bridge"),
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if path.exists() {
        fs::remove_file(&path)?;
    }
    let listener = UnixListener::bind(&path)?;
    fs::set_permissions(&path, Permissions::from_mode(0o600))?;
    Ok((listener, Some(path)))
}

fn take_systemd_socket() -> io::Result<Option<UnixListener>> {
    let Ok(pid_str) = env::var("LISTEN_PID") else {
        return Ok(None);
    };
    let Ok(fds_str) = env::var("LISTEN_FDS") else {
        return Ok(None);
    };
    let Ok(pid) = pid_str.parse::<u32>() else {
        return Ok(None);
    };
    let Ok(fds) = fds_str.parse::<usize>() else {
        return Ok(None);
    };
    if pid != std::process::id() || fds < 1 {
        return Ok(None);
    }
    let fd = unsafe { OwnedFd::from_raw_fd(3) };
    Ok(Some(UnixListener::from(fd)))
}

fn serve_listener(
    listener: &UnixListener,
    bridge_socket: &Arc<PathBuf>,
    shutdown: &AtomicBool,
) -> Result<()> {
    listener.set_nonblocking(true)?;
    let mut pfd = libc::pollfd {
        fd: listener.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };

    while !shutdown.load(Ordering::SeqCst) {
        pfd.revents = 0;
        let rc = unsafe { libc::poll(&mut pfd, 1, 250) };
        if rc < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err.into());
        }
        if rc == 0 {
            continue;
        }
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let bridge_socket = Arc::clone(bridge_socket);
                    thread::spawn(move || {
                        let _ = handle_client(stream, bridge_socket);
                    });
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(err.into()),
            }
        }
    }

    Ok(())
}

#[derive(Clone)]
struct ConnWriter(Arc<Mutex<UnixStream>>);

impl ConnWriter {
    fn send_msg(
        &self,
        object_id: u32,
        opcode: u16,
        payload: &[u8],
        fd: Option<BorrowedFd<'_>>,
    ) -> io::Result<()> {
        let total_len = 8 + payload.len();
        debug_assert!(total_len.is_multiple_of(4) && total_len <= u16::MAX as usize);

        let mut frame = Vec::with_capacity(total_len);
        frame.extend_from_slice(&object_id.to_ne_bytes());
        let size_op = ((total_len as u32) << 16) | u32::from(opcode);
        frame.extend_from_slice(&size_op.to_ne_bytes());
        frame.extend_from_slice(payload);

        let guard = self
            .0
            .lock()
            .map_err(|_| io::Error::other("wayland client writer lock poisoned"))?;
        send_all_with_fd(guard.as_raw_fd(), &frame, fd)
    }

    fn delete_id(&self, client_id: u32) -> io::Result<()> {
        if client_id >= SERVER_ID_START {
            return Ok(());
        }
        self.send_msg(
            WAYLAND_DISPLAY_ID,
            DISPLAY_EVT_DELETE_ID,
            &client_id.to_ne_bytes(),
            None,
        )
    }

    fn send_error(&self, object_id: u32, code: u32, message: &str) -> io::Result<()> {
        let mut payload = Vec::new();
        push_u32(&mut payload, object_id);
        push_u32(&mut payload, code);
        push_string(&mut payload, message);
        self.send_msg(WAYLAND_DISPLAY_ID, DISPLAY_EVT_ERROR, &payload, None)
    }
}

#[derive(Clone, Copy)]
enum ProtocolFamily {
    Wlr,
    Ext,
}

enum WaylandObject {
    Display,
    Registry,
    Seat,
    Manager {
        family: ProtocolFamily,
        version: u32,
    },
    DataDevice {
        has_primary: bool,
    },
    DataSource {
        mimes: Vec<String>,
        used: bool,
    },
    DataOffer {
        primary: bool,
    },
    Inert,
}

struct ClientState {
    writer: ConnWriter,
    bridge_socket: Arc<PathBuf>,
    objects: HashMap<u32, WaylandObject>,
    next_server_id: u32,
}

impl ClientState {
    fn new(writer: ConnWriter, bridge_socket: Arc<PathBuf>) -> Self {
        let mut objects = HashMap::new();
        objects.insert(WAYLAND_DISPLAY_ID, WaylandObject::Display);
        Self {
            writer,
            bridge_socket,
            objects,
            next_server_id: SERVER_ID_START,
        }
    }

    fn alloc_server_id(&mut self) -> u32 {
        let id = self.next_server_id;
        self.next_server_id = self.next_server_id.wrapping_add(1);
        id
    }

    fn register_client_object(&mut self, id: u32, obj: WaylandObject) -> io::Result<()> {
        if id == 0 || id >= SERVER_ID_START || self.objects.contains_key(&id) {
            let _ = self.writer.send_error(
                WAYLAND_DISPLAY_ID,
                1,
                &format!("invalid or duplicate object id {id}"),
            );
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("invalid or duplicate object id {id}"),
            ));
        }
        self.objects.insert(id, obj);
        Ok(())
    }

    fn destroy_client_object(&mut self, id: u32) -> io::Result<()> {
        self.objects.remove(&id);
        self.writer.delete_id(id)
    }
}

fn handle_client(stream: UnixStream, bridge_socket: Arc<PathBuf>) -> io::Result<()> {
    let read_fd = stream.as_raw_fd();
    let writer = ConnWriter(Arc::new(Mutex::new(stream)));
    let mut state = ClientState::new(writer, bridge_socket);
    let mut buf = Vec::with_capacity(4096);
    let mut fds = VecDeque::new();

    loop {
        let got_bytes = recv_into(&mut buf, &mut fds, read_fd)?;

        while buf.len() >= 8 {
            let object_id = u32::from_ne_bytes(buf[0..4].try_into().unwrap());
            let size_op = u32::from_ne_bytes(buf[4..8].try_into().unwrap());
            let total_len = (size_op >> 16) as usize;
            let opcode = (size_op & 0xffff) as u16;

            if total_len < 8 || !total_len.is_multiple_of(4) || total_len > MAX_MESSAGE_BYTES {
                let _ = state.writer.send_error(
                    WAYLAND_DISPLAY_ID,
                    1,
                    &format!("invalid message length {total_len}"),
                );
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid wayland message length",
                ));
            }
            if buf.len() < total_len {
                break;
            }

            let payload = buf[8..total_len].to_vec();
            buf.drain(..total_len);
            dispatch_message(&mut state, object_id, opcode, &payload, &mut fds)?;
        }

        if !got_bytes {
            return Ok(());
        }
    }
}

fn dispatch_message(
    state: &mut ClientState,
    object_id: u32,
    opcode: u16,
    payload: &[u8],
    fds: &mut VecDeque<OwnedFd>,
) -> io::Result<()> {
    let mut cursor = WireReader::new(payload);
    match state.objects.get(&object_id) {
        Some(WaylandObject::Display) => match opcode {
            DISPLAY_OP_SYNC => {
                let callback_id = cursor.read_u32()?;
                cursor.finish()?;
                let mut done_payload = Vec::with_capacity(4);
                push_u32(&mut done_payload, 0);
                state
                    .writer
                    .send_msg(callback_id, CALLBACK_EVT_DONE, &done_payload, None)?;
                state.writer.delete_id(callback_id)?;
            }
            DISPLAY_OP_GET_REGISTRY => {
                let registry_id = cursor.read_u32()?;
                cursor.finish()?;
                state.register_client_object(registry_id, WaylandObject::Registry)?;
                send_global(&state.writer, registry_id, 1, "wl_seat", 5)?;
                send_global(
                    &state.writer,
                    registry_id,
                    2,
                    "zwlr_data_control_manager_v1",
                    2,
                )?;
                send_global(
                    &state.writer,
                    registry_id,
                    3,
                    "ext_data_control_manager_v1",
                    1,
                )?;
            }
            _ => {
                return Err(protocol_error(&state.writer, object_id, opcode));
            }
        },
        Some(WaylandObject::Registry) => match opcode {
            REGISTRY_OP_BIND => {
                let name = cursor.read_u32()?;
                let iface = cursor.read_string()?;
                let version = cursor.read_u32()?;
                let new_id = cursor.read_u32()?;
                cursor.finish()?;
                handle_registry_bind(state, name, &iface, version, new_id)?;
            }
            _ => {
                return Err(protocol_error(&state.writer, object_id, opcode));
            }
        },
        Some(WaylandObject::Seat) => match opcode {
            SEAT_OP_GET_POINTER | SEAT_OP_GET_KEYBOARD | SEAT_OP_GET_TOUCH => {
                let id = cursor.read_u32()?;
                cursor.finish()?;
                state.register_client_object(id, WaylandObject::Inert)?;
            }
            SEAT_OP_RELEASE => {
                cursor.finish()?;
                state.destroy_client_object(object_id)?;
            }
            _ => {
                return Err(protocol_error(&state.writer, object_id, opcode));
            }
        },
        Some(WaylandObject::Manager { family, version }) => {
            let family = *family;
            let version = *version;
            match opcode {
                MANAGER_OP_CREATE_DATA_SOURCE => {
                    let source_id = cursor.read_u32()?;
                    cursor.finish()?;
                    state.register_client_object(
                        source_id,
                        WaylandObject::DataSource {
                            mimes: Vec::new(),
                            used: false,
                        },
                    )?;
                }
                MANAGER_OP_GET_DATA_DEVICE => {
                    let device_id = cursor.read_u32()?;
                    let _seat_id = cursor.read_u32()?;
                    cursor.finish()?;
                    let has_primary = matches!(family, ProtocolFamily::Ext) || version >= 2;
                    state.register_client_object(
                        device_id,
                        WaylandObject::DataDevice { has_primary },
                    )?;
                    advertise_initial_selections(state, device_id, has_primary)?;
                }
                MANAGER_OP_DESTROY => {
                    cursor.finish()?;
                    state.destroy_client_object(object_id)?;
                }
                _ => {
                    return Err(protocol_error(&state.writer, object_id, opcode));
                }
            }
        }
        Some(WaylandObject::DataDevice { has_primary }) => {
            let has_primary = *has_primary;
            match opcode {
                DEVICE_OP_SET_SELECTION | DEVICE_OP_SET_PRIMARY_SELECTION => {
                    let source_id = cursor.read_u32()?;
                    cursor.finish()?;
                    let primary = opcode == DEVICE_OP_SET_PRIMARY_SELECTION;
                    if primary && !has_primary {
                        return Ok(());
                    }
                    handle_set_selection(state, object_id, source_id, primary)?;
                }
                DEVICE_OP_DESTROY => {
                    cursor.finish()?;
                    state.destroy_client_object(object_id)?;
                }
                _ => {
                    return Err(protocol_error(&state.writer, object_id, opcode));
                }
            }
        }
        Some(WaylandObject::DataSource { .. }) => match opcode {
            SOURCE_OP_OFFER => {
                let mime = cursor.read_string()?;
                cursor.finish()?;
                if let Some(WaylandObject::DataSource { mimes, used }) =
                    state.objects.get_mut(&object_id)
                {
                    if *used {
                        let _ = state.writer.send_error(
                            object_id,
                            1,
                            "offer sent after set_selection",
                        );
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "offer sent after set_selection",
                        ));
                    }
                    mimes.push(mime);
                }
            }
            SOURCE_OP_DESTROY => {
                cursor.finish()?;
                state.destroy_client_object(object_id)?;
            }
            _ => {
                return Err(protocol_error(&state.writer, object_id, opcode));
            }
        },
        Some(WaylandObject::DataOffer { primary }) => {
            let primary = *primary;
            match opcode {
                OFFER_OP_RECEIVE => {
                    let mime = cursor.read_string()?;
                    cursor.finish()?;
                    let fd = fds.pop_front().ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::InvalidData,
                            "data_offer.receive missing fd",
                        )
                    })?;
                    let bridge_socket = Arc::clone(&state.bridge_socket);
                    thread::spawn(move || {
                        serve_offer_receive(&bridge_socket, mime, primary, fd);
                    });
                }
                OFFER_OP_DESTROY => {
                    cursor.finish()?;
                    state.objects.remove(&object_id);
                }
                _ => {
                    return Err(protocol_error(&state.writer, object_id, opcode));
                }
            }
        }
        Some(WaylandObject::Inert) => {}
        None => {
            return Err(protocol_error(&state.writer, object_id, opcode));
        }
    }

    Ok(())
}

fn protocol_error(writer: &ConnWriter, object_id: u32, opcode: u16) -> io::Error {
    let msg = format!("unknown object {object_id} or opcode {opcode}");
    let _ = writer.send_error(object_id, 1, &msg);
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

fn send_global(
    writer: &ConnWriter,
    registry_id: u32,
    name: u32,
    interface: &str,
    version: u32,
) -> io::Result<()> {
    let mut payload = Vec::new();
    push_u32(&mut payload, name);
    push_string(&mut payload, interface);
    push_u32(&mut payload, version);
    writer.send_msg(registry_id, REGISTRY_EVT_GLOBAL, &payload, None)
}

fn handle_registry_bind(
    state: &mut ClientState,
    name: u32,
    iface: &str,
    version: u32,
    new_id: u32,
) -> io::Result<()> {
    match (name, iface) {
        (1, "wl_seat") => {
            state.register_client_object(new_id, WaylandObject::Seat)?;
            let mut caps = Vec::with_capacity(4);
            push_u32(&mut caps, 0);
            state
                .writer
                .send_msg(new_id, SEAT_EVT_CAPABILITIES, &caps, None)?;
            if version >= 2 {
                let mut seat_name = Vec::new();
                push_string(&mut seat_name, "seat0");
                state
                    .writer
                    .send_msg(new_id, SEAT_EVT_NAME, &seat_name, None)?;
            }
        }
        (2, "zwlr_data_control_manager_v1") => {
            state.register_client_object(
                new_id,
                WaylandObject::Manager {
                    family: ProtocolFamily::Wlr,
                    version: version.min(2),
                },
            )?;
        }
        (3, "ext_data_control_manager_v1") => {
            state.register_client_object(
                new_id,
                WaylandObject::Manager {
                    family: ProtocolFamily::Ext,
                    version: version.min(1),
                },
            )?;
        }
        _ => {
            let msg = format!("unknown global name={name} interface={iface}");
            let _ = state.writer.send_error(WAYLAND_DISPLAY_ID, 0, &msg);
            return Err(io::Error::new(io::ErrorKind::InvalidData, msg));
        }
    }
    Ok(())
}

fn advertise_initial_selections(
    state: &mut ClientState,
    device_id: u32,
    has_primary: bool,
) -> io::Result<()> {
    advertise_one_selection(state, device_id, false)?;
    if has_primary {
        advertise_one_selection(state, device_id, true)?;
    }
    Ok(())
}

fn advertise_one_selection(
    state: &mut ClientState,
    device_id: u32,
    primary: bool,
) -> io::Result<()> {
    let types = bridge::send_bridge::<ClipboardListResponse>(
        &state.bridge_socket,
        &BridgeRequest::ClipboardList { primary },
        BRIDGE_TIMEOUT,
    )
    .map(|resp| resp.types)
    .unwrap_or_default();

    let selection_opcode = if primary {
        DEVICE_EVT_PRIMARY_SELECTION
    } else {
        DEVICE_EVT_SELECTION
    };

    if types.is_empty() {
        return state
            .writer
            .send_msg(device_id, selection_opcode, &0u32.to_ne_bytes(), None);
    }

    let offer_id = state.alloc_server_id();
    state
        .objects
        .insert(offer_id, WaylandObject::DataOffer { primary });
    state
        .writer
        .send_msg(device_id, DEVICE_EVT_DATA_OFFER, &offer_id.to_ne_bytes(), None)?;

    for mime in &types {
        let mut payload = Vec::new();
        push_string(&mut payload, mime);
        state
            .writer
            .send_msg(offer_id, OFFER_EVT_OFFER, &payload, None)?;
    }

    state
        .writer
        .send_msg(device_id, selection_opcode, &offer_id.to_ne_bytes(), None)
}

fn serve_offer_receive(bridge_socket: &Path, mime: String, primary: bool, fd: OwnedFd) {
    let request = BridgeRequest::ClipboardRead {
        mime,
        primary,
    };
    let Ok(resp) =
        bridge::send_bridge::<ClipboardReadResponse>(bridge_socket, &request, BRIDGE_TIMEOUT)
    else {
        return;
    };
    if !resp.found {
        return;
    }
    let Ok(bytes) = BASE64.decode(&resp.data_b64) else {
        return;
    };
    let mut file = fs::File::from(fd);
    let _ = file.write_all(&bytes);
}

fn clear_clipboard(bridge_socket: &Path, primary: bool) {
    let _ = bridge::send_bridge::<serde_json::Value>(
        bridge_socket,
        &BridgeRequest::ClipboardWrite {
            mime: None,
            primary,
            clear: true,
            data_b64: String::new(),
        },
        BRIDGE_TIMEOUT,
    );
}

fn handle_set_selection(
    state: &mut ClientState,
    device_id: u32,
    source_id: u32,
    primary: bool,
) -> io::Result<()> {
    if source_id == 0 {
        clear_clipboard(&state.bridge_socket, primary);
        return Ok(());
    }

    let mimes = match state.objects.get_mut(&source_id) {
        Some(WaylandObject::DataSource { mimes, used }) => {
            if *used {
                let _ = state
                    .writer
                    .send_error(device_id, 1, "source already used");
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "source already used",
                ));
            }
            *used = true;
            mimes.clone()
        }
        _ => {
            let _ = state
                .writer
                .send_error(device_id, 1, "invalid data source");
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid data source",
            ));
        }
    };

    let Some(mime) = pick_preferred_mime(&mimes) else {
        clear_clipboard(&state.bridge_socket, primary);
        let _ = state
            .writer
            .send_msg(source_id, SOURCE_EVT_CANCELLED, &[], None);
        return Ok(());
    };

    let (read_fd, write_fd) = create_pipe()?;
    let mut payload = Vec::new();
    push_string(&mut payload, &mime);
    state.writer.send_msg(
        source_id,
        SOURCE_EVT_SEND,
        &payload,
        Some(write_fd.as_fd()),
    )?;
    drop(write_fd);

    let writer = state.writer.clone();
    let bridge_socket = Arc::clone(&state.bridge_socket);
    thread::spawn(move || {
        serve_source_upload(&bridge_socket, &writer, source_id, mime, primary, read_fd);
    });

    Ok(())
}

fn serve_source_upload(
    bridge_socket: &Path,
    writer: &ConnWriter,
    source_id: u32,
    mime: String,
    primary: bool,
    read_fd: OwnedFd,
) {
    let mut file = fs::File::from(read_fd);
    let mut limited = (&mut file).take((MAX_CLIPBOARD_BYTES + 1) as u64);
    let mut bytes = Vec::new();
    if limited.read_to_end(&mut bytes).is_ok() && bytes.len() <= MAX_CLIPBOARD_BYTES {
        let _ = bridge::send_bridge::<serde_json::Value>(
            bridge_socket,
            &BridgeRequest::ClipboardWrite {
                mime: Some(mime),
                primary,
                clear: false,
                data_b64: BASE64.encode(&bytes),
            },
            BRIDGE_TIMEOUT,
        );
    }
    let _ = writer.send_msg(source_id, SOURCE_EVT_CANCELLED, &[], None);
}

pub(crate) fn pick_preferred_mime(offered: &[String]) -> Option<String> {
    const IMAGE_PREFS: &[&str] = &["image/png", "image/jpeg", "image/webp", "image/gif"];
    const TEXT_PREFS: &[&str] = &["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];

    for pref in IMAGE_PREFS {
        if offered.iter().any(|mime| mime == pref) {
            return Some((*pref).to_owned());
        }
    }
    if let Some(img) = offered.iter().find(|mime| mime.starts_with("image/")) {
        return Some(img.clone());
    }
    for pref in TEXT_PREFS {
        if offered.iter().any(|mime| mime == pref) {
            return Some((*pref).to_owned());
        }
    }
    if let Some(txt) = offered.iter().find(|mime| mime.starts_with("text/")) {
        return Some(txt.clone());
    }
    offered.first().cloned()
}

fn create_pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0i32; 2];
    let rc = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) };
    if rc < 0 {
        return Err(io::Error::last_os_error());
    }
    let read_fd = unsafe { OwnedFd::from_raw_fd(fds[0]) };
    let write_fd = unsafe { OwnedFd::from_raw_fd(fds[1]) };
    Ok((read_fd, write_fd))
}

fn recv_into(buf: &mut Vec<u8>, fds: &mut VecDeque<OwnedFd>, fd: i32) -> io::Result<bool> {
    let mut data = [0u8; 4096];
    let mut cmsg_buf = [0u64; 32];
    let mut iov = libc::iovec {
        iov_base: data.as_mut_ptr().cast(),
        iov_len: data.len(),
    };

    loop {
        let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = cmsg_buf.as_mut_ptr().cast();
        msg.msg_controllen = std::mem::size_of_val(&cmsg_buf) as _;

        let n = unsafe { libc::recvmsg(fd, &mut msg, libc::MSG_CMSG_CLOEXEC) };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }

        unsafe {
            let mut cmsg = libc::CMSG_FIRSTHDR(&msg);
            while !cmsg.is_null() {
                if (*cmsg).cmsg_level == libc::SOL_SOCKET && (*cmsg).cmsg_type == libc::SCM_RIGHTS {
                    let hdr_len = libc::CMSG_LEN(0) as usize;
                    let total = (*cmsg).cmsg_len as usize;
                    if total >= hdr_len {
                        let data_ptr = libc::CMSG_DATA(cmsg);
                        let fd_count = (total - hdr_len) / std::mem::size_of::<i32>();
                        for idx in 0..fd_count {
                            let raw_fd = std::ptr::read_unaligned(
                                data_ptr.add(idx * std::mem::size_of::<i32>()).cast::<i32>(),
                            );
                            if raw_fd >= 0 {
                                fds.push_back(OwnedFd::from_raw_fd(raw_fd));
                            }
                        }
                    }
                }
                cmsg = libc::CMSG_NXTHDR(&msg, cmsg);
            }
        }

        if n == 0 {
            return Ok(false);
        }
        buf.extend_from_slice(&data[..n as usize]);
        return Ok(true);
    }
}

fn send_all_with_fd(fd: i32, data: &[u8], send_fd: Option<BorrowedFd<'_>>) -> io::Result<()> {
    let mut offset = 0usize;
    let mut pending_fd = send_fd.map(|f| f.as_raw_fd());

    while offset < data.len() {
        let slice = &data[offset..];
        let mut iov = libc::iovec {
            iov_base: slice.as_ptr().cast_mut().cast(),
            iov_len: slice.len(),
        };
        let mut cmsg_buf = [0u64; 8];
        let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;

        if let Some(raw_fd) = pending_fd {
            let cmsg_space = unsafe { libc::CMSG_SPACE(std::mem::size_of::<i32>() as _) } as usize;
            msg.msg_control = cmsg_buf.as_mut_ptr().cast();
            msg.msg_controllen = cmsg_space as _;
            unsafe {
                let cmsg = libc::CMSG_FIRSTHDR(&msg);
                (*cmsg).cmsg_level = libc::SOL_SOCKET;
                (*cmsg).cmsg_type = libc::SCM_RIGHTS;
                (*cmsg).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<i32>() as _) as _;
                std::ptr::write_unaligned(libc::CMSG_DATA(cmsg).cast::<i32>(), raw_fd);
            }
        }

        let n = unsafe { libc::sendmsg(fd, &msg, libc::MSG_NOSIGNAL) };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "wayland socket sendmsg wrote 0 bytes",
            ));
        }
        pending_fd = None;
        offset += n as usize;
    }

    Ok(())
}

struct WireReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> WireReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn read_u32(&mut self) -> io::Result<u32> {
        if self.pos + 4 > self.data.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "truncated wayland u32",
            ));
        }
        let val = u32::from_ne_bytes(self.data[self.pos..self.pos + 4].try_into().unwrap());
        self.pos += 4;
        Ok(val)
    }

    fn read_string(&mut self) -> io::Result<String> {
        let len = self.read_u32()? as usize;
        if len == 0 {
            return Ok(String::new());
        }
        let padded = (len + 3) & !3;
        if self.pos + padded > self.data.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "truncated wayland string",
            ));
        }
        let raw = &self.data[self.pos..self.pos + len - 1];
        self.pos += padded;
        String::from_utf8(raw.to_vec()).map_err(|err| {
            io::Error::new(io::ErrorKind::InvalidData, format!("invalid utf-8: {err}"))
        })
    }

    fn finish(&self) -> io::Result<()> {
        if self.pos != self.data.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "trailing bytes in wayland message",
            ));
        }
        Ok(())
    }
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_ne_bytes());
}

fn push_string(out: &mut Vec<u8>, value: &str) {
    let bytes = value.as_bytes();
    let len = bytes.len() + 1;
    push_u32(out, len as u32);
    out.extend_from_slice(bytes);
    out.push(0);
    let pad = (4 - (len % 4)) % 4;
    out.resize(out.len() + pad, 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::io::{BufRead, BufReader};
    use std::{process::Command, time::Duration};

    type SharedClipboard = Arc<Mutex<(Option<String>, Vec<u8>, bool)>>;

    fn write_wire_msg(stream: &UnixStream, object_id: u32, opcode: u16, payload: &[u8]) {
        let total_len = 8 + payload.len();
        let mut frame = Vec::with_capacity(total_len);
        frame.extend_from_slice(&object_id.to_ne_bytes());
        frame.extend_from_slice(&(((total_len as u32) << 16) | u32::from(opcode)).to_ne_bytes());
        frame.extend_from_slice(payload);
        send_all_with_fd(stream.as_raw_fd(), &frame, None).expect("send wire msg");
    }

    fn read_wire_msg(
        buf: &mut Vec<u8>,
        fds: &mut VecDeque<OwnedFd>,
        fd: i32,
    ) -> (u32, u16, Vec<u8>) {
        loop {
            if buf.len() >= 8 {
                let object_id = u32::from_ne_bytes(buf[0..4].try_into().unwrap());
                let size_op = u32::from_ne_bytes(buf[4..8].try_into().unwrap());
                let total_len = (size_op >> 16) as usize;
                let opcode = (size_op & 0xffff) as u16;
                if buf.len() >= total_len {
                    let payload = buf[8..total_len].to_vec();
                    buf.drain(..total_len);
                    if object_id == WAYLAND_DISPLAY_ID && opcode == DISPLAY_EVT_DELETE_ID {
                        continue;
                    }
                    return (object_id, opcode, payload);
                }
            }
            assert!(recv_into(buf, fds, fd).expect("recv wire msg"), "unexpected EOF");
        }
    }

    fn spawn_mock_bridge(
        bridge_sock: &Path,
        initial_mime: &str,
        initial_bytes: Vec<u8>,
    ) -> (Arc<AtomicBool>, SharedClipboard, thread::JoinHandle<()>) {
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new((
            Some(initial_mime.to_owned()),
            initial_bytes,
            false,
        )));

        let listener = UnixListener::bind(bridge_sock).expect("bind mock bridge");
        listener.set_nonblocking(true).expect("nonblocking");

        let stop_bg = Arc::clone(&stop);
        let state_bg = Arc::clone(&state);
        let handle = thread::spawn(move || {
            while !stop_bg.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let mut line = String::new();
                        let mut reader = BufReader::new(&stream);
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            continue;
                        }
                        let req: BridgeRequest =
                            serde_json::from_str(line.trim()).expect("valid bridge request");
                        let guard = state_bg.lock().unwrap();
                        let resp = match req {
                            BridgeRequest::ClipboardList { primary } => {
                                let types = if !primary && !guard.2 {
                                    guard.0.clone().into_iter().collect()
                                } else {
                                    Vec::new()
                                };
                                serde_json::json!({ "ok": true, "data": { "types": types } })
                            }
                            BridgeRequest::ClipboardRead { primary, .. } => {
                                if !primary && !guard.2 && guard.0.is_some() {
                                    serde_json::json!({
                                        "ok": true,
                                        "data": {
                                            "found": true,
                                            "data_b64": BASE64.encode(&guard.1),
                                        }
                                    })
                                } else {
                                    serde_json::json!({
                                        "ok": true,
                                        "data": { "found": false, "data_b64": "" }
                                    })
                                }
                            }
                            BridgeRequest::ClipboardWrite {
                                mime,
                                clear,
                                data_b64,
                                ..
                            } => {
                                drop(guard);
                                let mut guard = state_bg.lock().unwrap();
                                if clear {
                                    guard.0 = None;
                                    guard.1.clear();
                                    guard.2 = true;
                                } else {
                                    guard.0 = mime;
                                    guard.1 = BASE64.decode(&data_b64).expect("base64");
                                    guard.2 = false;
                                }
                                serde_json::json!({ "ok": true, "data": {} })
                            }
                            other => panic!("unexpected request: {other:?}"),
                        };
                        writeln!(stream, "{resp}").expect("write bridge response");
                    }
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(err) => panic!("mock bridge accept failed: {err}"),
                }
            }
        });
        (stop, state, handle)
    }

    #[test]
    fn wire_roundtrip_and_mime_preference() {
        let mut payload = Vec::new();
        push_u32(&mut payload, 42);
        push_string(&mut payload, "image/png");
        push_string(&mut payload, "");
        assert_eq!(payload.len() % 4, 0);

        let mut reader = WireReader::new(&payload);
        assert_eq!(reader.read_u32().unwrap(), 42);
        assert_eq!(reader.read_string().unwrap(), "image/png");
        assert_eq!(reader.read_string().unwrap(), "");
        reader.finish().unwrap();

        assert_eq!(
            pick_preferred_mime(&["text/plain".into(), "image/png".into()]),
            Some("image/png".to_owned())
        );
        assert_eq!(
            pick_preferred_mime(&["STRING".into(), "text/plain;charset=utf-8".into()]),
            Some("text/plain;charset=utf-8".to_owned())
        );
        assert_eq!(pick_preferred_mime(&[]), None);
    }

    #[test]
    fn wayland_server_protocol_roundtrips_read_write_and_clear() {
        let temp = TempDir::new("desktopctl-wl-proto").expect("temp dir");
        let bridge_sock = temp.path().join("bridge.sock");
        let wl_sock = temp.path().join("desktopctl-bridge");
        let png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4];

        let (stop_bridge, bridge_state, bridge_handle) =
            spawn_mock_bridge(&bridge_sock, "image/png", png.clone());

        let stop_wl = Arc::new(AtomicBool::new(false));
        let stop_wl_bg = Arc::clone(&stop_wl);
        let listener = UnixListener::bind(&wl_sock).expect("bind wl");
        let bridge_sock_arc = Arc::new(bridge_sock.clone());
        let wl_handle = thread::spawn(move || {
            serve_listener(&listener, &bridge_sock_arc, &stop_wl_bg).expect("serve");
        });

        let client = UnixStream::connect(&wl_sock).expect("connect wl");
        let client_fd = client.as_raw_fd();
        let mut buf = Vec::new();
        let mut fds = VecDeque::new();

        write_wire_msg(&client, WAYLAND_DISPLAY_ID, DISPLAY_OP_GET_REGISTRY, &2u32.to_ne_bytes());
        write_wire_msg(&client, WAYLAND_DISPLAY_ID, DISPLAY_OP_SYNC, &3u32.to_ne_bytes());

        let mut globals = HashMap::new();
        loop {
            let (obj, op, payload) = read_wire_msg(&mut buf, &mut fds, client_fd);
            if obj == 2 && op == REGISTRY_EVT_GLOBAL {
                let mut r = WireReader::new(&payload);
                let name = r.read_u32().unwrap();
                let iface = r.read_string().unwrap();
                let ver = r.read_u32().unwrap();
                globals.insert(iface, (name, ver));
            } else if obj == 3 && op == CALLBACK_EVT_DONE {
                break;
            }
        }
        assert!(globals.contains_key("wl_seat"));
        assert!(globals.contains_key("zwlr_data_control_manager_v1"));
        assert!(globals.contains_key("ext_data_control_manager_v1"));

        let mut bind_seat = Vec::new();
        push_u32(&mut bind_seat, globals["wl_seat"].0);
        push_string(&mut bind_seat, "wl_seat");
        push_u32(&mut bind_seat, 5);
        push_u32(&mut bind_seat, 4);
        write_wire_msg(&client, 2, REGISTRY_OP_BIND, &bind_seat);

        let mut bind_mgr = Vec::new();
        push_u32(&mut bind_mgr, globals["ext_data_control_manager_v1"].0);
        push_string(&mut bind_mgr, "ext_data_control_manager_v1");
        push_u32(&mut bind_mgr, 1);
        push_u32(&mut bind_mgr, 5);
        write_wire_msg(&client, 2, REGISTRY_OP_BIND, &bind_mgr);

        let mut get_dev = Vec::new();
        push_u32(&mut get_dev, 6);
        push_u32(&mut get_dev, 4);
        write_wire_msg(&client, 5, MANAGER_OP_GET_DATA_DEVICE, &get_dev);
        write_wire_msg(&client, WAYLAND_DISPLAY_ID, DISPLAY_OP_SYNC, &7u32.to_ne_bytes());

        let mut offer_id = None;
        let mut offered_mimes = Vec::new();
        let mut selection_id = None;
        loop {
            let (obj, op, payload) = read_wire_msg(&mut buf, &mut fds, client_fd);
            if obj == 6 && op == DEVICE_EVT_DATA_OFFER {
                offer_id = Some(WireReader::new(&payload).read_u32().unwrap());
            } else if Some(obj) == offer_id && op == OFFER_EVT_OFFER {
                offered_mimes.push(WireReader::new(&payload).read_string().unwrap());
            } else if obj == 6 && op == DEVICE_EVT_SELECTION {
                selection_id = Some(WireReader::new(&payload).read_u32().unwrap());
            } else if obj == 7 && op == CALLBACK_EVT_DONE {
                break;
            }
        }
        assert_eq!(offer_id, selection_id);
        assert_eq!(offered_mimes, vec!["image/png"]);

        let (rx, tx) = create_pipe().expect("pipe");
        let mut recv_payload = Vec::new();
        push_string(&mut recv_payload, "image/png");
        let total_len = 8 + recv_payload.len();
        let mut frame = Vec::with_capacity(total_len);
        frame.extend_from_slice(&offer_id.unwrap().to_ne_bytes());
        frame.extend_from_slice(
            &(((total_len as u32) << 16) | u32::from(OFFER_OP_RECEIVE)).to_ne_bytes(),
        );
        frame.extend_from_slice(&recv_payload);
        send_all_with_fd(client_fd, &frame, Some(tx.as_fd()))
            .expect("send receive");
        drop(tx);

        let mut received = Vec::new();
        fs::File::from(rx).read_to_end(&mut received).expect("read png");
        assert_eq!(received, png);

        write_wire_msg(&client, 5, MANAGER_OP_CREATE_DATA_SOURCE, &8u32.to_ne_bytes());
        let mut offer_req = Vec::new();
        push_string(&mut offer_req, "text/plain;charset=utf-8");
        write_wire_msg(&client, 8, SOURCE_OP_OFFER, &offer_req);
        write_wire_msg(&client, 6, DEVICE_OP_SET_SELECTION, &8u32.to_ne_bytes());

        let (obj, op, payload) = read_wire_msg(&mut buf, &mut fds, client_fd);
        assert_eq!(obj, 8);
        assert_eq!(op, SOURCE_EVT_SEND);
        let send_mime = WireReader::new(&payload).read_string().unwrap();
        assert_eq!(send_mime, "text/plain;charset=utf-8");
        let send_fd = fds.pop_front().expect("send fd");
        fs::File::from(send_fd)
            .write_all(b"hello over wayland")
            .expect("write selection");

        let (obj, op, _) = read_wire_msg(&mut buf, &mut fds, client_fd);
        assert_eq!(obj, 8);
        assert_eq!(op, SOURCE_EVT_CANCELLED);
        {
            let guard = bridge_state.lock().unwrap();
            assert_eq!(guard.0.as_deref(), Some("text/plain;charset=utf-8"));
            assert_eq!(guard.1, b"hello over wayland");
            assert!(!guard.2);
        }

        write_wire_msg(&client, 6, DEVICE_OP_SET_SELECTION, &0u32.to_ne_bytes());
        write_wire_msg(&client, WAYLAND_DISPLAY_ID, DISPLAY_OP_SYNC, &9u32.to_ne_bytes());
        loop {
            let (obj, op, _) = read_wire_msg(&mut buf, &mut fds, client_fd);
            if obj == 9 && op == CALLBACK_EVT_DONE {
                break;
            }
        }
        assert!(bridge_state.lock().unwrap().2);

        drop(client);
        stop_wl.store(true, Ordering::SeqCst);
        stop_bridge.store(true, Ordering::SeqCst);
        wl_handle.join().unwrap();
        bridge_handle.join().unwrap();
    }

    #[test]
    fn real_wl_clipboard_roundtrips_binary_png_and_text_if_installed() {
        if Command::new("wl-paste").arg("--version").output().is_err()
            || Command::new("wl-copy").arg("--version").output().is_err()
        {
            return;
        }

        let temp = TempDir::new("desktopctl-wl-cli").expect("temp dir");
        let bridge_sock = temp.path().join("bridge.sock");
        let wl_sock = temp.path().join("desktopctl-bridge");
        let png = vec![
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0xff, 0x00, 0x7f,
        ];

        let (stop_bridge, bridge_state, bridge_handle) =
            spawn_mock_bridge(&bridge_sock, "image/png", png.clone());

        let stop_wl = Arc::new(AtomicBool::new(false));
        let stop_wl_bg = Arc::clone(&stop_wl);
        let listener = UnixListener::bind(&wl_sock).expect("bind wl");
        let bridge_sock_arc = Arc::new(bridge_sock.clone());
        let wl_handle = thread::spawn(move || {
            serve_listener(&listener, &bridge_sock_arc, &stop_wl_bg).expect("serve");
        });

        let list_out = Command::new("wl-paste")
            .arg("--list-types")
            .env("XDG_RUNTIME_DIR", temp.path())
            .env("WAYLAND_DISPLAY", "desktopctl-bridge")
            .output()
            .expect("run wl-paste --list-types");
        assert!(
            list_out.status.success(),
            "wl-paste --list-types failed: {}",
            String::from_utf8_lossy(&list_out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&list_out.stdout).trim(), "image/png");

        let read_out = Command::new("wl-paste")
            .args(["--no-newline", "--type", "image/png"])
            .env("XDG_RUNTIME_DIR", temp.path())
            .env("WAYLAND_DISPLAY", "desktopctl-bridge")
            .output()
            .expect("run wl-paste --type image/png");
        assert!(
            read_out.status.success(),
            "wl-paste --type image/png failed: {}",
            String::from_utf8_lossy(&read_out.stderr)
        );
        assert_eq!(read_out.stdout, png);

        let copy_status = Command::new("wl-copy")
            .args(["hello", "world"])
            .env("XDG_RUNTIME_DIR", temp.path())
            .env("WAYLAND_DISPLAY", "desktopctl-bridge")
            .status()
            .expect("run wl-copy");
        assert!(copy_status.success());

        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            if bridge_state.lock().unwrap().1 == b"hello world" {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(bridge_state.lock().unwrap().1, b"hello world");

        let clear_status = Command::new("wl-copy")
            .arg("--clear")
            .env("XDG_RUNTIME_DIR", temp.path())
            .env("WAYLAND_DISPLAY", "desktopctl-bridge")
            .status()
            .expect("run wl-copy --clear");
        assert!(clear_status.success());
        assert!(bridge_state.lock().unwrap().2);

        stop_wl.store(true, Ordering::SeqCst);
        stop_bridge.store(true, Ordering::SeqCst);
        wl_handle.join().unwrap();
        bridge_handle.join().unwrap();
    }

    #[test]
    fn strings_of_every_length_stay_word_aligned_and_read_back() {
        for len in 0..=64 {
            let text = "é".repeat(len / 2) + &"x".repeat(len % 2);
            let mut wire = Vec::new();
            push_string(&mut wire, &text);
            assert_eq!(wire.len() % 4, 0);
            let mut reader = WireReader::new(&wire);
            assert_eq!(reader.read_string().expect("string"), text);
            reader.finish().expect("no trailing bytes");
            for cut in 0..wire.len() {
                assert!(WireReader::new(&wire[..cut]).read_string().is_err());
            }
        }
    }
}
