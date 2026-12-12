use super::Target;
use crate::{
    fs_util::{atomic_write, expand_user_path},
    theme::{
        color::blend,
        schema::{ColorScheme, ThemeState},
    },
};
use serde_json::json;
use std::path::Path;

pub const TARGET: Target = Target::concat(
    "opencode",
    &["color_scheme"],
    "~/.config/opencode/tui.json",
    "bases/opencode.json",
    generate,
)
.persist(persist);

const THEME_NAME: &str = "desktopctl";
const THEME_OUTPUT_PATH: &str = "~/.config/opencode/themes/desktopctl.json";
const THEME_SCHEMA_URL: &str = "https://opencode.ai/theme.json";

pub fn generate(_colors: &ColorScheme, _state: &ThemeState) -> crate::Result<String> {
    Ok(serde_json::to_string_pretty(&json!({ "theme": THEME_NAME }))?)
}

pub fn persist(colors: &ColorScheme, _state: &ThemeState) -> crate::Result<()> {
    write_theme(&expand_user_path(THEME_OUTPUT_PATH)?, colors)
}

fn write_theme(path: &Path, colors: &ColorScheme) -> crate::Result<()> {
    atomic_write(path, render_theme(colors).as_bytes())
}

pub(crate) fn render_theme(colors: &ColorScheme) -> String {
    let diff_alpha = if colors.is_dark() { 0.18 } else { 0.10 };
    let diff_line_alpha = if colors.is_dark() { 0.24 } else { 0.14 };
    let diff_added_bg = blend(&colors.bg, &colors.green, diff_alpha);
    let diff_removed_bg = blend(&colors.bg, &colors.red, diff_alpha);
    let diff_added_line_bg = blend(&colors.bg1, &colors.green, diff_line_alpha);
    let diff_removed_line_bg = blend(&colors.bg1, &colors.red, diff_line_alpha);
    let pairs = [
        ("primary", colors.accent.as_str()),
        ("secondary", &colors.purple),
        ("accent", &colors.blue),
        ("error", &colors.red),
        ("warning", &colors.yellow),
        ("success", &colors.green),
        ("info", &colors.cyan),
        ("text", &colors.fg),
        ("textMuted", &colors.fg3),
        // Terminal paints the base, so SSH sessions follow the client's live recolor.
        ("background", "transparent"),
        ("backgroundPanel", &colors.bg1),
        ("backgroundElement", &colors.bg2),
        ("border", &colors.bg3),
        ("borderActive", &colors.accent),
        ("borderSubtle", &colors.bg2),
        ("diffAdded", &colors.green),
        ("diffRemoved", &colors.red),
        ("diffContext", &colors.fg4),
        ("diffHunkHeader", &colors.blue),
        ("diffHighlightAdded", &colors.green_bright),
        ("diffHighlightRemoved", &colors.red_bright),
        ("diffAddedBg", &diff_added_bg),
        ("diffRemovedBg", &diff_removed_bg),
        ("diffContextBg", &colors.bg1),
        ("diffLineNumber", &colors.fg4),
        ("diffAddedLineNumberBg", &diff_added_line_bg),
        ("diffRemovedLineNumberBg", &diff_removed_line_bg),
        ("markdownText", &colors.fg),
        ("markdownHeading", &colors.accent),
        ("markdownLink", &colors.blue),
        ("markdownLinkText", &colors.cyan),
        ("markdownCode", &colors.green),
        ("markdownBlockQuote", &colors.yellow),
        ("markdownEmph", &colors.orange),
        ("markdownStrong", &colors.fg),
        ("markdownHorizontalRule", &colors.bg3),
        ("markdownListItem", &colors.blue),
        ("markdownListEnumeration", &colors.cyan),
        ("markdownImage", &colors.blue),
        ("markdownImageText", &colors.cyan),
        ("markdownCodeBlock", &colors.fg),
        ("syntaxComment", &colors.fg4),
        ("syntaxKeyword", &colors.purple),
        ("syntaxFunction", &colors.blue),
        ("syntaxVariable", &colors.fg),
        ("syntaxString", &colors.green),
        ("syntaxNumber", &colors.orange),
        ("syntaxType", &colors.cyan),
        ("syntaxOperator", &colors.accent),
        ("syntaxPunctuation", &colors.fg2),
    ];
    let theme: serde_json::Map<String, serde_json::Value> = pairs
        .into_iter()
        .map(|(k, v)| (k.to_owned(), json!(v)))
        .collect();
    let root = json!({
        "$schema": THEME_SCHEMA_URL,
        "theme": theme,
    });

    format!(
        "{}\n",
        serde_json::to_string_pretty(&root).unwrap_or_default()
    )
}
