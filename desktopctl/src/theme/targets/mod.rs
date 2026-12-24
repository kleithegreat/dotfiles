mod alacritty;
mod antigravity_ide;
mod bat;
pub(crate) mod claude_code;
mod cursor;
mod ghostty;
mod gtk;
mod gtksourceview;
pub(crate) mod helium;
mod hypr_appearance;
mod hyprland;
mod neovide;
mod neovim;
pub(crate) mod opencode;
mod qt;
mod quickshell;
mod sddm;
mod snappy_switcher;
mod spotify;
mod ssh;
mod starship;
mod t3code;
mod tmux;
mod vicinae;
mod vscode;
mod wallpaper;
mod zathura;
mod zed;
pub(crate) mod zsh;

use crate::theme::schema::{ColorScheme, ThemeState};

pub(crate) fn title_case_kebab(name: &str) -> String {
    name.split('-')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub type GenerateFn = fn(&ColorScheme, &ThemeState) -> crate::Result<String>;
pub type HookFn = fn(&ColorScheme, &ThemeState) -> crate::Result<()>;

#[derive(Debug, Clone, Copy)]
pub enum Assembly {
    /// The generated text is the whole file at `output`.
    Standalone {
        output: &'static str,
        generate: GenerateFn,
    },
    /// The generated text is appended to (or, for JSON, merged into) `base`.
    Concat {
        output: &'static str,
        base: &'static str,
        generate: GenerateFn,
    },
    /// No output file; only `persist` and `on_apply` act.
    Hooks,
}

#[derive(Debug, Clone, Copy)]
pub struct Target {
    pub name: &'static str,
    pub assembly: Assembly,
    pub state_keys: &'static [&'static str],
    pub comment: Option<&'static str>,
    pub sync_safe: bool,
    pub persist: Option<HookFn>,
    pub on_apply: Option<HookFn>,
}

impl Target {
    const fn new(
        name: &'static str,
        assembly: Assembly,
        state_keys: &'static [&'static str],
    ) -> Self {
        Self {
            name,
            assembly,
            state_keys,
            comment: None,
            sync_safe: true,
            persist: None,
            on_apply: None,
        }
    }

    pub const fn standalone(
        name: &'static str,
        state_keys: &'static [&'static str],
        output: &'static str,
        generate: GenerateFn,
    ) -> Self {
        Self::new(name, Assembly::Standalone { output, generate }, state_keys)
    }

    pub const fn concat(
        name: &'static str,
        state_keys: &'static [&'static str],
        output: &'static str,
        base: &'static str,
        generate: GenerateFn,
    ) -> Self {
        Self::new(
            name,
            Assembly::Concat {
                output,
                base,
                generate,
            },
            state_keys,
        )
    }

    pub const fn hooks(name: &'static str, state_keys: &'static [&'static str]) -> Self {
        Self::new(name, Assembly::Hooks, state_keys)
    }

    pub const fn comment(self, comment: &'static str) -> Self {
        Self {
            comment: Some(comment),
            ..self
        }
    }

    pub const fn sync_safe(self, sync_safe: bool) -> Self {
        Self { sync_safe, ..self }
    }

    pub const fn persist(self, persist: HookFn) -> Self {
        Self {
            persist: Some(persist),
            ..self
        }
    }

    pub const fn on_apply(self, on_apply: HookFn) -> Self {
        Self {
            on_apply: Some(on_apply),
            ..self
        }
    }
}

pub fn get(name: &str) -> Option<&'static Target> {
    TARGETS.iter().find(|target| target.name == name)
}

/// Alphabetical by name.
pub const TARGETS: &[Target] = &[
    alacritty::TARGET,
    antigravity_ide::TARGET,
    bat::TARGET,
    claude_code::TARGET,
    cursor::TARGET,
    ghostty::TARGET,
    gtk::TARGET,
    gtksourceview::TARGET,
    helium::TARGET,
    hypr_appearance::TARGET,
    hyprland::TARGET,
    neovide::TARGET,
    neovim::TARGET,
    opencode::TARGET,
    qt::TARGET,
    quickshell::TARGET,
    sddm::TARGET,
    snappy_switcher::TARGET,
    spotify::TARGET,
    ssh::TARGET,
    starship::TARGET,
    t3code::TARGET,
    tmux::TARGET,
    vicinae::TARGET,
    vscode::TARGET,
    wallpaper::TARGET,
    zathura::TARGET,
    zed::TARGET,
    zsh::TARGET,
];

#[cfg(test)]
pub(crate) mod testsupport {
    use crate::test_support::repo_root;
    use crate::theme::schema::{ColorScheme, ThemeState};

    /// Every scheme shipped in `styling/colors`, discovered from disk.
    pub fn repo_schemes() -> Vec<String> {
        let mut names = crate::theme::json_file_stems_by_filename(&repo_root().join("styling/colors"))
            .expect("colors dir");
        names.sort();
        assert!(!names.is_empty(), "expected scheme files in styling/colors");
        names
    }

    pub fn load_repo_colors(scheme_name: &str) -> ColorScheme {
        crate::theme::resolve::load_colors(scheme_name, &repo_root().join("styling/colors"))
            .expect("repo color scheme should deserialize")
    }

    pub fn dummy_state() -> ThemeState {
        let root = repo_root();
        let mut state = ThemeState::load_seed(&root.join("styling"), &root.join("wallpapers"))
            .expect("committed state seed loads");
        state.wallpaper = "/tmp/wallpaper.png".to_owned();
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        test_support::{ScopedEnvVar, env_lock, repo_root},
        theme::{orchestrator::render_output, schema},
    };

    #[test]
    fn every_target_declares_a_unique_name_in_alphabetical_order() {
        let names = TARGETS.iter().map(|target| target.name).collect::<Vec<_>>();
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]), "{names:?}");
        for target in TARGETS {
            for key in target.state_keys {
                assert!(
                    schema::find_field(key).is_some(),
                    "target '{}' references unknown state key '{key}'",
                    target.name
                );
            }
        }
    }
    #[test]
    fn every_target_renders_every_scheme_into_what_its_reader_parses() {
        let _lock = env_lock();
        let _data = ScopedEnvVar::set("DESKTOPCTL_DATA", repo_root().join("styling"));
        let mut state = testsupport::dummy_state();
        state.mono_font = r#"Kevin's "Odd" \ Mono"#.to_owned();
        state.mono_font_metrics = Some(Default::default());

        for scheme in testsupport::repo_schemes() {
            let colors = testsupport::load_repo_colors(&scheme);
            state.color_scheme = scheme.clone();
            for target in TARGETS {
                let (Assembly::Standalone { output, .. } | Assembly::Concat { output, .. }) =
                    target.assembly
                else {
                    continue;
                };
                let label = format!("{} in {scheme}", target.name);
                let text = render_output(target, &colors, &state)
                    .unwrap_or_else(|error| panic!("{label}: {error}"))
                    .expect("a target with an output renders one");
                if output.ends_with(".json") {
                    if let Err(error) = serde_json::from_str::<serde_json::Value>(&text) {
                        panic!("{label}: {error}");
                    }
                } else if output.ends_with(".toml") {
                    if let Err(error) = text.parse::<toml::Table>() {
                        panic!("{label}: {error}");
                    }
                } else if target.name == "bat" {
                    let name = text.strip_prefix("--theme=\"").and_then(|t| t.strip_suffix("\"\n"));
                    assert!(name.is_some_and(|name| !name.contains('"')), "{label}: {text}");
                }
                for color in text.split('#').skip(1) {
                    let digits = color.bytes().take_while(u8::is_ascii_hexdigit).count();
                    assert!(matches!(digits, 0 | 6 | 8), "{label}: #{:.12}", color);
                }
            }
        }
    }
}
