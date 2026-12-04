use super::Target;
use crate::theme::{
    font_metrics,
    schema::{ColorScheme, ThemeState},
};
use serde_json::json;

pub const TARGET: Target = Target::concat(
    "zed",
    &[
        "color_scheme",
        "system_font",
        "mono_font",
        "font_size",
        "mono_font_size",
        "zed_mono_font_size_offset",
    ],
    "~/.config/zed/settings.json",
    "bases/zed.json",
    generate,
);

pub fn generate(colors: &ColorScheme, state: &ThemeState) -> crate::Result<String> {
    let theme = &colors.app_themes.zed;
    let mut root = json!({
        "theme": theme.name,
        "buffer_font_family": state.mono_font,
        "buffer_font_size": font_metrics::json_font_size(state.mono_font_size_for(TARGET.name)?),
        "ui_font_family": state.system_font,
        "ui_font_size": state.font_size,
    });
    if let Some(extension_id) = &theme.extension_id {
        root["auto_install_extensions"] = json!({ extension_id: true });
    }

    Ok(serde_json::to_string_pretty(&root)?)
}

#[cfg(test)]
mod tests {
    use super::generate;
    use crate::theme::{
        font_metrics::MonoFontMetrics,
        targets::testsupport::{dummy_state, load_repo_colors},
    };

    fn settings(scheme_name: &str) -> serde_json::Value {
        let text = generate(&load_repo_colors(scheme_name), &dummy_state()).expect("zed settings");
        serde_json::from_str(&text).expect("generated settings are JSON")
    }

    #[test]
    fn an_extension_theme_installs_its_extension_and_a_bundled_one_installs_nothing() {
        let nord = settings("nord");
        assert_eq!(nord["theme"], "Nord Dark");
        assert_eq!(nord["auto_install_extensions"]["nord"], true);

        assert!(settings("gruvbox-dark").get("auto_install_extensions").is_none());
    }

    #[test]
    fn scales_buffer_font_size_using_mono_font_metrics() {
        let colors = load_repo_colors("nord");
        let mut state = dummy_state();
        state.mono_font = "TX02 Nerd Font".to_owned();
        state.zed_mono_font_size_offset = 4;
        state.mono_font_metrics = Some(MonoFontMetrics::scaled(0.55 / 0.518));

        let rendered = generate(&colors, &state).expect("zed settings");
        let parsed: serde_json::Value = serde_json::from_str(&rendered).expect("json");
        assert_eq!(parsed["buffer_font_family"], "TX02 Nerd Font");
        assert_eq!(parsed["buffer_font_size"], serde_json::json!(15.9));
    }
}
