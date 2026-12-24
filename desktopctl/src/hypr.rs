use crate::paths;
use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use crate::Result;

const INPUT_CONF_RELATIVE_PATH: &str = "hypr/input-defaults.lua";
const INPUT_RUNTIME_RELATIVE_PATH: &str = "hypr/input-runtime.lua";

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct WindowInfo {
    #[serde(default)]
    pub(crate) class: String,
    #[serde(rename = "initialClass", default)]
    pub(crate) initial_class: String,
    #[serde(default)]
    floating: bool,
    #[serde(default)]
    pub(crate) address: String,
    #[serde(default)]
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) pid: i64,
    #[serde(default)]
    pub(crate) workspace: WindowWorkspace,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct WindowWorkspace {
    /// Doubles as the workspace's selector: `"3"`, `"special:scratch"`.
    #[serde(default)]
    pub(crate) name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InputSetting {
    Sensitivity,
    AccelProfile,
    ScrollFactor,
    TouchpadScrollFactor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum LidSwitchState {
    Open,
    Closed,
    Sync,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct MonitorInfo {
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) description: String,
    #[serde(default)]
    make: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    serial: String,
    #[serde(default)]
    pub(crate) disabled: bool,
    #[serde(rename = "dpmsStatus", default)]
    pub(crate) dpms_status: bool,
    #[serde(rename = "refreshRate", default)]
    pub(crate) refresh_rate: f64,
    #[serde(default)]
    focused: bool,
    #[serde(default)]
    pub(crate) width: f64,
    #[serde(default)]
    pub(crate) height: f64,
    #[serde(default)]
    scale: f64,
    #[serde(default)]
    transform: i64,
    #[serde(rename = "activeWorkspace", default)]
    active_workspace: WorkspaceRef,
}

impl MonitorInfo {
    /// Mirror of Hyprland's `CMonitor::matchesStaticSelector`: `desc:` selectors
    /// prefix-match either description form, anything else is a connector name.
    pub(crate) fn matches_selector(&self, selector: &str) -> bool {
        let Some(description) = selector.strip_prefix("desc:") else {
            return self.name == selector;
        };

        // Hyprland strips commas so monitor rules can address such descriptions.
        let description = strip_commas(description.trim());
        !description.is_empty()
            && (strip_commas(&self.description).starts_with(&description)
                || strip_commas(&self.short_description()).starts_with(&description))
    }

    /// Connector names Hyprland gives a panel wired to the board rather than
    /// to a port. The same test the display pane applies, kept here so both
    /// sides agree on what "external" means.
    pub(crate) fn is_internal(&self) -> bool {
        let name = self.name.as_str();
        ["eDP", "LVDS", "DSI"]
            .iter()
            .any(|prefix| name == *prefix || name.starts_with(&format!("{prefix}-")))
    }

    #[cfg(test)]
    pub(crate) fn for_test(name: &str, description: &str, width: f64, height: f64) -> Self {
        Self {
            name: name.to_owned(),
            description: description.to_owned(),
            width,
            height,
            ..Self::default()
        }
    }

    /// Hyprland's `m_shortDescription`: make, model, and serial joined by spaces.
    fn short_description(&self) -> String {
        [
            self.make.as_str(),
            self.model.as_str(),
            self.serial.as_str(),
        ]
        .join(" ")
        .trim()
        .to_owned()
    }
}

#[derive(Debug, Default, Deserialize)]
struct WorkspaceRef {
    #[serde(default)]
    id: i64,
}

#[derive(Debug, Deserialize)]
struct WorkspaceInfo {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    windows: u32,
}

#[derive(Debug, Deserialize)]
struct WorkspaceRuleInfo {
    #[serde(rename = "workspaceString", default)]
    workspace_string: String,
    #[serde(default)]
    monitor: Option<String>,
}

impl InputSetting {
    pub(crate) fn parse(key: &str) -> Result<Self> {
        match key.trim() {
            "sensitivity" => Ok(Self::Sensitivity),
            "accel_profile" => Ok(Self::AccelProfile),
            "scroll_factor" => Ok(Self::ScrollFactor),
            "touchpad_scroll_factor" => Ok(Self::TouchpadScrollFactor),
            _ => Err(
                crate::invalid_input(format!("unsupported Hyprland input setting '{key}'")).into(),
            ),
        }
    }

    fn keyword(self) -> &'static str {
        match self {
            Self::Sensitivity => "input:sensitivity",
            Self::AccelProfile => "input:accel_profile",
            Self::ScrollFactor => "input:scroll_factor",
            Self::TouchpadScrollFactor => "input:touchpad:scroll_factor",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AccelProfile {
    Adaptive,
    Flat,
}

impl AccelProfile {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "adaptive" => Some(Self::Adaptive),
            "flat" => Some(Self::Flat),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Adaptive => "adaptive",
            Self::Flat => "flat",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct InputState {
    pub(crate) sensitivity: f64,
    pub(crate) accel_profile: AccelProfile,
    pub(crate) scroll_factor: f64,
    pub(crate) touchpad_scroll_factor: f64,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            sensitivity: 0.75,
            accel_profile: AccelProfile::Flat,
            scroll_factor: 1.0,
            touchpad_scroll_factor: 0.25,
        }
    }
}

pub(crate) fn print_input_state(state: &InputState, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(state)?);
    } else {
        println!("sensitivity = {}", format_decimal(state.sensitivity));
        println!("accel_profile = {}", state.accel_profile.as_str());
        println!("scroll_factor = {}", format_decimal(state.scroll_factor));
        println!(
            "touchpad_scroll_factor = {}",
            format_decimal(state.touchpad_scroll_factor)
        );
    }

    Ok(())
}

/// Apply and persist one managed Hyprland input setting. Apply-then-commit,
/// matching the theme subsystem: the runtime file never claims a value the
/// compositor rejected, so no revert path is needed. Returns the effective
/// state after the write.
pub(crate) fn set_input_value(setting: InputSetting, value: &str) -> Result<InputState> {
    let current = load_effective_input_state()?;
    let mut next = current.clone();

    match setting {
        InputSetting::Sensitivity => next.sensitivity = parse_sensitivity(value)?,
        InputSetting::AccelProfile => next.accel_profile = parse_accel_profile(value)?,
        InputSetting::ScrollFactor => {
            next.scroll_factor = parse_scroll_factor(value, "scroll_factor")?
        }
        InputSetting::TouchpadScrollFactor => {
            next.touchpad_scroll_factor = parse_scroll_factor(value, "touchpad_scroll_factor")?
        }
    }

    if input_setting_value(&current, setting, false) == input_setting_value(&next, setting, false)
    {
        return Ok(current);
    }

    set_config(setting.keyword(), &input_setting_value(&next, setting, true))?;
    persist_input_runtime_state(&next)?;

    Ok(next)
}

/// Query Hyprland for the currently active window.
pub(crate) fn active_window() -> Result<WindowInfo> {
    query("activewindow")
}

/// Run `hyprctl dispatch <lua>`, where `lua` is an `hl.dsp.*` expression.
pub(crate) fn dispatch(lua: &str) -> Result<()> {
    let stdout = crate::cmd::output(["hyprctl", "dispatch", lua])?;
    check_lua_output(&stdout, &format!("hyprctl dispatch {lua}"))
}

/// Run `hyprctl eval <lua>`.
pub(crate) fn eval(lua: &str) -> Result<()> {
    let stdout = crate::cmd::output(["hyprctl", "eval", lua])?;
    check_lua_output(&stdout, &format!("hyprctl eval {lua}"))
}

/// Set one runtime config value by its `:`-separated option path, e.g.
/// `("input:sensitivity", "0.75")`. `lua_value` is inserted verbatim, so string
/// values must arrive already quoted (see [`lua_str`]).
pub(crate) fn set_config(path: &str, lua_value: &str) -> Result<()> {
    let segments: Vec<&str> = path.split(':').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() {
        return Err(crate::invalid_input("config path must not be empty").into());
    }

    eval(&config_expression(&segments, lua_value))
}

/// Nest `lua_value` inside one table per path segment.
fn config_expression(segments: &[&str], lua_value: &str) -> String {
    let mut expression = String::from("hl.config(");
    for segment in segments {
        expression.push_str("{ ");
        expression.push_str(segment);
        expression.push_str(" = ");
    }
    expression.push_str(lua_value);
    for _ in segments {
        expression.push_str(" }");
    }
    expression.push(')');
    expression
}

/// Apply several dispatchers in one frame, rather than animating through each.
fn dispatch_batch(commands: &[String]) -> Result<()> {
    if commands.is_empty() {
        return Ok(());
    }

    let batch = commands
        .iter()
        .map(|command| format!("dispatch {command}"))
        .collect::<Vec<_>>()
        .join(" ; ");
    let stdout = crate::cmd::output(["hyprctl", "--batch", batch.as_str()])?;
    check_lua_output(&stdout, &format!("hyprctl --batch {batch}"))
}

/// Fail on a Lua error hyprctl reported on stdout: it exits 0 either way.
fn check_lua_output(stdout: &str, context: &str) -> Result<()> {
    if !stdout
        .lines()
        .any(|line| line.trim_start().starts_with("error"))
    {
        return Ok(());
    }

    Err(io::Error::other(format!("{context} failed: {}", stdout.trim())).into())
}

/// Run `command` through Hyprland with every argument intact.
pub(crate) fn exec(command: &[String]) -> Result<()> {
    dispatch(&exec_dispatcher(&shell_command(command)))
}

fn shell_command(command: &[String]) -> String {
    command
        .iter()
        .map(|arg| crate::fs_util::shell_single_quote(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn autoreload_disabled() -> Result<bool> {
    #[derive(Deserialize)]
    struct Disabled {
        bool: bool,
    }
    let stdout = crate::cmd::output(["hyprctl", "getoption", "misc:disable_autoreload", "-j"])?;
    Ok(serde_json::from_str::<Disabled>(&stdout)?.bool)
}

pub(crate) fn set_autoreload_disabled(disabled: bool) -> Result<()> {
    set_config("misc:disable_autoreload", &disabled.to_string())
}

/// A dispatcher expression running `command` through Hyprland's `exec`.
pub(crate) fn exec_dispatcher(command: &str) -> String {
    format!("hl.dsp.exec_cmd({})", lua_str(command))
}

/// A dispatcher expression focusing workspace `id`.
fn focus_workspace_dispatcher(id: i64) -> String {
    format!("hl.dsp.focus({{ workspace = {id} }})")
}

/// Share of the focused monitor a window takes when it is promoted to floating.
const FLOAT_SIZE_RATIO: f64 = 0.75;

/// Toggle floating and resize/center windows when promoting from tiled mode.
pub(crate) fn toggle_float() -> Result<()> {
    let window = active_window()?;
    if window.floating {
        return dispatch("hl.dsp.window.float()");
    }

    let mut commands = vec!["hl.dsp.window.float()".to_owned()];

    let monitors = query_monitors()?;
    let focused = monitors
        .iter()
        .find(|monitor| monitor.focused && !monitor.disabled);
    if let Some((width, height)) = focused.and_then(float_size) {
        commands.push(format!(
            "hl.dsp.window.resize({{ x = {width}, y = {height}, relative = false }})"
        ));
    }

    commands.push("hl.dsp.window.center()".to_owned());

    dispatch_batch(&commands)
}

/// Window geometry is logical; `hyprctl monitors` reports the unrotated mode.
fn float_size(monitor: &MonitorInfo) -> Option<(i64, i64)> {
    let scale = if monitor.scale > 0.0 {
        monitor.scale
    } else {
        1.0
    };
    let [width, height] = [monitor.width, monitor.height]
        .map(|pixels| (pixels / scale * FLOAT_SIZE_RATIO).round() as i64);
    let size = if monitor.transform % 2 == 1 {
        (height, width)
    } else {
        (width, height)
    };
    (width > 0 && height > 0).then_some(size)
}

/// Apply the laptop lid-switch monitor policy.
pub(crate) fn handle_lid_switch(
    state: LidSwitchState,
    internal_monitor: &str,
    open_spec: &str,
) -> Result<()> {
    let internal_monitor = internal_monitor.trim();
    validate_non_empty_field("internal monitor", internal_monitor)?;
    if internal_monitor.contains(',') {
        return Err(crate::invalid_input("internal monitor must not contain commas").into());
    }

    let open_spec = open_spec.trim();
    validate_non_empty_field("open monitor spec", open_spec)?;

    match state {
        LidSwitchState::Open => eval(&monitor_enable_expression(internal_monitor, open_spec)?),
        LidSwitchState::Closed => close_lid_monitor(internal_monitor),
        LidSwitchState::Sync => {
            if lid_is_closed()? {
                close_lid_monitor(internal_monitor)?;
            }
            Ok(())
        }
    }
}

fn close_lid_monitor(internal_monitor: &str) -> Result<()> {
    if active_external_monitor_exists(internal_monitor)? {
        eval(&format!(
            "hl.monitor({{ output = {}, disabled = true }})",
            lua_str(internal_monitor)
        ))?;
    }

    Ok(())
}

/// Build the `hl.monitor(...)` call re-enabling `output` from a
/// `<mode>,<position>,<scale>` spec.
fn monitor_enable_expression(output: &str, open_spec: &str) -> Result<String> {
    let fields: Vec<&str> = open_spec.split(',').map(str::trim).collect();
    let [mode, position, scale] = fields.as_slice() else {
        return Err(crate::invalid_input(format!(
            "open monitor spec must be '<mode>,<position>,<scale>', got '{open_spec}'"
        ))
        .into());
    };

    let scale: f64 = scale.parse().map_err(|_| {
        crate::invalid_input(format!("monitor scale must be a number, got '{scale}'"))
    })?;
    if !scale.is_finite() || scale <= 0.0 {
        return Err(crate::invalid_input(format!(
            "monitor scale must be a positive finite number, got '{scale}'"
        ))
        .into());
    }

    // `disabled = false` must be explicit (docs/hyprland.md).
    Ok(format!(
        "hl.monitor({{ output = {}, mode = {}, position = {}, scale = {}, disabled = false }})",
        lua_str(output),
        lua_str(mode),
        lua_str(position),
        format_decimal(scale),
    ))
}

fn active_external_monitor_exists(internal_monitor: &str) -> Result<bool> {
    Ok(query_monitors()?
        .iter()
        .any(|monitor| !monitor.disabled && monitor.name != internal_monitor))
}

/// Pull the focused output back onto the numbered workspace set when every
/// numbered workspace is pinned to a monitor that is not connected.
///
/// Hyprland's `CMonitor::findAvailableDefaultWS` skips any workspace ID bound to
/// a monitor the new output does not match, so a laptop-only login under the
/// `workspace = 1..9, monitor:desc:<external>` pins written by
/// `displays::reconcile` parks the internal panel on workspace 10+: no pill in
/// the bar, and no keybind that can reach it again.
pub(crate) fn reclaim_workspaces() -> Result<()> {
    let target = reclaim_target(
        &query_monitors()?,
        &query_workspace_rules()?,
        &query_workspaces()?,
    );

    match target {
        Some(target) => dispatch(&focus_workspace_dispatcher(target)),
        None => Ok(()),
    }
}

/// The workspace the focused output should be pulled onto, if any.
fn reclaim_target(
    monitors: &[MonitorInfo],
    rules: &[WorkspaceRuleInfo],
    workspaces: &[WorkspaceInfo],
) -> Option<i64> {
    let orphaned = orphaned_pinned_workspaces(monitors, rules);
    let (&target, &highest) = (orphaned.first()?, orphaned.last()?);

    let focused = monitors
        .iter()
        .find(|monitor| monitor.focused && !monitor.disabled)?;

    // Inside the pinned block the workspace is already reachable.
    let parked = focused.active_workspace.id;
    if parked <= highest {
        return None;
    }

    // Never strand open windows or steal a workspace another output shows.
    let parked_has_windows = workspaces
        .iter()
        .any(|workspace| workspace.id == parked && workspace.windows > 0);
    let target_is_shown = monitors
        .iter()
        .any(|monitor| !monitor.disabled && monitor.active_workspace.id == target);

    (!parked_has_windows && !target_is_shown).then_some(target)
}

/// Numbered workspaces pinned to a monitor selector where NO rule for that
/// workspace matches an active monitor, lowest first.
fn orphaned_pinned_workspaces(monitors: &[MonitorInfo], rules: &[WorkspaceRuleInfo]) -> Vec<i64> {
    let mut by_workspace: std::collections::BTreeMap<i64, bool> = std::collections::BTreeMap::new();
    for rule in rules {
        let Ok(id) = rule.workspace_string.trim().parse::<i64>() else {
            continue;
        };
        if id <= 0 {
            continue;
        }
        let Some(selector) = rule.monitor.as_deref().map(str::trim) else {
            continue;
        };
        if selector.is_empty() {
            continue;
        }
        let connected = monitors
            .iter()
            .any(|monitor| !monitor.disabled && monitor.matches_selector(selector));
        by_workspace
            .entry(id)
            .and_modify(|any_connected| *any_connected |= connected)
            .or_insert(connected);
    }

    by_workspace
        .into_iter()
        .filter_map(|(id, any_connected)| (!any_connected).then_some(id))
        .collect()
}

fn query<T: serde::de::DeserializeOwned>(subcmd: &str) -> Result<T> {
    let stdout = crate::cmd::output(["hyprctl", subcmd, "-j"])?;
    Ok(serde_json::from_str(&stdout)?)
}

pub(crate) fn query_monitors() -> Result<Vec<MonitorInfo>> {
    query("monitors")
}

pub(crate) fn query_windows() -> Result<Vec<WindowInfo>> {
    query("clients")
}

fn query_workspaces() -> Result<Vec<WorkspaceInfo>> {
    query("workspaces")
}

fn query_workspace_rules() -> Result<Vec<WorkspaceRuleInfo>> {
    query("workspacerules")
}

fn strip_commas(value: &str) -> String {
    value.replace(',', "")
}

fn lid_is_closed() -> Result<bool> {
    let entries = match fs::read_dir("/proc/acpi/button/lid") {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };

    for entry in entries {
        match fs::read_to_string(entry?.path().join("state")) {
            Ok(contents) if contents.to_ascii_lowercase().contains("closed") => return Ok(true),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }

    Ok(false)
}

/// Return the Hyprland event-socket path used by the daemon watchers.
pub(crate) fn hyprland_signature() -> Option<String> {
    env::var("HYPRLAND_INSTANCE_SIGNATURE")
        .ok()
        .filter(|value| !value.is_empty())
}

/// `$XDG_RUNTIME_DIR/hypr/<instance>/<file_name>` for this session's instance,
/// else the most recently touched instance that has one.
pub(crate) fn instance_socket(file_name: &str) -> Result<PathBuf> {
    let root = paths::xdg_runtime_dir()?.join("hypr");
    if let Some(signature) = hyprland_signature() {
        let path = root.join(signature).join(file_name);
        if path.exists() {
            return Ok(path);
        }
    }

    let newest = match fs::read_dir(&root) {
        Ok(entries) => entries
            .filter_map(|entry| {
                let path = entry.ok()?.path().join(file_name);
                let modified = fs::metadata(&path).and_then(|m| m.modified()).ok()?;
                Some((modified, path))
            })
            .max_by_key(|(modified, _)| *modified),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };

    newest.map(|(_, path)| path).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "no Hyprland instance under {} has {file_name}",
                root.display()
            ),
        )
        .into()
    })
}

pub(crate) fn input_runtime_path() -> Result<PathBuf> {
    Ok(paths::xdg_config_home()?.join(INPUT_RUNTIME_RELATIVE_PATH))
}

pub(crate) fn load_effective_input_state() -> Result<InputState> {
    let mut state = load_default_input_state()?;
    apply_optional_input_state_file(&input_runtime_path()?, &mut state)?;
    Ok(state)
}

fn load_default_input_state() -> Result<InputState> {
    let mut state = InputState::default();
    apply_optional_input_state_file(
        &paths::xdg_config_home()?.join(INPUT_CONF_RELATIVE_PATH),
        &mut state,
    )?;
    Ok(state)
}

fn apply_optional_input_state_file(path: &Path, state: &mut InputState) -> Result<()> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };

    parse_input_state_from_str(&contents, state);
    Ok(())
}

/// Read one `key = value,` field out of a flat generated Lua data table.
/// Values are returned with surrounding quotes stripped. The generators only
/// ever emit one scalar field per line, so a real Lua parser would be overkill.
pub(crate) fn parse_lua_table_field(line: &str) -> Option<(&str, &str)> {
    let line = line.split("--").next().unwrap_or("").trim();
    let (key, value) = line.split_once('=')?;

    let key = key.trim();
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }

    let value = value.trim().trim_end_matches(',').trim();
    let value = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(value);

    Some((key, value))
}

fn parse_input_state_from_str(contents: &str, state: &mut InputState) {
    for raw_line in contents.lines() {
        let Some((key, value)) = parse_lua_table_field(raw_line) else {
            continue;
        };

        match key {
            "sensitivity" => {
                if let Ok(parsed) = value.parse::<f64>() {
                    state.sensitivity = parsed;
                }
            }
            "accel_profile" => {
                if let Some(parsed) = AccelProfile::parse(value) {
                    state.accel_profile = parsed;
                }
            }
            "scroll_factor" => {
                if let Some(parsed) = positive_decimal(value) {
                    state.scroll_factor = parsed;
                }
            }
            "touchpad_scroll_factor" => {
                if let Some(parsed) = positive_decimal(value) {
                    state.touchpad_scroll_factor = parsed;
                }
            }
            _ => {}
        }
    }
}

fn persist_input_runtime_state(state: &InputState) -> Result<()> {
    let contents = render_input_runtime_state(state);
    crate::fs_util::atomic_write(&input_runtime_path()?, contents.as_bytes())
}

fn render_input_runtime_state(state: &InputState) -> String {
    format!(
        "-- Generated by desktopctl - do not edit\nreturn {{\n    sensitivity = {},\n    accel_profile = \"{}\",\n    scroll_factor = {},\n    touchpad_scroll_factor = {},\n}}\n",
        format_decimal(state.sensitivity),
        state.accel_profile.as_str(),
        format_decimal(state.scroll_factor),
        format_decimal(state.touchpad_scroll_factor)
    )
}

fn input_setting_value(state: &InputState, setting: InputSetting, quoted: bool) -> String {
    match setting {
        InputSetting::Sensitivity => format_decimal(state.sensitivity),
        InputSetting::AccelProfile if quoted => lua_str(state.accel_profile.as_str()),
        InputSetting::AccelProfile => state.accel_profile.as_str().to_owned(),
        InputSetting::ScrollFactor => format_decimal(state.scroll_factor),
        InputSetting::TouchpadScrollFactor => format_decimal(state.touchpad_scroll_factor),
    }
}

fn parse_sensitivity(value: &str) -> Result<f64> {
    let parsed = parse_finite_decimal(value, "sensitivity")?;
    if !(-1.0..=1.0).contains(&parsed) {
        return Err(crate::invalid_input("sensitivity must be between -1.0 and 1.0").into());
    }

    Ok(parsed)
}

fn parse_accel_profile(value: &str) -> Result<AccelProfile> {
    AccelProfile::parse(value).ok_or_else(|| {
        crate::invalid_input("accel_profile must be either 'adaptive' or 'flat'").into()
    })
}

fn positive_decimal(value: &str) -> Option<f64> {
    value
        .parse::<f64>()
        .ok()
        .filter(|parsed| parsed.is_finite() && *parsed > 0.0)
}

fn parse_scroll_factor(value: &str, label: &str) -> Result<f64> {
    let parsed = parse_finite_decimal(value, label)?;
    if parsed <= 0.0 {
        return Err(crate::invalid_input(format!("{label} must be greater than 0")).into());
    }

    Ok(parsed)
}

fn parse_finite_decimal(value: &str, label: &str) -> Result<f64> {
    let parsed = value
        .trim()
        .parse::<f64>()
        .map_err(|_| crate::invalid_input(format!("{label} must be a number")))?;

    if !parsed.is_finite() {
        return Err(crate::invalid_input(format!("{label} must be finite")).into());
    }

    Ok(round_decimal(parsed))
}

fn round_decimal(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

pub(crate) fn format_decimal(value: f64) -> String {
    let rounded = round_decimal(value);
    let normalized = if rounded == 0.0 { 0.0 } else { rounded };
    let mut rendered = format!("{normalized:.2}");

    while rendered.ends_with('0') && rendered.contains('.') {
        rendered.pop();
    }

    if rendered.ends_with('.') {
        rendered.push('0');
    }

    rendered
}

fn validate_non_empty_field(label: &str, value: &str) -> Result<()> {
    if value.contains('\n') || value.contains('\r') {
        return Err(crate::invalid_input(format!("{label} must not contain newlines")).into());
    }
    if value.trim().is_empty() {
        return Err(crate::invalid_input(format!("{label} must not be empty")).into());
    }

    Ok(())
}

/// Quote a value as a Lua string literal for the generated data tables.
pub(crate) fn lua_str(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r");
    format!("\"{escaped}\"")
}

#[cfg(test)]
mod tests {
    use super::{
        AccelProfile, InputSetting, InputState, MonitorInfo, WorkspaceInfo, WorkspaceRuleInfo,
        check_lua_output, config_expression, float_size, format_decimal, lua_str, monitor_enable_expression,
        orphaned_pinned_workspaces, parse_input_state_from_str, parse_scroll_factor,
        parse_sensitivity, reclaim_target, render_input_runtime_state,
    };

    const EXTERNAL_SELECTOR: &str = "desc:BNQ ZOWIE XL LCD EB12M01465SL0";

    #[test]
    fn lua_str_escapes_quotes_and_backslashes() {
        assert_eq!(lua_str(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(lua_str(r"C:\path"), r#""C:\\path""#);
        assert_eq!(lua_str("one\ntwo"), r#""one\ntwo""#);
    }

    #[test]
    fn exec_keeps_every_argument_intact() {
        let command = ["code", "a b.txt", "it's", "]==]"].map(str::to_owned);
        let shell = super::shell_command(&command);
        let output = std::process::Command::new("sh")
            .args(["-c", &format!("printf '%s\\n' {shell}")])
            .output()
            .expect("sh should run");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "code\na b.txt\nit's\n]==]\n"
        );
    }

    #[test]
    fn dispatch_errors_are_read_off_stdout() {
        // hyprctl exits 0 on Lua errors; the `error:` line is the only signal.
        assert!(check_lua_output("ok\n", "cmd").is_ok());
        assert!(check_lua_output("ok\n\nok\n", "cmd").is_ok());
        assert!(check_lua_output("error: ')' expected near '2'\n", "cmd").is_err());
        assert!(check_lua_output("ok\n\nerror: boom\n", "cmd").is_err());
    }

    #[test]
    fn config_paths_nest_one_table_per_segment() {
        assert_eq!(
            config_expression(&["input", "sensitivity"], "0.75"),
            "hl.config({ input = { sensitivity = 0.75 } })"
        );
        assert_eq!(
            config_expression(&["misc", "disable_autoreload"], "true"),
            "hl.config({ misc = { disable_autoreload = true } })"
        );
    }

    #[test]
    fn monitor_enable_expression_splits_the_open_spec() {
        assert_eq!(
            monitor_enable_expression("eDP-1", "preferred,auto,1").expect("valid spec"),
            r#"hl.monitor({ output = "eDP-1", mode = "preferred", position = "auto", scale = 1.0, disabled = false })"#
        );
        assert_eq!(
            monitor_enable_expression("eDP-1", "1920x1200@59.95, auto, 1.5").expect("valid spec"),
            r#"hl.monitor({ output = "eDP-1", mode = "1920x1200@59.95", position = "auto", scale = 1.5, disabled = false })"#
        );
        assert!(monitor_enable_expression("eDP-1", "preferred,auto").is_err());
        assert!(monitor_enable_expression("eDP-1", "preferred,auto,huge").is_err());
        assert!(monitor_enable_expression("eDP-1", "preferred,auto,0").is_err());
        assert!(monitor_enable_expression("eDP-1", "preferred,auto,-1.5").is_err());
        assert!(monitor_enable_expression("eDP-1", "preferred,auto,NaN").is_err());
    }

    fn laptop_panel(active_workspace: i64) -> Vec<MonitorInfo> {
        vec![
            serde_json::from_value(serde_json::json!({
                "name": "eDP-1",
                "description": "LG Display 0x06B3",
                "make": "LG Display",
                "model": "0x06B3",
                "serial": "",
                "focused": true,
                "activeWorkspace": { "id": active_workspace, "name": active_workspace.to_string() },
            }))
            .expect("monitor fixture"),
        ]
    }

    fn external_pins() -> Vec<WorkspaceRuleInfo> {
        (1..=9)
            .map(|id| {
                serde_json::from_value(serde_json::json!({
                    "workspaceString": id.to_string(),
                    "monitor": EXTERNAL_SELECTOR,
                }))
                .expect("rule fixture")
            })
            .collect()
    }

    fn workspace(id: i64, windows: u32) -> WorkspaceInfo {
        serde_json::from_value(serde_json::json!({ "id": id, "windows": windows }))
            .expect("workspace fixture")
    }

    #[test]
    fn desc_selectors_prefix_match_either_description_form() {
        let monitor: MonitorInfo = serde_json::from_value(serde_json::json!({
            "name": "DP-2",
            "description": "BNQ ZOWIE XL LCD EB12M01465SL0",
            "make": "BNQ",
            "model": "ZOWIE XL LCD",
            "serial": "EB12M01465SL0",
        }))
        .expect("monitor fixture");

        assert!(monitor.matches_selector(EXTERNAL_SELECTOR));
        assert!(monitor.matches_selector("desc:BNQ ZOWIE"));
        assert!(monitor.matches_selector("DP-2"));
        assert!(!monitor.matches_selector("desc:LG Display"));
        assert!(!monitor.matches_selector("eDP-1"));
    }

    #[test]
    fn orphaned_pins_cover_only_numbered_rules_whose_monitor_is_absent() {
        let mut rules = external_pins();
        rules.push(
            serde_json::from_value(serde_json::json!({
                "workspaceString": "3",
                "monitor": "eDP-1",
            }))
            .expect("rule fixture"),
        );
        rules.push(
            serde_json::from_value(serde_json::json!({
                "workspaceString": "name:scratch",
                "monitor": EXTERNAL_SELECTOR,
            }))
            .expect("rule fixture"),
        );
        rules.push(
            serde_json::from_value(serde_json::json!({ "workspaceString": "11" }))
                .expect("rule fixture"),
        );

        // Workspace 3 is pinned to the connected panel too, so it stays reachable.
        assert_eq!(
            orphaned_pinned_workspaces(&laptop_panel(11), &rules),
            vec![1, 2, 4, 5, 6, 7, 8, 9],
        );
    }

    #[test]
    fn a_panel_parked_past_the_pinned_block_is_pulled_back_to_the_first_pin() {
        assert_eq!(
            reclaim_target(&laptop_panel(11), &external_pins(), &[workspace(11, 0)]),
            Some(1),
        );
    }

    #[test]
    fn reclaim_leaves_reachable_and_occupied_workspaces_alone() {
        // Inside the pinned block: the user can already see and reach it.
        assert_eq!(
            reclaim_target(&laptop_panel(2), &external_pins(), &[workspace(2, 1)]),
            None,
        );
        // Parked past the block but holding windows: moving away would strand them.
        assert_eq!(
            reclaim_target(&laptop_panel(11), &external_pins(), &[workspace(11, 2)]),
            None,
        );
        // No orphaned pins at all, which is every host without monitor-pinned rules.
        assert_eq!(reclaim_target(&laptop_panel(11), &[], &[]), None);
    }

    #[test]
    fn reclaim_does_not_steal_a_workspace_another_output_is_showing() {
        let mut monitors = laptop_panel(11);
        monitors.push(
            serde_json::from_value(serde_json::json!({
                "name": "HDMI-A-1",
                "description": "Some Other Display",
                "activeWorkspace": { "id": 1, "name": "1" },
            }))
            .expect("monitor fixture"),
        );

        assert_eq!(
            reclaim_target(&monitors, &external_pins(), &[workspace(11, 0)]),
            None,
        );
    }

    #[test]
    fn parse_input_state_reads_managed_keys_from_a_lua_table() {
        let mut state = InputState::default();
        parse_input_state_from_str(
            r#"
-- Generated by desktopctl - do not edit
return {
    kb_layout = "us",
    sensitivity = 0.5,
    accel_profile = "adaptive",
    scroll_factor = 1.5,
    touchpad_scroll_factor = 0.4,
}
"#,
            &mut state,
        );

        assert_eq!(state.sensitivity, 0.5);
        assert_eq!(state.accel_profile, AccelProfile::Adaptive);
        assert_eq!(state.scroll_factor, 1.5);
        assert_eq!(state.touchpad_scroll_factor, 0.4);
    }

    #[test]
    fn parse_input_state_ignores_comments_and_unmanaged_keys() {
        let mut state = InputState::default();
        parse_input_state_from_str(
            r#"
return {
    -- sensitivity = 0.1
    follow_mouse = 1,
    accel_profile = "flat",
}
"#,
            &mut state,
        );

        assert_eq!(state.accel_profile, AccelProfile::Flat);
        assert_eq!(state.sensitivity, InputState::default().sensitivity);
    }

    #[test]
    fn input_runtime_state_round_trips_through_the_rendered_table() {
        let rendered = render_input_runtime_state(&InputState {
            sensitivity: 0.755,
            accel_profile: AccelProfile::Flat,
            scroll_factor: 1.0,
            touchpad_scroll_factor: 0.25,
        });

        assert!(rendered.contains("sensitivity = 0.76"));
        assert!(rendered.contains("accel_profile = \"flat\""));
        assert!(rendered.contains("scroll_factor = 1.0"));
        assert!(rendered.contains("touchpad_scroll_factor = 0.25"));

        let mut state = InputState::default();
        parse_input_state_from_str(&rendered, &mut state);
        assert_eq!(state.sensitivity, 0.76);
        assert_eq!(state.accel_profile, AccelProfile::Flat);
        assert_eq!(state.scroll_factor, 1.0);
        assert_eq!(state.touchpad_scroll_factor, 0.25);
    }

    #[test]
    fn parse_input_value_helpers_validate_and_round() {
        assert_eq!(parse_sensitivity("0.755").expect("valid sensitivity"), 0.76);
        assert!(parse_sensitivity("1.5").is_err());
        assert!(parse_sensitivity("nan").is_err());

        assert_eq!(
            parse_scroll_factor("1.234", "scroll_factor").expect("valid scroll factor"),
            1.23
        );
        assert!(parse_scroll_factor("0", "scroll_factor").is_err());
        assert!(parse_scroll_factor("inf", "touchpad_scroll_factor").is_err());
    }

    #[test]
    fn input_setting_parser_and_decimal_formatter_match_cli_output() {
        assert_eq!(
            InputSetting::parse(" scroll_factor ").expect("setting should parse"),
            InputSetting::ScrollFactor
        );
        assert_eq!(
            InputSetting::parse("touchpad_scroll_factor").expect("setting should parse"),
            InputSetting::TouchpadScrollFactor
        );
        assert!(InputSetting::parse("unknown").is_err());

        assert_eq!(format_decimal(1.0), "1.0");
        assert_eq!(format_decimal(0.755), "0.76");
        assert_eq!(format_decimal(-0.5), "-0.5");
        assert_eq!(format_decimal(-0.001), "0.0");
    }

    #[test]
    fn every_accepted_input_value_survives_the_runtime_file() {
        for value in ["0.001", "0.004", "0.005", "0.01", "0.25", "1", "12.345"] {
            let Ok(factor) = parse_scroll_factor(value, "scroll_factor") else {
                continue;
            };
            let state = InputState {
                scroll_factor: factor,
                ..InputState::default()
            };
            let mut read = InputState {
                scroll_factor: 99.0,
                ..InputState::default()
            };
            parse_input_state_from_str(&render_input_runtime_state(&state), &mut read);
            assert_eq!(read.scroll_factor, factor, "scroll_factor {value}");
        }
        for hundredths in -10_000..=10_000 {
            let value = f64::from(hundredths) / 100.0;
            assert_eq!(format_decimal(value).parse(), Ok(value));
        }
    }

    #[test]
    fn a_promoted_window_keeps_the_shape_of_a_rotated_monitor() {
        for transform in 0..8 {
            let monitor = MonitorInfo {
                scale: 1.25,
                transform,
                ..MonitorInfo::for_test("DP-1", "", 2000.0, 1000.0)
            };
            let expected = if transform % 2 == 1 {
                (600, 1200)
            } else {
                (1200, 600)
            };
            assert_eq!(float_size(&monitor), Some(expected));
        }
    }
}
