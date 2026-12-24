use super::Target;
use crate::theme::{
    color::{parse_hex, readable_on_ends},
    schema::{ColorScheme, ThemeState},
};
use std::fmt::Write;

pub const TARGET: Target = Target::standalone(
    "spotify",
    &["color_scheme"],
    "~/.config/spotify/colors.css",
    generate,
);

pub fn generate(colors: &ColorScheme, _state: &ThemeState) -> crate::Result<String> {
    let (shadow, button_disabled) = if colors.is_light() {
        (&colors.bg3, &colors.fg4)
    } else {
        (&colors.bg_dim, &colors.bg3)
    };
    let variables = [
        ("text", &colors.fg),
        ("subtext", &colors.fg3),
        ("main", &colors.bg),
        ("main-elevated", &colors.bg1),
        ("highlight", &colors.bg1),
        ("highlight-elevated", &colors.bg2),
        ("sidebar", &colors.bg_dim),
        ("player", &colors.bg),
        ("card", &colors.bg1),
        ("shadow", shadow),
        ("selected-row", &colors.fg2),
        ("button", &colors.accent),
        ("button-active", &colors.accent),
        ("button-disabled", button_disabled),
        ("tab-active", &colors.bg2),
        ("notification", &colors.blue),
        ("notification-error", &colors.red),
        ("misc", &colors.fg4),
    ];

    let mut css = ":root {\n".to_owned();
    for (name, color) in variables {
        let [red, green, blue] = parse_hex(color)?;
        writeln!(css, "    --spice-{name}: {color};")?;
        writeln!(css, "    --spice-rgb-{name}: {red},{green},{blue};")?;
    }
    css.push_str("}\n");

    // Spicetify leaves the accent's hover and press states Spotify green, and inks it with `sidebar`.
    let ink = readable_on_ends(&colors.accent, &colors.bg, &colors.fg);
    writeln!(css, ".encore-dark-theme .encore-bright-accent-set {{")?;
    for (name, color) in [
        ("background-highlight", &colors.accent),
        ("background-press", &colors.accent),
        ("background-elevated-base", &colors.accent),
        ("background-elevated-highlight", &colors.accent),
        ("background-elevated-press", &colors.accent),
        ("text-base", &ink),
        ("text-subdued", &ink),
        ("essential-base", &ink),
        ("essential-subdued", &ink),
        ("decorative-base", &ink),
    ] {
        writeln!(css, "    --{name}: {color};")?;
    }
    css.push_str("}\n");
    Ok(css)
}
