use super::Target;
use crate::theme::{
    color::blend,
    schema::{ColorScheme, ThemeState},
};
use serde_json::json;

/// Only takes effect with `"theme": "custom:desktopctl"` in `~/.claude/settings.json`.
pub const TARGET: Target = Target::standalone(
    "claude_code",
    &["color_scheme"],
    "~/.claude/themes/desktopctl.json",
    generate,
);

pub fn generate(colors: &ColorScheme, _state: &ThemeState) -> crate::Result<String> {
    generate_named(colors, "desktopctl")
}

pub(crate) fn generate_named(colors: &ColorScheme, name: &str) -> crate::Result<String> {
    let diff = |ink: &str, ratio: f64| blend(&colors.bg, ink, ratio);
    let root = json!({
        "name": name,
        "base": colors.appearance.as_str(),
        "overrides": {
            "text": colors.fg,
            "inverseText": colors.bg,
            "inactive": colors.fg3,
            "inactiveShimmer": colors.fg2,
            "subtle": colors.fg4,
            "promptBorder": colors.fg4,
            "promptBorderShimmer": colors.fg3,
            "claude": colors.orange,
            "claudeShimmer": colors.orange_bright,
            "permission": colors.blue,
            "permissionShimmer": colors.blue_bright,
            "suggestion": colors.blue,
            "remember": colors.blue,
            "ide": colors.blue,
            "planMode": colors.cyan,
            "bashBorder": colors.purple,
            "merged": colors.purple,
            "success": colors.green,
            "error": colors.red,
            "warning": colors.yellow,
            "warningShimmer": colors.yellow_bright,
            "diffAdded": diff(&colors.green, 0.25),
            "diffRemoved": diff(&colors.red, 0.25),
            "diffAddedDimmed": diff(&colors.green, 0.12),
            "diffRemovedDimmed": diff(&colors.red, 0.12),
            "diffAddedWord": diff(&colors.green, 0.45),
            "diffRemovedWord": diff(&colors.red, 0.45),
            "userMessageBackground": colors.bg1,
            "userMessageBackgroundHover": colors.bg2,
            "bashMessageBackgroundColor": colors.bg1,
            "memoryBackgroundColor": colors.bg1,
            "composerSidebarBackground": colors.bg_dim,
            "selectionBg": colors.bg3,
            "clawd_background": colors.bg,
        },
    });

    Ok(format!("{}\n", serde_json::to_string_pretty(&root)?))
}
