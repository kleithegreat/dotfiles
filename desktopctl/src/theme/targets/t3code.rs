use super::Target;
use crate::theme::{
    color::{blend, readable_on},
    schema::{ColorScheme, ThemeState},
};
use serde_json::{Value, json};

/// The filename is T3 Code's theme id; it only shows once that id is selected.
pub const TARGET: Target = Target::standalone(
    "t3code",
    &["color_scheme"],
    "~/.t3/userdata/themes/desktopctl.json",
    generate,
);

/// T3 Code derives every role from the `canvas` and `accent` seeds, tinting
/// surfaces with the accent hue; the overrides pin the neutral ramp and the
/// status colours back to the scheme's own.
pub fn generate(colors: &ColorScheme, _state: &ThemeState) -> crate::Result<String> {
    let status_mix = if colors.is_dark() { 0.16 } else { 0.08 };
    let error_surface = blend(&colors.bg, &colors.red, status_mix);
    let warning_surface = blend(&colors.bg, &colors.yellow, status_mix);
    let accent_fg = readable_on(&colors.accent, &[&colors.bg, &colors.fg]);
    let error_fg = readable_on(&error_surface, &[&colors.red, &colors.fg]);
    let warning_fg = readable_on(&warning_surface, &[&colors.yellow, &colors.fg]);
    let colors_map: serde_json::Map<String, Value> = [
        ("text", colors.fg.as_str()),
        ("textMuted", &colors.fg3),
        ("secondaryLabel", &colors.fg3),
        ("iconMuted", &colors.fg4),
        ("placeholder", &colors.fg4),
        ("toolbarForeground", &colors.fg),
        ("toolbarControl", &colors.bg1),
        ("toolbarControlForeground", &colors.fg),
        ("toolbarControlHover", &colors.bg2),
        ("toolbarBorder", &colors.bg2),
        ("surface", &colors.bg),
        ("surfaceRaised", &colors.bg1),
        ("surfaceOverlay", &colors.bg2),
        ("border", &colors.bg3),
        ("input", &colors.bg3),
        ("muted", &colors.bg1),
        ("mutedForeground", &colors.fg3),
        ("secondary", &colors.bg2),
        ("secondaryForeground", &colors.fg),
        ("accentForeground", &accent_fg),
        ("error", &colors.red),
        ("errorSurface", &error_surface),
        ("errorForeground", &error_fg),
        ("warning", &colors.yellow),
        ("warningSurface", &warning_surface),
        ("warningForeground", &warning_fg),
        ("codeBackground", &colors.bg1),
        ("codeForeground", &colors.fg),
        ("sidebar", &colors.bg_dim),
        ("sidebarForeground", &colors.fg),
        ("sidebarMutedForeground", &colors.fg3),
        ("sidebarControlSurface", &colors.bg1),
        ("sidebarRowHover", &colors.bg1),
        ("sidebarRowActive", &colors.bg2),
        ("sidebarRowSelected", &colors.bg2),
        ("sidebarBorder", &colors.bg2),
        ("terminalBackground", &colors.bg),
        ("terminalForeground", &colors.fg),
        ("terminalCursor", &colors.fg),
        ("terminalSelection", &colors.bg3),
        ("terminalScrollbar", &colors.bg2),
        ("terminalScrollbarHover", &colors.bg3),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), json!(v)))
    .collect();
    let root = json!({
        "name": "desktopctl",
        "appearance": colors.appearance.as_str(),
        "canvas": colors.bg,
        "accent": colors.accent,
        "colors": colors_map,
    });

    Ok(format!("{}\n", serde_json::to_string_pretty(&root)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::color::contrast_ratio;
    use crate::theme::targets::testsupport::{dummy_state, load_repo_colors, repo_schemes};

    fn render(scheme: &str) -> Value {
        serde_json::from_str(
            &generate(&load_repo_colors(scheme), &dummy_state()).expect("generates"),
        )
        .expect("valid json")
    }

    #[test]
    fn foregrounds_on_fills_clear_aa() {
        for scheme in repo_schemes() {
            let value = render(&scheme);
            let role = |name: &str| value["colors"][name].as_str().expect(name).to_owned();
            for (plate, ink) in [
                (
                    value["accent"].as_str().expect("accent").to_owned(),
                    role("accentForeground"),
                ),
                (role("errorSurface"), role("errorForeground")),
                (role("warningSurface"), role("warningForeground")),
            ] {
                assert!(
                    contrast_ratio(&plate, &ink) >= 4.5,
                    "{scheme}: {ink} on {plate}"
                );
            }
        }
    }
}
