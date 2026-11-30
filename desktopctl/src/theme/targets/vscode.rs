use super::Target;
use crate::{
    fs_util::expand_user_path,
    theme::{
        font_metrics,
        schema::{ColorScheme, ThemeState},
    },
};
use rusqlite::{Connection, params};
use serde_json::{Map, Value};
use std::path::Path;

pub const TARGET: Target = Target::concat(
    "vscode",
    &[
        "color_scheme",
        "mono_font",
        "mono_font_size",
        "vscode_mono_font_size_offset",
    ],
    "~/.config/Code/User/settings.json",
    "bases/vscode.json",
    generate,
)
.persist(|colors, _| enable_theme_extensions(colors, "~/.config/Code/User"));

fn css_font_family(name: &str) -> String {
    format!("'{}'", name.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn editor_font_family(name: &str) -> String {
    if name.contains("Nerd Font") {
        name.to_owned()
    } else {
        format!("{}, 'Symbols Nerd Font Mono', monospace", css_font_family(name))
    }
}

fn terminal_font_family(name: &str) -> String {
    if name.contains("Nerd Font") && !name.contains("Nerd Font Mono") {
        format!(
            "{}, {}, monospace",
            css_font_family(&format!("{name} Mono")),
            css_font_family(name)
        )
    } else if name.contains("Nerd Font") {
        format!("{}, monospace", css_font_family(name))
    } else {
        format!("{}, 'Symbols Nerd Font Mono', monospace", css_font_family(name))
    }
}

pub fn generate(colors: &ColorScheme, state: &ThemeState) -> crate::Result<String> {
    let font_size = font_metrics::json_font_size(state.mono_font_size_for(TARGET.name)?);

    let mut root = Map::new();
    root.insert(
        "workbench.colorTheme".to_owned(),
        Value::String(colors.app_themes.vscode.name.clone()),
    );
    root.insert(
        "workbench.iconTheme".to_owned(),
        Value::String(colors.vscode_icon_theme().to_owned()),
    );
    if colors.vscode_icon_theme() == ColorScheme::FALLBACK_VSCODE_ICON_THEME {
        root.insert(
            "material-icon-theme.folders.color".to_owned(),
            Value::String(colors.accent.clone()),
        );
    }
    root.insert(
        "editor.fontFamily".to_owned(),
        Value::String(editor_font_family(&state.mono_font)),
    );
    root.insert("editor.fontSize".to_owned(), font_size.clone());
    root.insert(
        "terminal.integrated.fontFamily".to_owned(),
        Value::String(terminal_font_family(&state.mono_font)),
    );
    root.insert("terminal.integrated.fontSize".to_owned(), font_size);

    Ok(serde_json::to_string_pretty(&root)?)
}

/// Re-enables the scheme's color and icon theme extensions in a VS Code-family
/// editor whose user data lives in `user_dir`.
pub fn enable_theme_extensions(colors: &ColorScheme, user_dir: &str) -> crate::Result<()> {
    let extension_ids = colors.vscode_extension_ids();
    let db_path = expand_user_path(&format!("{user_dir}/globalStorage/state.vscdb"))?;
    enable_extensions_in_db(&db_path, &extension_ids, user_dir)
}

fn enable_extensions_in_db(
    db_path: &Path,
    extension_ids: &[&str],
    label: &str,
) -> crate::Result<()> {
    if extension_ids.is_empty() || !db_path.is_file() {
        return Ok(());
    }

    let connection = Connection::open(db_path)?;
    connection.busy_timeout(std::time::Duration::from_secs(5))?;
    let row = connection.query_row(
        "SELECT value FROM ItemTable WHERE key = ?",
        params!["extensionsIdentifiers/disabled"],
        |row| row.get::<_, String>(0),
    );

    let disabled = match row {
        Ok(value) => value,
        Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(()),
        Err(error) => return Err(error.into()),
    };

    let disabled_value: Value = serde_json::from_str(&disabled)?;
    let Value::Array(entries) = disabled_value else {
        return Ok(());
    };

    let mut enabled = Vec::new();
    let mut updated = Vec::with_capacity(entries.len());
    for entry in entries {
        match entry.get("id").and_then(Value::as_str) {
            Some(id)
                if extension_ids
                    .iter()
                    .any(|wanted| id.eq_ignore_ascii_case(wanted)) =>
            {
                enabled.push(id.to_owned());
            }
            _ => updated.push(entry),
        }
    }

    if enabled.is_empty() {
        return Ok(());
    }

    connection.execute(
        "UPDATE ItemTable SET value = ? WHERE key = ?",
        params![
            serde_json::to_string(&updated)?,
            "extensionsIdentifiers/disabled"
        ],
    )?;
    for extension_id in enabled {
        eprintln!("  {label}: enabled extension {extension_id}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{enable_extensions_in_db, generate};
    use crate::{
        test_support::TempDir,
        theme::{
            schema::ColorScheme,
            targets::testsupport::{dummy_colors, dummy_state, load_repo_colors},
        },
    };
    use rusqlite::{Connection, params};
    use serde_json::{Value, json};
    use std::path::{Path, PathBuf};

    fn settings(scheme_name: &str) -> Value {
        let colors = load_repo_colors(scheme_name);
        let text = generate(&colors, &dummy_state()).expect("vscode settings generate");
        serde_json::from_str(&text).expect("generated settings are JSON")
    }

    fn seed_disabled_db(dir: &TempDir, name: &str, ids: &[&str]) -> PathBuf {
        let db_path = dir.path().join(name);
        let connection = Connection::open(&db_path).expect("create state db");
        connection
            .execute(
                "CREATE TABLE ItemTable (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
                [],
            )
            .expect("create ItemTable");
        let entries = ids.iter().map(|id| json!({ "id": id })).collect::<Vec<_>>();
        connection
            .execute(
                "INSERT INTO ItemTable (key, value) VALUES (?, ?)",
                params![
                    "extensionsIdentifiers/disabled",
                    Value::Array(entries).to_string()
                ],
            )
            .expect("seed disabled extensions");
        db_path
    }

    fn read_disabled_ids(db_path: &Path) -> Vec<String> {
        let connection = Connection::open(db_path).expect("open state db");
        let raw: String = connection
            .query_row(
                "SELECT value FROM ItemTable WHERE key = ?",
                params!["extensionsIdentifiers/disabled"],
                |row| row.get(0),
            )
            .expect("read disabled extensions");
        let entries: Vec<Value> = serde_json::from_str(&raw).expect("valid JSON array");
        entries
            .into_iter()
            .filter_map(|entry| entry.get("id").and_then(Value::as_str).map(str::to_owned))
            .collect()
    }

    #[test]
    fn the_neutral_icon_set_is_tinted_but_a_matched_one_is_left_alone() {
        // Catppuccin ships its own icons, so nothing should recolor them.
        let matched = settings("catppuccin-mocha");
        assert_eq!(matched["workbench.iconTheme"], "catppuccin-mocha");
        assert!(matched.get("material-icon-theme.folders.color").is_none());

        // Nord has none, so it falls back and picks up the scheme accent.
        let fallback = settings("nord");
        assert_eq!(
            fallback["workbench.iconTheme"],
            ColorScheme::FALLBACK_VSCODE_ICON_THEME
        );
        assert_eq!(
            fallback["material-icon-theme.folders.color"],
            load_repo_colors("nord").accent
        );
    }

    #[test]
    fn enable_extensions_re_enables_color_and_icon_extensions_for_every_scheme_shape() {
        let dir = TempDir::new("vscode-enable-extensions").expect("temp dir");

        for (index, (scheme_name, disabled_before, expected_remaining)) in [
            (
                "catppuccin-macchiato",
                vec![
                    "catppuccin.catppuccin-vsc",
                    "catppuccin.catppuccin-vsc-icons",
                    "unrelated.ext",
                ],
                vec!["unrelated.ext"],
            ),
            (
                "gruvbox-dark",
                vec![
                    "jdinhlife.gruvbox",
                    "JonathanHarty.gruvbox-material-icon-theme",
                    "unrelated.ext",
                ],
                vec!["unrelated.ext"],
            ),
            (
                "nord",
                vec![
                    "arcticicestudio.nord-visual-studio-code",
                    "pkief.material-icon-theme",
                    "unrelated.ext",
                ],
                vec!["unrelated.ext"],
            ),
            (
                "catppuccin-macchiato",
                vec!["unrelated.ext"],
                vec!["unrelated.ext"],
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let db_path = seed_disabled_db(&dir, &format!("{index}.vscdb"), &disabled_before);
            let colors = load_repo_colors(scheme_name);
            enable_extensions_in_db(&db_path, &colors.vscode_extension_ids(), "vscode")
                .expect("enable extensions succeeds");
            assert_eq!(read_disabled_ids(&db_path), expected_remaining);
        }

        enable_extensions_in_db(
            &dir.path().join("missing.vscdb"),
            &["catppuccin.catppuccin-vsc-icons"],
            "vscode",
        )
        .expect("missing db is a no-op");
    }

    #[test]
    fn vscode_terminal_prefers_mono_nerd_font_variant() {
        let mut state = dummy_state();
        state.mono_font = "JetBrainsMono Nerd Font".to_owned();
        let output = generate(&dummy_colors(), &state).expect("vscode settings generate");
        let parsed: Value = serde_json::from_str(&output).expect("valid JSON");
        assert_eq!(parsed["editor.fontFamily"], "JetBrainsMono Nerd Font");
        assert_eq!(
            parsed["terminal.integrated.fontFamily"],
            "'JetBrainsMono Nerd Font Mono', 'JetBrainsMono Nerd Font', monospace"
        );
    }

    #[test]
    fn vscode_non_nerd_font_gets_symbols_fallback_and_scaled_size() {
        for family in ["TX-02", "Comic Code Ligatures", "CozetteVector"] {
            let mut state = dummy_state();
            state.mono_font = family.to_owned();
            state.mono_font_scale = Some(0.55 / 0.518);
            let output = generate(&dummy_colors(), &state).expect("vscode settings generate");
            let parsed: Value = serde_json::from_str(&output).expect("valid JSON");
            let expected = format!("'{family}', 'Symbols Nerd Font Mono', monospace");
            assert_eq!(parsed["editor.fontFamily"], expected);
            assert_eq!(parsed["terminal.integrated.fontFamily"], expected);
            assert_eq!(parsed["editor.fontSize"], serde_json::json!(14.9));
            assert_eq!(parsed["terminal.integrated.fontSize"], serde_json::json!(14.9));
        }
    }
}
