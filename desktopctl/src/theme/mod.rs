use crate::{
    fs_util::{atomic_write, shell_single_quote},
    ipc::{self, APPLY_TIMEOUT, DEFAULT_TIMEOUT, RpcRequest},
    paths,
};
use image::{
    DynamicImage,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use serde_json::{Map, Value};
use std::{
    fs,
    io,
    path::Path,
    time::{Duration, UNIX_EPOCH},
};

pub mod asset_preview;
pub mod color;
pub mod dither;
pub mod font_metrics;
pub mod orchestrator;
pub mod resolve;
pub mod schema;
pub mod targets;
pub mod wallpaper_browser;

pub fn run(command: crate::ThemeCommand) -> crate::Result<()> {
    match command {
        crate::ThemeCommand::All(wait) => remote_apply("all", None, wait.wait_daemon),
        crate::ThemeCommand::Sync => cmd_sync(),
        crate::ThemeCommand::Colors(wait) => remote_apply("colors", None, wait.wait_daemon),
        crate::ThemeCommand::Wallpaper(wait) => remote_apply("wallpaper", None, wait.wait_daemon),
        crate::ThemeCommand::Cursor(wait) => remote_apply("cursor", None, wait.wait_daemon),
        crate::ThemeCommand::Fonts(wait) => remote_apply("fonts", None, wait.wait_daemon),
        crate::ThemeCommand::Target { name, wait } => {
            remote_apply("target", Some(name), wait.wait_daemon)
        }
        crate::ThemeCommand::Set { key, value, wait } => {
            remote_set(key, value, wait.wait_daemon)
        }
        crate::ThemeCommand::Preset { name, wait } => remote_preset_apply(name, wait.wait_daemon),
        crate::ThemeCommand::SavePreset {
            name,
            payload,
            wait,
        } => remote_preset_save(name, payload, wait.wait_daemon),
        crate::ThemeCommand::DeletePreset { name, wait } => {
            remote_preset_delete(name, wait.wait_daemon)
        }
        crate::ThemeCommand::ListSchemes => cmd_list_schemes(),
        crate::ThemeCommand::ListWallpapers { json, directory } => {
            cmd_list_wallpapers(json, directory.as_deref())
        }
        crate::ThemeCommand::ListCursors(args) => cmd_list_cursors(args.json),
        crate::ThemeCommand::ListIcons(args) => cmd_list_icons(args.json),
        crate::ThemeCommand::ListPresets => cmd_list_presets(),
        crate::ThemeCommand::Env { scheme } => {
            print!("{}", render_theme_env(&scheme)?);
            Ok(())
        }
        crate::ThemeCommand::Status(args) => cmd_status(args.json),
        crate::ThemeCommand::Export => cmd_export(),
    }
}

/// Who initiated a dark_hint write. Manual writes win until the next
/// 23:00/06:00 schedule edge; the daemon's boot catch-up skips the schedule
/// value while the recorded manual write falls inside the current window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DarkHintOrigin {
    Manual,
    Scheduled,
}

/// theme_state row recording when a manual dark_hint write last happened.
/// Rides the schema's unknown-key passthrough (`ThemeState.extra`).
pub(crate) const DARK_HINT_MANUAL_AT_KEY: &str = "dark_hint_manual_at";

fn manual_write_timestamp() -> String {
    chrono::Local::now().to_rfc3339()
}

/// 64-bit FNV-1a fingerprint shared by cache-key derivation (wallpaper
/// previews, lutgen output). Not cryptographic; cache keys do not need to be.
pub(crate) fn fnv1a_fingerprint(text: &str) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub(crate) fn file_fingerprint(
    path: &Path,
    canonicalize: bool,
    suffix: &str,
) -> io::Result<String> {
    let resolved;
    let target = if canonicalize {
        resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        resolved.as_path()
    } else {
        path
    };
    let metadata = fs::metadata(target)?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .unwrap_or_default();
    Ok(fnv1a_fingerprint(&format!(
        "{}:{}:{}:{}:{suffix}",
        target.to_string_lossy(),
        metadata.len(),
        modified.as_secs(),
        modified.subsec_nanos(),
    )))
}

pub(crate) fn write_png(path: &Path, image: &DynamicImage) -> crate::Result<()> {
    let mut png = Vec::new();
    image.write_with_encoder(PngEncoder::new_with_quality(
        &mut png,
        CompressionType::Fast,
        FilterType::Sub,
    ))?;
    atomic_write(path, &png)
}

fn remote_apply(scope: &str, target: Option<String>, wait_secs: u64) -> crate::Result<()> {
    let report = ipc::mutate(
        &RpcRequest::ThemeApply {
            scope: scope.to_owned(),
            target,
        },
        APPLY_TIMEOUT,
        Duration::from_secs(wait_secs),
    )?;
    finish_apply(serde_json::from_value(report)?)
}

fn finish_apply(report: orchestrator::ApplyReport) -> crate::Result<()> {
    report.print();
    if report.ok() {
        Ok(())
    } else {
        Err(io::Error::other("").into())
    }
}

fn remote_set(key: String, value: String, wait_secs: u64) -> crate::Result<()> {
    let response: Value = ipc::mutate(
        &RpcRequest::ThemeSet {
            key: key.clone(),
            value: Value::String(value),
        },
        APPLY_TIMEOUT,
        Duration::from_secs(wait_secs),
    )?;

    let committed = &response["state"][&key];
    if response["changed"].as_bool() == Some(false) {
        println!(
            "{} is already '{}', nothing to do.",
            key,
            display_value(committed)
        );
    } else {
        println!("Set {} = {}", key, committed);
    }
    Ok(())
}

fn remote_preset_apply(name: String, wait_secs: u64) -> crate::Result<()> {
    ipc::mutate::<Value>(
        &RpcRequest::ThemePresetApply { name: name.clone() },
        APPLY_TIMEOUT,
        Duration::from_secs(wait_secs),
    )?;
    println!("Loaded preset '{name}'.");
    Ok(())
}

fn remote_preset_save(name: String, raw_payload: String, wait_secs: u64) -> crate::Result<()> {
    let payload: Value = serde_json::from_str(&raw_payload)
        .map_err(|error| crate::invalid_data(format!("invalid JSON: {error}")))?;
    let response: Value = ipc::mutate(
        &RpcRequest::ThemePresetSave {
            name: name.clone(),
            payload,
        },
        DEFAULT_TIMEOUT,
        Duration::from_secs(wait_secs),
    )?;

    let count = response["fields"].as_u64().unwrap_or(0);
    let noun = if count == 1 { "field" } else { "fields" };
    println!("Saved preset '{name}' ({count} {noun}).");
    Ok(())
}

fn remote_preset_delete(name: String, wait_secs: u64) -> crate::Result<()> {
    ipc::mutate::<Value>(
        &RpcRequest::ThemePresetDelete { name: name.clone() },
        DEFAULT_TIMEOUT,
        Duration::from_secs(wait_secs),
    )?;
    println!("Deleted preset '{name}'.");
    Ok(())
}

fn cmd_sync() -> crate::Result<()> {
    let colors_dir = resolve::colors_dir()?;
    let state = resolve::load_state()?;
    let colors = resolve::load_colors(&state.color_scheme, &colors_dir)?;
    println!(
        "Syncing theme-managed config ({}-{})...",
        colors.family, colors.variant
    );
    finish_apply(orchestrator::apply_all(&colors, &state, false, true))
}

fn cmd_list_schemes() -> crate::Result<()> {
    let colors_dir = resolve::colors_dir()?;
    let schemes = json_file_stems_by_filename(&colors_dir)?;
    if schemes.is_empty() {
        println!("No color schemes found.");
        return Ok(());
    }
    for scheme in schemes {
        println!("{}", colors_dir.join(format!("{scheme}.json")).display());
    }
    Ok(())
}

fn cmd_list_presets() -> crate::Result<()> {
    for preset in resolve::preset_names()? {
        println!("{preset}");
    }
    Ok(())
}

fn validate_scheme_name(scheme: &str) -> crate::Result<()> {
    if !scheme.is_empty()
        && scheme
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Ok(());
    }
    Err(crate::invalid_input(format!(
        "invalid scheme name '{scheme}': expected ASCII letters, digits, '-' or '_'"
    ))
    .into())
}

fn render_named_target(
    name: &str,
    colors: &schema::ColorScheme,
    state: &schema::ThemeState,
) -> crate::Result<String> {
    let target = targets::get(name)
        .ok_or_else(|| io::Error::other(format!("theme target '{name}' is not registered")))?;
    orchestrator::render_output(target, colors, state)?
        .ok_or_else(|| io::Error::other(format!("theme target '{name}' produced no output")).into())
}

fn path_str(path: &Path) -> crate::Result<&str> {
    path.to_str()
        .ok_or_else(|| crate::invalid_data(format!("non-UTF-8 path: {}", path.display())).into())
}

fn render_theme_env(scheme: &str) -> crate::Result<String> {
    validate_scheme_name(scheme)?;

    let colors_dir = resolve::colors_dir()?;
    let colors = resolve::load_colors(scheme, &colors_dir)?;
    let state = schema::ThemeState::default_state()?;

    let cache_dir = paths::xdg_cache_home()?
        .join("desktopctl/schemes")
        .join(scheme);
    let slug = format!("desktopctl-{scheme}");
    let theme_file = format!("{slug}.json");

    let starship_path = cache_dir.join("starship.toml");
    let bat_path = cache_dir.join("bat.conf");
    let neovim_path = cache_dir.join("neovim.lua");
    let claude_path = paths::home_dir()?.join(".claude/themes").join(&theme_file);
    let opencode_path = paths::xdg_config_home()?
        .join("opencode/themes")
        .join(&theme_file);

    let starship_content = render_named_target("starship", &colors, &state)?;
    let bat_content = render_named_target("bat", &colors, &state)?;
    let neovim_content = render_named_target("neovim", &colors, &state)?;
    let claude_content = targets::claude_code::generate_named(&colors, &slug)?;
    let opencode_content = targets::opencode::render_theme(&colors);

    for (path, content) in [
        (&starship_path, starship_content.as_str()),
        (&bat_path, bat_content.as_str()),
        (&neovim_path, neovim_content.as_str()),
        (&claude_path, claude_content.as_str()),
        (&opencode_path, opencode_content.as_str()),
    ] {
        atomic_write(path, content.as_bytes())?;
    }

    let highlight = format!("fg={}", targets::zsh::autosuggest_color(&colors));
    let opencode_cfg = format!("{{\"theme\":{{\"name\":\"{slug}\"}}}}");
    let claude_settings = format!("{{\"theme\":\"custom:{slug}\"}}");

    Ok(format!(
        concat!(
            "export STARSHIP_CONFIG={}\n",
            "export BAT_CONFIG_PATH={}\n",
            "export DESKTOPCTL_NVIM_COLORS={}\n",
            "export ZSH_AUTOSUGGEST_HIGHLIGHT_STYLE={}\n",
            "export OPENCODE_CLI_CONFIG_CONTENT={}\n",
            "claude() {{ command claude --settings {} \"$@\"; }}\n",
        ),
        shell_single_quote(path_str(&starship_path)?),
        shell_single_quote(path_str(&bat_path)?),
        shell_single_quote(path_str(&neovim_path)?),
        shell_single_quote(&highlight),
        shell_single_quote(&opencode_cfg),
        shell_single_quote(&claude_settings),
    ))
}

fn cmd_list_wallpapers(json: bool, directory: Option<&str>) -> crate::Result<()> {
    let directory = match directory {
        Some(path) => crate::fs_util::expand_user_path(path)?,
        None => paths::wallpapers_dir()?,
    };
    let items = wallpaper_browser::list_wallpapers(&directory)?;

    if json {
        println!("{}", serde_json::to_string_pretty(&items)?);
    } else if items.is_empty() {
        println!("No wallpapers found.");
    } else {
        for item in items {
            println!("  {}", item.name);
        }
    }
    Ok(())
}

fn cmd_list_cursors(json: bool) -> crate::Result<()> {
    let items = asset_preview::list_cursors()?;
    if json {
        println!("{}", serde_json::to_string_pretty(&items)?);
    } else {
        for item in items {
            println!("{}", item.name);
        }
    }
    Ok(())
}

fn cmd_list_icons(json: bool) -> crate::Result<()> {
    let items = asset_preview::list_icons()?;
    if json {
        println!("{}", serde_json::to_string_pretty(&items)?);
    } else {
        for item in items {
            println!("{}", item.name);
        }
    }
    Ok(())
}

// Daemon first for a consistent snapshot; the DB directly when it is dead.
fn read_state_map() -> crate::Result<Value> {
    ipc::query_or(&RpcRequest::ThemeStatus, || {
        Ok(serde_json::to_value(resolve::load_state()?)?)
    })
}

/// Print the current state in seed format, for committing as `styling/state.json`.
fn cmd_export() -> crate::Result<()> {
    let Value::Object(state_map) = read_state_map()? else {
        return Err(io::Error::other("theme state did not deserialize to an object").into());
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&Value::Object(schema::seed_json_map(&state_map)))?
    );
    Ok(())
}

fn cmd_status(json_output: bool) -> crate::Result<()> {
    let state_map = read_state_map()?;
    if json_output {
        println!("{}", serde_json::to_string_pretty(&state_map)?);
        return Ok(());
    }

    for key in schema::field_names() {
        if let Some(value) = state_map.get(key) {
            println!("  {}: {}", key, display_value(value));
        }
    }
    Ok(())
}

// ── Daemon cores: state persists only after the apply succeeds ──────────────

#[derive(Debug, Clone)]
pub(crate) enum ApplyScope {
    All,
    Colors,
    Wallpaper,
    Cursor,
    Fonts,
    Target(String),
}

impl ApplyScope {
    pub(crate) fn parse(scope: &str, target: Option<String>) -> crate::Result<Self> {
        match scope {
            "all" => Ok(Self::All),
            "colors" => Ok(Self::Colors),
            "wallpaper" => Ok(Self::Wallpaper),
            "cursor" => Ok(Self::Cursor),
            "fonts" => Ok(Self::Fonts),
            "target" => target.map(Self::Target).ok_or_else(|| {
                crate::invalid_input("apply scope 'target' requires a target name").into()
            }),
            other => Err(crate::invalid_input(format!("unknown apply scope '{other}'")).into()),
        }
    }
}

pub(crate) struct SetKeyOutcome {
    pub changed: bool,
    pub state: schema::ThemeState,
}

pub(crate) struct PresetOutcome {
    pub state: schema::ThemeState,
    pub changed_keys: Vec<String>,
}

struct PreparedPatch {
    new_state: schema::ThemeState,
    changed_keys: Vec<String>,
}

fn prepare_state_patch(
    state: &schema::ThemeState,
    patch: &Map<String, Value>,
) -> crate::Result<PreparedPatch> {
    let mut state_map = state.to_ordered_json_map();
    let mut changed_keys = Vec::new();
    for (key, value) in patch {
        if state_map.get(key) != Some(value) {
            changed_keys.push(key.clone());
        }
        state_map.insert(key.clone(), value.clone());
    }

    let new_state = schema::validate_state_map(state_map, "theme state", true)?;
    Ok(PreparedPatch {
        new_state,
        changed_keys,
    })
}

fn apply_state_patch(
    patch: Map<String, Value>,
    origin: DarkHintOrigin,
) -> crate::Result<PresetOutcome> {
    let state = resolve::load_state()?;
    let prepared = prepare_state_patch(&state, &patch)?;
    let manual_dark_hint = origin == DarkHintOrigin::Manual && patch.contains_key("dark_hint");
    let manual_at = Value::String(manual_write_timestamp());

    if prepared.changed_keys.is_empty() && prepared.new_state == state {
        if manual_dark_hint {
            resolve::save_state_keys(&[(DARK_HINT_MANUAL_AT_KEY, &manual_at)])?;
        }
        return Ok(PresetOutcome {
            state,
            changed_keys: Vec::new(),
        });
    }

    let colors_dir = resolve::colors_dir()?;
    let colors = resolve::load_colors(&prepared.new_state.color_scheme, &colors_dir)?;
    let affected = orchestrator::targets_for_keys(
        prepared.changed_keys.iter().map(String::as_str),
        Some(&prepared.new_state),
    );
    orchestrator::apply(affected, &colors, &prepared.new_state, true).into_result()?;

    let mut pairs = patch
        .iter()
        .map(|(key, value)| (key.as_str(), value))
        .collect::<Vec<_>>();
    if manual_dark_hint {
        pairs.push((DARK_HINT_MANUAL_AT_KEY, &manual_at));
    }
    resolve::save_state_keys(&pairs)?;

    Ok(PresetOutcome {
        state: prepared.new_state,
        changed_keys: prepared.changed_keys,
    })
}

pub(crate) fn set_theme_key_core(
    key: &str,
    raw_value: Value,
    origin: DarkHintOrigin,
) -> crate::Result<SetKeyOutcome> {
    let value = coerce_theme_value(key, raw_value)?;
    let mut patch = Map::new();
    patch.insert(key.to_owned(), value);
    let outcome = apply_state_patch(patch, origin)?;
    Ok(SetKeyOutcome {
        changed: !outcome.changed_keys.is_empty(),
        state: outcome.state,
    })
}

pub(crate) fn apply_scope_core(scope: &ApplyScope) -> crate::Result<orchestrator::ApplyReport> {
    let colors_dir = resolve::colors_dir()?;
    let state = resolve::load_state()?;
    let colors = resolve::load_colors(&state.color_scheme, &colors_dir)?;
    let run = |names: Vec<&str>| orchestrator::apply(names, &colors, &state, true);

    Ok(match scope {
        ApplyScope::All => orchestrator::apply_all(&colors, &state, true, false),
        ApplyScope::Colors => {
            orchestrator::apply(orchestrator::color_targets(&state), &colors, &state, true)
        }
        ApplyScope::Wallpaper => run(vec!["wallpaper"]),
        ApplyScope::Cursor => run(vec!["cursor"]),
        ApplyScope::Fonts => {
            orchestrator::apply(orchestrator::font_targets(), &colors, &state, true)
        }
        ApplyScope::Target(name) => run(vec![name.as_str()]),
    })
}

/// Apply a preset in a single pass: merge every preset key, dark_hint included,
/// into one snapshot, apply the targets those keys feed, then persist them together.
pub(crate) fn apply_preset_core(name: &str) -> crate::Result<PresetOutcome> {
    let preset_name = normalize_preset_name(name)?;
    let Some(preset_value) = resolve::load_preset(&preset_name)? else {
        let available = resolve::preset_names()?;
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "preset '{}' not found. Available: {}",
                preset_name,
                if available.is_empty() {
                    "(none)".to_owned()
                } else {
                    available.join(", ")
                }
            ),
        )
        .into());
    };

    let preset = normalize_theme_patch(preset_value, &format!("preset '{preset_name}'"))?;
    if preset.is_empty() {
        return Ok(PresetOutcome {
            state: resolve::load_state()?,
            changed_keys: Vec::new(),
        });
    }

    // A preset's dark_hint is a manual write.
    apply_state_patch(preset, DarkHintOrigin::Manual)
}

pub(crate) fn save_preset_core(name: &str, payload: Value) -> crate::Result<usize> {
    let preset_name = normalize_preset_name(name)?;
    let preset = normalize_theme_patch(payload, &format!("preset '{preset_name}'"))?;
    if preset.is_empty() {
        return Err(crate::invalid_input("preset must include at least one field").into());
    }
    let fields = preset.len();
    resolve::save_preset(&preset_name, &Value::Object(preset))?;
    Ok(fields)
}

pub(crate) fn delete_preset_core(name: &str) -> crate::Result<()> {
    let preset_name = normalize_preset_name(name)?;
    if !resolve::delete_preset(&preset_name)? {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("preset '{preset_name}' not found"),
        )
        .into());
    }
    Ok(())
}

pub(crate) fn preset_names() -> crate::Result<Vec<String>> {
    resolve::preset_names()
}

fn normalize_theme_patch(value: Value, label: &str) -> crate::Result<Map<String, Value>> {
    let object = value
        .as_object()
        .ok_or_else(|| crate::invalid_input(format!("{label} must be a JSON object")))?;

    let mut normalized = Map::new();
    for (key, value) in object {
        normalized.insert(key.clone(), coerce_theme_value(key, value.clone())?);
    }
    Ok(schema::field_names()
        .filter_map(|key| {
            normalized
                .get(key)
                .map(|value| (key.to_owned(), value.clone()))
        })
        .collect())
}

fn coerce_theme_value(key: &str, value: Value) -> crate::Result<Value> {
    let Some(spec) = schema::find_field(key) else {
        let mut keys: Vec<_> = schema::field_names().collect();
        keys.sort_unstable();
        return Err(crate::invalid_input(format!(
            "unknown key '{key}'. Valid: {}",
            keys.join(", ")
        ))
        .into());
    };
    schema::validate_field(spec, value, true)
}

fn normalize_preset_name(name: &str) -> crate::Result<String> {
    let normalized = name.trim();
    if normalized.is_empty() {
        return Err(crate::invalid_input("preset name must not be empty").into());
    }
    Ok(normalized.to_owned())
}

pub(crate) fn json_file_stems_by_filename(dir: &Path) -> io::Result<Vec<String>> {
    let mut stems: Vec<(String, String)> = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };

    for entry in entries {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "json")
            && let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
        {
            let file_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_owned();
            stems.push((file_name, stem.to_owned()));
        }
    }

    stems.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(stems.into_iter().map(|(_, stem)| stem).collect())
}

fn display_value(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{ScopedEnvVar, TempDir, env_lock, scoped_data_dir};

    #[test]
    fn bool_aliases_are_coerced() {
        assert_eq!(
            coerce_theme_value("dark_hint", Value::String("on".to_owned()))
                .expect("valid bool alias"),
            Value::Bool(true)
        );
        assert_eq!(
            coerce_theme_value("dark_hint", Value::String("light".to_owned()))
                .expect("valid bool alias"),
            Value::Bool(false)
        );
    }

    #[test]
    fn coerce_theme_value_enforces_field_minimums_and_parses_ints() {
        assert_eq!(
            coerce_theme_value("font_size", Value::String("12".to_owned()))
                .expect("positive integer string should parse"),
            Value::from(12)
        );
        assert!(coerce_theme_value("font_size", Value::from(0)).is_err());
        assert!(coerce_theme_value("mono_font_size", Value::from(-2)).is_err());
        assert_eq!(
            coerce_theme_value("quickshell_font_size_offset", Value::from(-2))
                .expect("signed offsets allow negative values"),
            Value::from(-2)
        );
    }

    #[test]
    fn color_scheme_changes_preserve_explicit_dark_hint() {
        let _lock = env_lock();
        let data_home = TempDir::new("desktopctl-theme-state").expect("temp dir");
        let _data = ScopedEnvVar::set("XDG_DATA_HOME", data_home.path().as_os_str());
        let _styling = scoped_data_dir();
        let seed = resolve::load_state().expect("seed loads");

        for (dark_hint, scheme) in [(false, "catppuccin-mocha"), (true, "gruvbox-light")] {
            let mut patch = Map::new();
            patch.insert("dark_hint".to_owned(), Value::Bool(dark_hint));
            let after_hint = prepare_state_patch(&seed, &patch).expect("set dark_hint");

            let mut scheme_patch = Map::new();
            scheme_patch.insert("color_scheme".to_owned(), Value::String(scheme.to_owned()));
            let outcome = prepare_state_patch(&after_hint.new_state, &scheme_patch)
                .expect("set color scheme");

            assert_eq!(outcome.new_state.color_scheme, scheme);
            assert_eq!(outcome.new_state.dark_hint, dark_hint);
        }
    }

    #[test]
    fn manual_dark_hint_write_records_its_time_even_when_unchanged() {
        let _lock = env_lock();
        let data_home = TempDir::new("desktopctl-theme-state").expect("temp dir");
        let _data = ScopedEnvVar::set("XDG_DATA_HOME", data_home.path().as_os_str());
        let _styling = scoped_data_dir();

        resolve::save_state_keys(&[("dark_hint", &Value::Bool(true))]).expect("seed dark_hint");
        let manual_at = || resolve::load_state().expect("state loads").extra;

        assert!(!manual_at().contains_key(DARK_HINT_MANUAL_AT_KEY));
        assert!(
            !set_theme_key_core("dark_hint", Value::Bool(true), DarkHintOrigin::Scheduled)
                .expect("scheduled write")
                .changed
        );
        assert!(!manual_at().contains_key(DARK_HINT_MANUAL_AT_KEY));
        assert!(
            !set_theme_key_core("dark_hint", Value::Bool(true), DarkHintOrigin::Manual)
                .expect("manual write")
                .changed
        );
        assert!(manual_at().contains_key(DARK_HINT_MANUAL_AT_KEY));
    }

    #[test]
    fn theme_env_rejects_invalid_and_unknown_schemes_without_writing() {
        let _lock = env_lock();
        let root = TempDir::new("desktopctl-theme-env-invalid").expect("temp dir");
        let home = root.path().join("home");
        let cache = root.path().join("cache");
        let config = root.path().join("config");
        let _home = ScopedEnvVar::set("HOME", home.as_os_str());
        let _cache = ScopedEnvVar::set("XDG_CACHE_HOME", cache.as_os_str());
        let _config = ScopedEnvVar::set("XDG_CONFIG_HOME", config.as_os_str());
        let _styling = scoped_data_dir();

        for bad in ["", "../foo", "a/b", "cat'ppuccin", "nonexistent-scheme"] {
            assert!(
                render_theme_env(bad).is_err(),
                "expected '{bad}' to be rejected"
            );
        }

        assert!(!home.exists());
        assert!(!cache.exists());
        assert!(!config.exists());
    }

    #[test]
    fn theme_env_materializes_per_scheme_files_without_touching_host_themes() -> crate::Result<()> {
        use std::os::unix::fs::MetadataExt;

        let _lock = env_lock();
        let root = TempDir::new("desktopctl-theme-env-valid")?;
        let home = root.path().join("home'dir");
        let cache = root.path().join("cache");
        let config = root.path().join("config");
        let _home = ScopedEnvVar::set("HOME", home.as_os_str());
        let _cache = ScopedEnvVar::set("XDG_CACHE_HOME", cache.as_os_str());
        let _config = ScopedEnvVar::set("XDG_CONFIG_HOME", config.as_os_str());
        let _styling = scoped_data_dir();

        let host_claude_theme = home.join(".claude/themes/desktopctl.json");
        let host_opencode_theme = config.join("opencode/themes/desktopctl.json");
        atomic_write(&host_claude_theme, b"host-claude")?;
        atomic_write(&host_opencode_theme, b"host-opencode")?;

        let scheme = "catppuccin-macchiato";
        let first = render_theme_env(scheme)?;

        assert_eq!(fs::read(&host_claude_theme)?, b"host-claude");
        assert_eq!(fs::read(&host_opencode_theme)?, b"host-opencode");

        let scheme_cache = cache.join("desktopctl/schemes").join(scheme);
        let starship_path = scheme_cache.join("starship.toml");
        let bat_path = scheme_cache.join("bat.conf");
        let neovim_path = scheme_cache.join("neovim.lua");
        let claude_path = home.join(".claude/themes/desktopctl-catppuccin-macchiato.json");
        let opencode_path = config.join("opencode/themes/desktopctl-catppuccin-macchiato.json");

        let starship_text = fs::read_to_string(&starship_path)?;
        assert!(starship_text.contains("palette = 'current'"));
        assert!(starship_text.contains("[palettes.current]"));
        assert!(fs::read_to_string(&bat_path)?.contains("Catppuccin Macchiato"));
        assert!(fs::read_to_string(&neovim_path)?.contains("background = \"dark\""));

        let claude_json: Value = serde_json::from_str(&fs::read_to_string(&claude_path)?)?;
        assert_eq!(claude_json["name"], "desktopctl-catppuccin-macchiato");
        assert_eq!(claude_json["base"], "dark");
        assert_eq!(claude_json["overrides"]["userMessageBackground"], "#363a4f");

        let opencode_json: Value = serde_json::from_str(&fs::read_to_string(&opencode_path)?)?;
        assert_eq!(opencode_json["theme"]["background"], "transparent");
        assert_eq!(opencode_json["theme"]["backgroundPanel"], "#363a4f");

        let expected_lines = [
            format!(
                "export STARSHIP_CONFIG={}",
                shell_single_quote(path_str(&starship_path)?)
            ),
            format!(
                "export BAT_CONFIG_PATH={}",
                shell_single_quote(path_str(&bat_path)?)
            ),
            format!(
                "export DESKTOPCTL_NVIM_COLORS={}",
                shell_single_quote(path_str(&neovim_path)?)
            ),
            "export ZSH_AUTOSUGGEST_HIGHLIGHT_STYLE='fg=".to_owned(),
            "export OPENCODE_CLI_CONFIG_CONTENT='{\"theme\":{\"name\":\"desktopctl-catppuccin-macchiato\"}}'".to_owned(),
            "claude() { command claude --settings '{\"theme\":\"custom:desktopctl-catppuccin-macchiato\"}' \"$@\"; }".to_owned(),
        ];
        let lines: Vec<&str> = first.lines().collect();
        assert_eq!(lines.len(), 6);
        assert_eq!(lines[0], expected_lines[0]);
        assert_eq!(lines[1], expected_lines[1]);
        assert_eq!(lines[2], expected_lines[2]);
        assert!(lines[3].starts_with(&expected_lines[3]));
        assert_eq!(lines[4], expected_lines[4]);
        assert_eq!(lines[5], expected_lines[5]);

        let inodes_before = [
            fs::metadata(&starship_path)?.ino(),
            fs::metadata(&bat_path)?.ino(),
            fs::metadata(&neovim_path)?.ino(),
            fs::metadata(&claude_path)?.ino(),
            fs::metadata(&opencode_path)?.ino(),
        ];
        let second = render_theme_env(scheme)?;
        assert_eq!(first, second);
        let inodes_after = [
            fs::metadata(&starship_path)?.ino(),
            fs::metadata(&bat_path)?.ino(),
            fs::metadata(&neovim_path)?.ino(),
            fs::metadata(&claude_path)?.ino(),
            fs::metadata(&opencode_path)?.ino(),
        ];
        assert_eq!(inodes_before, inodes_after);

        Ok(())
    }
}
