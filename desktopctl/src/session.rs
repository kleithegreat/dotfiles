//! Window session restore: which windows of a few known apps were open on
//! which workspace, recorded while the session runs and replayed into the
//! next one. See `docs/session-restore.md`.

use crate::{hypr, ipc, paths, theme};
use rusqlite::{Connection, OpenFlags, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use crate::Result;

/// How an app's windows come back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Relaunch {
    /// One process per window, each started on its workspace in its directory.
    PerWindow,
    /// The app reopens its own windows; they are sorted onto workspaces after.
    Whole,
}

struct App {
    class: &'static str,
    command: &'static str,
    relaunch: Relaunch,
    /// Run before a `Whole` app is launched, for whatever makes it reopen
    /// its own windows.
    prepare: Option<fn() -> Result<()>>,
}

const APPS: &[App] = &[
    App {
        class: "Alacritty",
        command: "alacritty",
        relaunch: Relaunch::PerWindow,
        prepare: None,
    },
    App {
        class: "helium",
        command: "helium",
        relaunch: Relaunch::Whole,
        prepare: Some(theme::targets::helium::mark_clean_exit),
    },
    App {
        class: "code",
        command: "code",
        relaunch: Relaunch::Whole,
        prepare: None,
    },
    App {
        class: "antigravity-ide",
        command: "antigravity-ide",
        relaunch: Relaunch::Whole,
        prepare: None,
    },
    App {
        class: "spotify",
        command: "spotify",
        relaunch: Relaunch::Whole,
        prepare: None,
    },
];

/// How long a relaunched app's window count must hold still before its
/// windows are sorted when they cannot be told apart, and how long to wait
/// for that at all.
const SETTLE: Duration = Duration::from_secs(2);
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);
const SETTLE_POLL: Duration = Duration::from_millis(200);

/// Where a relaunched app's windows wait, unseen, until they are sorted.
const PARKING: &str = "special:restoring";

/// An agent session running inside a terminal, resumed on restore.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TerminalSession {
    Claude(String),
    Agy(String),
    Opencode(String),
}

impl TerminalSession {
    fn resume_command(&self) -> (&'static str, &str) {
        match self {
            Self::Claude(id) => ("claude --resume", id),
            Self::Agy(id) => ("agy --conversation", id),
            Self::Opencode(id) => ("opencode --session", id),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Window {
    workspace: String,
    class: String,
    /// Tells a `Whole` app's windows apart; absent for `PerWindow` apps, whose
    /// titles churn without the window changing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cwd: Option<PathBuf>,
    /// The agent session a terminal was running, resumed in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session: Option<TerminalSession>,
}

/// The windows of the running session, tagged with the Hyprland instance they
/// belong to so the next session can tell them from its own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Recording {
    instance: String,
    windows: Vec<Window>,
}

impl Recording {
    pub(crate) fn has_per_window(&self) -> bool {
        self.windows.iter().any(|window| {
            APPS.iter()
                .any(|app| app.relaunch == Relaunch::PerWindow && app.class == window.class)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct State {
    pub(crate) automatic: bool,
    /// The previous session's windows, until they are restored.
    pub(crate) last: Vec<Window>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            automatic: true,
            last: Vec::new(),
        }
    }
}

impl State {
    pub(crate) fn status(&self) -> serde_json::Value {
        serde_json::json!({ "automatic": self.automatic, "restorable": self.last.len() })
    }

    pub(crate) fn persist(&self) -> Result<()> {
        crate::fs_util::write_json(&path("state.json")?, self)
    }
}

fn path(name: &str) -> io::Result<PathBuf> {
    Ok(paths::xdg_data_home()?
        .join("desktopctl/session")
        .join(name))
}

fn load<T: Default + for<'de> Deserialize<'de>>(name: &str) -> Result<T> {
    crate::fs_util::read_json_or_default(&path(name)?)
}

/// Load the state, first promoting a recording left by an earlier Hyprland
/// instance to "the last session". A daemon restart inside one session finds
/// its own instance on the recording and leaves it alone.
pub(crate) fn load_state() -> Result<State> {
    let mut state: State = load("state.json")?;
    let recording: Recording = load("recording.json")?;
    if !recording.instance.is_empty()
        && recording.instance != hypr::hyprland_signature().unwrap_or_default()
    {
        state.last = recording.windows;
        state.persist()?;
        fs::remove_file(path("recording.json")?)?;
    }
    Ok(state)
}

pub(crate) fn record() -> Result<Recording> {
    let stores = AgentStores::locate()?;
    let mut windows: Vec<Window> = hypr::query_windows()?
        .into_iter()
        .filter_map(|window| {
            let app = APPS.iter().find(|app| app.class == window.class)?;
            Some(match app.relaunch {
                Relaunch::PerWindow => {
                    let shell = crate::proc_util::children(window.pid).into_iter().next();
                    Window {
                        workspace: window.workspace.name,
                        class: window.class,
                        title: None,
                        cwd: shell
                            .and_then(|shell| fs::read_link(format!("/proc/{shell}/cwd")).ok()),
                        session: shell
                            .and_then(|shell| terminal_session(shell, &window.title, &stores)),
                    }
                }
                Relaunch::Whole => Window {
                    workspace: window.workspace.name,
                    class: window.class,
                    title: Some(window.title),
                    cwd: None,
                    session: None,
                },
            })
        })
        .collect();
    // Parked windows are a restore in progress, not where anything lives.
    if windows.iter().any(|window| window.workspace == PARKING) {
        return Err(io::Error::other("a restore is still sorting windows").into());
    }
    windows.sort();
    Ok(Recording {
        instance: hypr::hyprland_signature().unwrap_or_default(),
        windows,
    })
}

pub(crate) fn persist_recording(recording: &Recording) -> Result<()> {
    crate::fs_util::write_json(&path("recording.json")?, recording)
}

/// Where each agent CLI keeps the state that names its live sessions.
struct AgentStores {
    claude_sessions: PathBuf,
    agy_presence: Option<PathBuf>,
    opencode_db: PathBuf,
}

impl AgentStores {
    fn locate() -> io::Result<Self> {
        let home = paths::home_dir()?;
        Ok(Self {
            claude_sessions: home.join(".claude/sessions"),
            agy_presence: fs::canonicalize(home.join(".gemini/antigravity-cli/presence")).ok(),
            opencode_db: paths::xdg_data_home()?.join("opencode/opencode.db"),
        })
    }
}

/// The agent session running under the shell. Both Claude Code and Antigravity
/// CLI keep per-process state for the live conversation (`--continue` would pick
/// the latest session in the directory, not this one); Antigravity holds an
/// open fd on `presence/<id>.lock` strictly for the top-level interactive
/// conversation, unlike `conversations/*.db` which subagents also open.
/// opencode only names its session in the window title.
fn terminal_session(shell: i64, title: &str, stores: &AgentStores) -> Option<TerminalSession> {
    let mut visited = HashSet::new();
    let mut queue = VecDeque::from(crate::proc_util::children(shell));
    while let Some(pid) = queue.pop_front() {
        if !visited.insert(pid) {
            continue;
        }
        if let Some(id) = claude_session(&stores.claude_sessions, pid) {
            return Some(TerminalSession::Claude(id));
        }
        let name = process_name(pid);
        if is_agy(&name)
            && let Some(presence) = &stores.agy_presence
            && let Some(id) = agy_session(&PathBuf::from(format!("/proc/{pid}/fd")), presence)
        {
            return Some(TerminalSession::Agy(id));
        }
        // Final even when unnamed: agents its server runs as tools are not this terminal's session.
        if is_opencode(&name) {
            let directory = fs::read_link(format!("/proc/{pid}/cwd")).unwrap_or_default();
            return opencode_session(&stores.opencode_db, title, &directory)
                .map(TerminalSession::Opencode);
        }
        queue.extend(crate::proc_util::children(pid));
    }
    None
}

fn process_name(pid: i64) -> String {
    fs::read_to_string(format!("/proc/{pid}/comm"))
        .map(|comm| comm.trim().to_owned())
        .unwrap_or_default()
}

fn is_agy(name: &str) -> bool {
    name == "agy" || name == ".agy-wrapped" || name.starts_with("antigravity")
}

/// The kernel cuts process names to 15 bytes.
fn is_opencode(name: &str) -> bool {
    name == "opencode" || name == ".opencode-wrapp"
}

/// The session a window titled `OC | <title>` shows. opencode cuts long titles
/// and marks the cut with an ellipsis; a subagent's view resumes its parent.
/// Of sessions sharing a title, the one from this directory used last wins.
fn opencode_session(db: &Path, window_title: &str, directory: &Path) -> Option<String> {
    let title = window_title.strip_prefix("OC | ")?;
    let connection = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    connection
        .query_row(
            "SELECT coalesce(parent_id, id) FROM session_v2
             WHERE time_archived IS NULL
               AND (title = ?1 OR substr(title, 1, length(?2)) = ?2)
             ORDER BY directory = ?3 DESC, time_updated DESC
             LIMIT 1",
            params![title, title.strip_suffix('…'), directory.to_string_lossy()],
            |row| row.get(0),
        )
        .ok()
}

fn claude_session(sessions_dir: &Path, pid: i64) -> Option<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Live {
        session_id: String,
    }

    let bytes = fs::read(sessions_dir.join(format!("{pid}.json"))).ok()?;
    let live = serde_json::from_slice::<Live>(&bytes).ok()?;
    Some(live.session_id)
}

fn agy_session(fd_dir: &Path, presence_dir: &Path) -> Option<String> {
    fs::read_dir(fd_dir).ok()?.flatten().find_map(|entry| {
        let target = fs::read_link(entry.path()).ok()?;
        let id = target
            .strip_prefix(presence_dir)
            .ok()?
            .to_str()?
            .strip_suffix(".lock")?;
        (!id.is_empty() && !id.contains('/')).then(|| id.to_owned())
    })
}

pub(crate) fn restore(windows: &[Window]) -> Result<()> {
    let restored = relaunch(windows);
    unpark(&whole_app_classes());
    restored
}

fn relaunch(windows: &[Window]) -> Result<()> {
    let open = hypr::query_windows()?;
    let mut parked = Vec::new();

    for app in APPS {
        let saved: Vec<&Window> = windows
            .iter()
            .filter(|window| window.class == app.class)
            .collect();
        if saved.is_empty() {
            continue;
        }
        match app.relaunch {
            Relaunch::PerWindow => {
                for window in saved {
                    if let Err(error) = hypr::eval(&exec_on_workspace(app, window)) {
                        let _ = sort_parked(parked);
                        return Err(error);
                    }
                }
            }
            // A running app keeps its windows; relaunching would only add one.
            Relaunch::Whole if open.iter().any(|window| window.class == app.class) => {}
            Relaunch::Whole => {
                if let Some(prepare) = app.prepare
                    && let Err(error) = prepare()
                {
                    eprintln!("desktopctl: preparing {} failed: {error}", app.class);
                }
                if let Err(error) = hypr::eval(&parking_rule(app.class, true)) {
                    let _ = sort_parked(parked);
                    return Err(error);
                }
                parked.push(Parked {
                    class: app.class,
                    saved,
                    count: 0,
                    changed: Instant::now(),
                });
                if let Err(error) = hypr::dispatch(&hypr::exec_dispatcher(app.command)) {
                    let _ = sort_parked(parked);
                    return Err(error);
                }
            }
        }
    }

    sort_parked(parked)
}

/// Stop parking new windows of these classes. Also run when the daemon
/// starts: a restore that died midway would leave every later window hidden.
pub(crate) fn unpark(classes: &[&str]) {
    for class in classes {
        if let Err(error) = hypr::eval(&parking_rule(class, false)) {
            eprintln!("desktopctl: could not stop parking {class} windows: {error}");
        }
    }
}

pub(crate) fn whole_app_classes() -> Vec<&'static str> {
    APPS.iter()
        .filter(|app| app.relaunch == Relaunch::Whole)
        .map(|app| app.class)
        .collect()
}

/// The rule is named, so declaring it again with `enabled = false` turns the
/// same rule off instead of adding a second one.
fn parking_rule(class: &str, enabled: bool) -> String {
    format!(
        "hl.window_rule({{ name = {}, enabled = {enabled}, match = {{ class = {} }}, workspace = {} }})",
        hypr::lua_str(&format!("session-restore-{class}")),
        hypr::lua_str(&format!("^{class}$")),
        hypr::lua_str(&format!("{PARKING} silent")),
    )
}

/// A relaunched app whose windows wait in `PARKING` to be sorted.
struct Parked<'a> {
    class: &'static str,
    saved: Vec<&'a Window>,
    count: usize,
    changed: Instant,
}

/// Sort each app's windows as soon as its own are ready, so a slow app never
/// keeps a fast one's windows hidden. Past the deadline, whatever is open is
/// sorted.
fn sort_parked(mut parked: Vec<Parked>) -> Result<()> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut first_error = None;

    while !parked.is_empty() {
        let windows = hypr::query_windows()?;
        let now = Instant::now();
        let mut waiting = Vec::new();
        for mut app in parked {
            let opened: Vec<&hypr::WindowInfo> = windows
                .iter()
                .filter(|window| window.class == app.class)
                .collect();
            if opened.len() != app.count {
                app.count = opened.len();
                app.changed = now;
            }
            let settled = !opened.is_empty() && now - app.changed >= SETTLE;
            if !(determined(&app.saved, &opened) || settled || now >= deadline) {
                waiting.push(app);
                continue;
            }
            // Unpark first: a window that maps in between should land in view, not stay hidden.
            unpark(&[app.class]);
            for (address, workspace) in assign(&app.saved, &opened) {
                if let Err(error) = hypr::dispatch(&format!(
                    "hl.dsp.window.move({{ workspace = {}, silent = true, window = {} }})",
                    workspace_selector(workspace),
                    hypr::lua_str(&format!("address:{address}")),
                )) && first_error.is_none()
                {
                    first_error = Some(error);
                }
            }
        }
        parked = waiting;
        if !parked.is_empty() {
            thread::sleep(SETTLE_POLL);
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Whether waiting longer can no longer change how `assign` pairs windows:
/// every saved window has reopened, and at most one of them has to be told
/// apart by order rather than title.
fn determined(saved: &[&Window], opened: &[&hypr::WindowInfo]) -> bool {
    let mut opened_titles: HashMap<&str, usize> = HashMap::new();
    for window in opened {
        *opened_titles.entry(window.title.as_str()).or_insert(0) += 1;
    }

    let mut untitled = 0;
    for saved in saved {
        match saved.title.as_deref().and_then(|title| {
            opened_titles
                .get_mut(title)
                .filter(|remaining| **remaining > 0)
        }) {
            Some(remaining) => *remaining -= 1,
            None => untitled += 1,
        }
    }
    opened.len() == saved.len() && untitled <= 1
}

fn exec_on_workspace(app: &App, window: &Window) -> String {
    use crate::fs_util::shell_single_quote;
    let mut command = app.command.to_owned();
    if let Some(cwd) = window.cwd.as_deref().filter(|cwd| cwd.is_dir()) {
        command.push_str(&format!(
            " --working-directory {}",
            shell_single_quote(&cwd.to_string_lossy())
        ));
    }
    if let Some(session) = &window.session {
        let (cmd, id) = session.resume_command();
        let script = format!("{cmd} {}; exec \"$SHELL\"", shell_single_quote(id));
        command.push_str(&format!(
            " --command sh -c {}",
            shell_single_quote(&script)
        ));
    }
    format!(
        "hl.exec_cmd({}, {{ workspace = {} }})",
        hypr::lua_str(&command),
        hypr::lua_str(&format!("{} silent", window.workspace)),
    )
}

fn workspace_selector(name: &str) -> String {
    match name.parse::<i64>() {
        Ok(id) => id.to_string(),
        Err(_) => hypr::lua_str(name),
    }
}

/// Pair reopened windows with saved ones: by title where a title survived the
/// restart, in order for the rest, and any window beyond the saved ones with
/// the first. Returns the moves that are still needed.
fn assign<'a>(saved: &[&'a Window], opened: &[&hypr::WindowInfo]) -> Vec<(String, &'a str)> {
    let spare = saved.first().copied();
    let mut saved: Vec<&Window> = saved.to_vec();
    let mut unmatched = Vec::new();
    let mut pairs = Vec::new();

    for window in opened {
        match saved
            .iter()
            .position(|candidate| candidate.title.as_deref() == Some(window.title.as_str()))
        {
            Some(index) => pairs.push((*window, saved.remove(index))),
            None => unmatched.push(*window),
        }
    }
    let mut saved = saved.into_iter();
    for window in unmatched {
        if let Some(target) = saved.next().or(spare) {
            pairs.push((window, target));
        }
    }

    pairs
        .into_iter()
        .filter(|(window, target)| window.workspace.name != target.workspace)
        .map(|(window, target)| (window.address.clone(), target.workspace.as_str()))
        .collect()
}

pub fn run(command: crate::SessionCommand) -> Result<()> {
    match command {
        crate::SessionCommand::Status(args) => {
            let status = ipc::query_or(&ipc::RpcRequest::SessionStatus, || {
                Ok(load::<State>("state.json")?.status())
            })?;
            if args.json {
                println!("{status}");
            } else {
                println!(
                    "automatic = {}\nrestorable = {}",
                    status["automatic"], status["restorable"]
                );
            }
            Ok(())
        }
        crate::SessionCommand::Automatic { enabled } => {
            ipc::call(&ipc::RpcRequest::SessionAutomatic { automatic: enabled })
        }
        crate::SessionCommand::Restore { if_automatic, wait } => {
            ipc::mutate::<serde_json::Value>(
                &ipc::RpcRequest::SessionRestore { if_automatic },
                SETTLE_DEADLINE + ipc::DEFAULT_TIMEOUT,
                Duration::from_secs(wait.wait_daemon),
            )
            .map(drop)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(workspace: &str, title: &str) -> Window {
        Window {
            workspace: workspace.to_owned(),
            class: "helium".to_owned(),
            title: Some(title.to_owned()),
            cwd: None,
            session: None,
        }
    }

    fn opened(address: &str, workspace: &str, title: &str) -> hypr::WindowInfo {
        serde_json::from_value(serde_json::json!({
            "address": address,
            "class": "helium",
            "title": title,
            "workspace": { "name": workspace },
        }))
        .expect("window should deserialize")
    }

    #[test]
    fn assign_matches_titles_before_falling_back_to_order() {
        let saved = [saved("1", "Mail"), saved("4", "Docs"), saved("5", "News")];
        let saved: Vec<&Window> = saved.iter().collect();
        let opened = [
            opened("0xa", "1", "New Tab"),
            opened("0xb", "1", "Docs"),
            opened("0xc", "1", "Mail"),
        ];
        let opened: Vec<&hypr::WindowInfo> = opened.iter().collect();

        // "Mail" is already on 1, so only the other two move.
        assert_eq!(
            assign(&saved, &opened),
            vec![("0xb".to_owned(), "4"), ("0xa".to_owned(), "5")]
        );
    }

    #[test]
    fn assign_sends_surplus_windows_with_the_first_saved_one() {
        let saved = [saved("3", "Docs")];
        let saved: Vec<&Window> = saved.iter().collect();
        let opened = [
            opened("0xa", PARKING, "Other"),
            opened("0xb", PARKING, "Extra"),
        ];
        let opened: Vec<&hypr::WindowInfo> = opened.iter().collect();

        assert_eq!(
            assign(&saved, &opened),
            vec![("0xa".to_owned(), "3"), ("0xb".to_owned(), "3")]
        );
    }

    #[test]
    fn determined_uses_multiset_counts_for_duplicate_titles() {
        let unique = [saved("1", "Mail"), saved("4", "Docs")];
        let unique_refs: Vec<&Window> = unique.iter().collect();
        let dup_saved = [saved("1", "Docs"), saved("4", "Docs")];
        let dup_refs: Vec<&Window> = dup_saved.iter().collect();

        let loading = [
            opened("0xa", PARKING, "New Tab"),
            opened("0xb", PARKING, "New Tab"),
        ];
        let partial_unique = [
            opened("0xa", PARKING, "Mail"),
            opened("0xb", PARKING, "New Tab"),
        ];
        let partial_dup = [
            opened("0xa", PARKING, "Docs"),
            opened("0xb", PARKING, "New Tab"),
        ];
        let full_dup = [
            opened("0xa", PARKING, "Docs"),
            opened("0xb", PARKING, "Docs"),
        ];

        assert!(!determined(&unique_refs, &[&partial_unique[0]]));
        assert!(!determined(
            &unique_refs,
            &loading.iter().collect::<Vec<_>>()
        ));
        assert!(determined(
            &unique_refs,
            &partial_unique.iter().collect::<Vec<_>>()
        ));
        // One "Docs" plus one loading tab clears unique untitled <= 1:
        assert!(determined(
            &dup_refs,
            &partial_dup.iter().collect::<Vec<_>>()
        ));
        assert!(determined(&dup_refs, &full_dup.iter().collect::<Vec<_>>()));

        let three_docs = [saved("1", "Docs"), saved("2", "Docs"), saved("3", "Docs")];
        let three_refs: Vec<&Window> = three_docs.iter().collect();
        let one_doc_two_tabs = [
            opened("0xa", PARKING, "Docs"),
            opened("0xb", PARKING, "New Tab"),
            opened("0xc", PARKING, "New Tab"),
        ];
        assert!(!determined(
            &three_refs,
            &one_doc_two_tabs.iter().collect::<Vec<_>>()
        ));
    }

    #[test]
    fn exec_quotes_the_directory_for_both_the_shell_and_lua() {
        let window = Window {
            workspace: "special:scratch".to_owned(),
            class: "Alacritty".to_owned(),
            title: None,
            cwd: Some(PathBuf::from("/")),
            session: None,
        };
        assert_eq!(
            exec_on_workspace(&APPS[0], &window),
            r#"hl.exec_cmd("alacritty --working-directory '/'", { workspace = "special:scratch silent" })"#
        );
        assert_eq!(
            crate::fs_util::shell_single_quote("/a b/it's"),
            r"'/a b/it'\''s'"
        );
    }

    #[test]
    fn exec_resumes_terminal_sessions_then_leaves_a_shell() {
        let claude = Window {
            workspace: "2".to_owned(),
            class: "Alacritty".to_owned(),
            title: None,
            cwd: None,
            session: Some(TerminalSession::Claude("7e95341c".to_owned())),
        };
        assert_eq!(
            exec_on_workspace(&APPS[0], &claude),
            r#"hl.exec_cmd("alacritty --command sh -c 'claude --resume '\\''7e95341c'\\''; exec \"$SHELL\"'", { workspace = "2 silent" })"#
        );

        let agy = Window {
            workspace: "3".to_owned(),
            class: "Alacritty".to_owned(),
            title: None,
            cwd: None,
            session: Some(TerminalSession::Agy(
                "6edf19c6-494d-436c-bd89-eeafa75608c3".to_owned(),
            )),
        };
        assert_eq!(
            exec_on_workspace(&APPS[0], &agy),
            r#"hl.exec_cmd("alacritty --command sh -c 'agy --conversation '\\''6edf19c6-494d-436c-bd89-eeafa75608c3'\\''; exec \"$SHELL\"'", { workspace = "3 silent" })"#
        );

        let opencode = Window {
            workspace: "4".to_owned(),
            class: "Alacritty".to_owned(),
            title: None,
            cwd: None,
            session: Some(TerminalSession::Opencode("ses_d846d1c3".to_owned())),
        };
        assert_eq!(
            exec_on_workspace(&APPS[0], &opencode),
            r#"hl.exec_cmd("alacritty --command sh -c 'opencode --session '\\''ses_d846d1c3'\\''; exec \"$SHELL\"'", { workspace = "4 silent" })"#
        );
    }

    #[test]
    fn opencode_session_matches_the_window_title() {
        use crate::test_support::TempDir;

        let dir = TempDir::new("desktopctl-opencode-session").expect("temp dir");
        let db = dir.path().join("opencode.db");
        let find = |title: &str| opencode_session(&db, title, Path::new("/work"));
        assert_eq!(find("OC | Fix the build"), None);

        Connection::open(&db)
            .expect("create db")
            .execute_batch(
                "CREATE TABLE session_v2 (id, parent_id, directory, title, time_updated, time_archived);
                 INSERT INTO session_v2 VALUES
                    ('build-old', NULL, '/work', 'Fix the build', 1, NULL),
                    ('build', NULL, '/work', 'Fix the build', 2, NULL),
                    ('build-elsewhere', NULL, '/other', 'Fix the build', 3, NULL),
                    ('build-archived', NULL, '/work', 'Fix the build', 4, 4),
                    ('long', NULL, '/other', 'Planning concurrent work with Claude and others', 5, NULL),
                    ('child', 'build', '/work', 'Audit the linker', 6, NULL),
                    ('untitled', NULL, '/work', NULL, 7, NULL);",
            )
            .expect("fill db");

        assert_eq!(find("OC | Fix the build").as_deref(), Some("build"));
        assert_eq!(
            find("OC | Planning concurrent work with Claude …").as_deref(),
            Some("long")
        );
        assert_eq!(find("OC | Audit the linker").as_deref(), Some("build"));
        assert_eq!(find("OC | Fix"), None);
        assert_eq!(find("OpenCode"), None);
    }

    #[test]
    fn agy_session_reads_presence_lock_and_ignores_other_fds() {
        use crate::test_support::TempDir;
        use std::os::unix::fs::symlink;

        let dir = TempDir::new("desktopctl-agy-session").expect("temp dir");
        let presence = dir.path().join("presence");
        let fd = dir.path().join("fd");
        fs::create_dir_all(&presence).expect("create presence");
        fs::create_dir_all(&fd).expect("create fd");

        symlink(
            dir.path().join("conversations/deadbeef.db"),
            fd.join("1"),
        )
        .expect("symlink db");
        symlink(presence.join(".lock"), fd.join("2")).expect("symlink empty lock");
        symlink(presence.join("sub/foo.lock"), fd.join("3")).expect("symlink nested lock");
        symlink(presence.join("foo.lock (deleted)"), fd.join("4")).expect("symlink deleted lock");

        assert_eq!(agy_session(&fd, &presence), None);

        let id = "6edf19c6-494d-436c-bd89-eeafa75608c3";
        symlink(presence.join(format!("{id}.lock")), fd.join("5")).expect("symlink active lock");

        assert_eq!(agy_session(&fd, &presence), Some(id.to_owned()));
    }

    #[test]
    fn claude_session_reads_valid_pid_json() {
        use crate::test_support::TempDir;

        let dir = TempDir::new("desktopctl-claude-session").expect("temp dir");
        let sessions = dir.path();

        assert_eq!(claude_session(sessions, 99), None);

        fs::write(sessions.join("100.json"), "not json").expect("write invalid json");
        assert_eq!(claude_session(sessions, 100), None);

        fs::write(sessions.join("101.json"), r#"{"sessionId":"7e95341c"}"#)
            .expect("write valid json");
        assert_eq!(claude_session(sessions, 101), Some("7e95341c".to_owned()));
    }
}
