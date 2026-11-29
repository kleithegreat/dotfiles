use super::Target;
use crate::theme::schema::{ColorScheme, ThemeState};

pub const TARGET: Target =
    Target::standalone("ssh", &["color_scheme"], "~/.config/ssh/theme.conf", generate)
        .comment("#");

pub fn generate(_colors: &ColorScheme, state: &ThemeState) -> crate::Result<String> {
    Ok(format!("SetEnv DESKTOPCTL_SCHEME={}\n", state.color_scheme))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::targets::testsupport::{dummy_state, load_repo_colors};

    #[test]
    fn emits_canonical_color_scheme_stem() {
        let mut state = dummy_state();
        state.color_scheme = "nord".to_owned();
        let colors = load_repo_colors("nord");
        assert_eq!(
            generate(&colors, &state).expect("ssh target should render"),
            "SetEnv DESKTOPCTL_SCHEME=nord\n"
        );
    }
}
