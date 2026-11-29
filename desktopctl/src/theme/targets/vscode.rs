use super::Target;
use crate::{
    fs_util::expand_user_path,
    theme::schema::{ColorScheme, ThemeState},
};
use rusqlite::{Connection, params};
use serde_json::{Map, Value};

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
.persist(|colors, _| enable_theme_extension(colors, "~/.config/Code/User"));

fn css_font_family(name: &str) -> String {
    format!("'{}'", name.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn terminal_font_family(name: &str) -> String {
    if name.contains("Nerd Font") && !name.contains("Nerd Font Mono") {
        format!(
            "{}, {}, monospace",
            css_font_family(&format!("{name} Mono")),
            css_font_family(name)
        )
    } else {
        format!("{}, monospace", css_font_family(name))
    }
}

pub fn generate(colors: &ColorScheme, state: &ThemeState) -> crate::Result<String> {
    let font_size = state.mono_font_size_for(TARGET.name)?;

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
        Value::String(state.mono_font.clone()),
    );
    root.insert("editor.fontSize".to_owned(), Value::from(font_size));
    root.insert(
        "terminal.integrated.fontFamily".to_owned(),
        Value::String(terminal_font_family(&state.mono_font)),
    );
    root.insert(
        "terminal.integrated.fontSize".to_owned(),
        Value::from(font_size),
    );

    Ok(serde_json::to_string_pretty(&root)?)
}

/// Re-enables the scheme's theme extension in a VS Code-family editor whose
/// user data lives in `user_dir`.
pub fn enable_theme_extension(colors: &ColorScheme, user_dir: &str) -> crate::Result<()> {
    let Some(extension_id) = colors.vscode_extension_id() else {
        return Ok(());
    };

    let db_path = expand_user_path(&format!("{user_dir}/globalStorage/state.vscdb"))?;
    if !db_path.is_file() {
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

    let original_len = entries.len();
    let updated = entries
        .into_iter()
        .filter(|entry| {
            entry
                .get("id")
                .and_then(Value::as_str)
                .map(|id| id != extension_id)
                .unwrap_or(true)
        })
        .collect::<Vec<_>>();

    if updated.len() == original_len {
        return Ok(());
    }

    connection.execute(
        "UPDATE ItemTable SET value = ? WHERE key = ?",
        params![
            serde_json::to_string(&updated)?,
            "extensionsIdentifiers/disabled"
        ],
    )?;
    eprintln!("  {user_dir}: enabled extension {extension_id}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::generate;
    use crate::theme::{
        schema::ColorScheme,
        targets::testsupport::{dummy_colors, dummy_state, load_repo_colors},
    };

    fn settings(scheme_name: &str) -> serde_json::Value {
        let colors = load_repo_colors(scheme_name);
        let text = generate(&colors, &dummy_state()).expect("vscode settings generate");
        serde_json::from_str(&text).expect("generated settings are JSON")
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
    fn vscode_terminal_prefers_mono_nerd_font_variant() {
        let mut state = dummy_state();
        state.mono_font = "JetBrainsMono Nerd Font".to_owned();
        let output = generate(&dummy_colors(), &state).expect("vscode settings generate");
        assert!(
            output.contains(
                "\"terminal.integrated.fontFamily\": \"'JetBrainsMono Nerd Font Mono', 'JetBrainsMono Nerd Font', monospace\""
            ),
            "{output}"
        );
    }
}
