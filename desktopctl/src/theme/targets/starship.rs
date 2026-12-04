use super::Target;
use crate::theme::{
    color::{self, blend, color_difference, contrast_ratio},
    schema::{ColorScheme, ThemeState},
};

pub const TARGET: Target = Target::concat(
    "starship",
    &["color_scheme"],
    "~/.config/starship.toml",
    "bases/starship.toml",
    generate,
)
.comment("#");

/// The prompt character is a glyph, not a run of text, so it is held to the
/// non-text contrast bar rather than the reading one.
const WCAG_AA_NON_TEXT: f64 = 3.0;

/// Oklab separation two adjacent plates need before the chevron between them
/// reads as a seam rather than as one continuous bar.
const MIN_PLATE_SEPARATION: f64 = 0.09;

/// Minimum Oklab separation between non-adjacent coloured plates so low-chroma
/// palettes do not repeat a hue across the bar.
#[cfg(test)]
const MIN_DISTINCT_PLATE: f64 = 0.05;

/// Neutral plates mix `bg` toward `fg` instead of reusing `bg1`/`bg3`, which are too close to `bg`.
const TOOL_PLATE_MIX: f64 = 0.18;
const TIME_PLATE_MIX: f64 = 0.38;

/// Ink from the scheme's own colours; black/white only when none clears AA.
fn readable_on(plate: &str, colors: &ColorScheme) -> String {
    color::readable_on(
        plate,
        &[
            &colors.fg,
            &colors.bg,
            &colors.fg2,
            &colors.fg3,
            &colors.fg4,
            &colors.bg_dim,
            &colors.bg1,
            &colors.bg2,
            &colors.bg3,
        ],
    )
}

/// First candidate clearing `MIN_PLATE_SEPARATION` against both `adjacent` and
/// `earlier`, else the candidate clearing `adjacent` that stays furthest from `earlier`.
fn distinct_plate(candidates: &[&str], adjacent: &str, earlier: &[&str]) -> String {
    let min_sep = |candidate: &str, others: &[&str]| {
        others
            .iter()
            .map(|plate| color_difference(candidate, plate))
            .fold(f64::INFINITY, f64::min)
    };

    if let Some(best) = candidates.iter().find(|&&candidate| {
        color_difference(candidate, adjacent) >= MIN_PLATE_SEPARATION
            && min_sep(candidate, earlier) >= MIN_PLATE_SEPARATION
    }) {
        return (*best).to_owned();
    }

    if let Some(best) = candidates
        .iter()
        .filter(|&&candidate| color_difference(candidate, adjacent) >= MIN_PLATE_SEPARATION)
        .max_by(|&&left, &&right| {
            min_sep(left, earlier).total_cmp(&min_sep(right, earlier))
        })
    {
        return (*best).to_owned();
    }

    candidates
        .iter()
        .max_by(|&&left, &&right| {
            color_difference(left, adjacent).total_cmp(&color_difference(right, adjacent))
        })
        .copied()
        .unwrap_or(candidates[0])
        .to_owned()
}

/// Base hue while legible on `bg`, else the bright variant; never the higher-contrast one (solarized's bright red is orange).
fn on_background<'a>(base: &'a str, bright: &'a str, colors: &ColorScheme) -> &'a str {
    if contrast_ratio(base, &colors.bg) >= WCAG_AA_NON_TEXT {
        return base;
    }
    if contrast_ratio(bright, &colors.bg) > contrast_ratio(base, &colors.bg) {
        bright
    } else {
        base
    }
}

/// The six plates, in the order the prompt draws them.
struct Plates {
    identity: String,
    path: String,
    git: String,
    lang: String,
    tool: String,
    time: String,
}

fn plates(colors: &ColorScheme) -> Plates {
    // Identity resolves against the yellow the path plate will take; see docs/theming.md.
    let identity = distinct_plate(
        &[
            &colors.orange,
            &colors.red,
            &colors.orange_bright,
            &colors.red_bright,
        ],
        &colors.yellow,
        &[],
    );

    let path = distinct_plate(&[&colors.yellow, &colors.yellow_bright], &identity, &[]);

    // "aqua" in gruvbox's names, which is this palette's cyan slot.
    let git = distinct_plate(
        &[
            &colors.cyan,
            &colors.cyan_bright,
            &colors.green,
            &colors.green_bright,
        ],
        &path,
        &[&identity],
    );

    let lang = distinct_plate(
        &[
            &colors.blue,
            &colors.blue_bright,
            &colors.purple,
            &colors.purple_bright,
        ],
        &git,
        &[&identity, &path],
    );

    Plates {
        identity,
        path,
        git,
        lang,
        tool: blend(&colors.bg, &colors.fg, TOOL_PLATE_MIX),
        time: blend(&colors.bg, &colors.fg, TIME_PLATE_MIX),
    }
}

pub fn generate(colors: &ColorScheme, _state: &ThemeState) -> crate::Result<String> {
    let plates = plates(colors);

    Ok(format!(
        concat!(
            "\n[palettes.current]\n",
            "color_identity = '{}'\n",
            "color_identity_fg = '{}'\n",
            "color_path = '{}'\n",
            "color_path_fg = '{}'\n",
            "color_git = '{}'\n",
            "color_git_fg = '{}'\n",
            "color_lang = '{}'\n",
            "color_lang_fg = '{}'\n",
            "color_tool = '{}'\n",
            "color_tool_fg = '{}'\n",
            "color_time = '{}'\n",
            "color_time_fg = '{}'\n",
            "color_ok = '{}'\n",
            "color_err = '{}'\n",
            "color_warn = '{}'\n",
            "color_mode = '{}'\n",
        ),
        plates.identity,
        readable_on(&plates.identity, colors),
        plates.path,
        readable_on(&plates.path, colors),
        plates.git,
        readable_on(&plates.git, colors),
        plates.lang,
        readable_on(&plates.lang, colors),
        plates.tool,
        readable_on(&plates.tool, colors),
        plates.time,
        readable_on(&plates.time, colors),
        on_background(&colors.green, &colors.green_bright, colors),
        on_background(&colors.red, &colors.red_bright, colors),
        on_background(&colors.yellow, &colors.yellow_bright, colors),
        on_background(&colors.purple, &colors.purple_bright, colors),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::color::WCAG_AA_NORMAL_TEXT;
    use crate::theme::targets::testsupport::{load_repo_colors, repo_schemes};

    #[test]
    fn every_scheme_keeps_plate_text_above_aa() {
        for name in repo_schemes() {
            let colors = load_repo_colors(&name);
            let plates = plates(&colors);
            for (label, plate) in [
                ("identity", &plates.identity),
                ("path", &plates.path),
                ("git", &plates.git),
                ("lang", &plates.lang),
                ("tool", &plates.tool),
                ("time", &plates.time),
            ] {
                let ratio = contrast_ratio(plate, &readable_on(plate, &colors));
                assert!(
                    ratio >= WCAG_AA_NORMAL_TEXT,
                    "{name} {label} plate {plate} has contrast {ratio:.2}"
                );
            }
        }
    }

    #[test]
    fn every_scheme_keeps_the_coloured_plates_apart() {
        for name in repo_schemes() {
            let colors = load_repo_colors(&name);
            let plates = plates(&colors);
            let coloured = [
                ("identity", &plates.identity),
                ("path", &plates.path),
                ("git", &plates.git),
                ("lang", &plates.lang),
            ];
            for (index, (left_label, left)) in coloured.iter().enumerate() {
                for (offset, (right_label, right)) in coloured[index + 1..].iter().enumerate() {
                    let distance = color_difference(left, right);
                    let threshold = if offset == 0 {
                        MIN_PLATE_SEPARATION
                    } else {
                        MIN_DISTINCT_PLATE
                    };
                    assert!(
                        distance >= threshold,
                        "{name}: {left_label} {left} and {right_label} {right} \
                         are only {distance:.3} apart (expected >= {threshold:.2})"
                    );
                }
            }
        }
    }

    #[test]
    fn every_scheme_keeps_the_neutral_plates_stepping_away_from_the_background() {
        for name in repo_schemes() {
            let colors = load_repo_colors(&name);
            let plates = plates(&colors);
            // bg1 can sit 1.07 from bg; the mixed plates give trailing segments an edge.
            assert!(
                contrast_ratio(&plates.tool, &colors.bg) > 1.15,
                "{name}: tool plate is flush with the background"
            );
            assert!(
                contrast_ratio(&plates.time, &plates.tool) > 1.15,
                "{name}: time plate is flush with the tool plate"
            );
            assert!(
                contrast_ratio(&plates.time, &colors.bg) > 1.4,
                "{name}: time plate is flush with the background"
            );
        }
    }

    #[test]
    fn gruvbox_reproduces_the_powerline_preset_the_order_came_from() {
        let colors = load_repo_colors("gruvbox-dark");
        let plates = plates(&colors);
        assert_eq!(plates.identity, colors.orange);
        assert_eq!(plates.path, colors.yellow);
        assert_eq!(plates.git, colors.cyan);
        assert_eq!(plates.lang, colors.blue);
    }

    /// rose-pine defines one warm hue under both `orange` and `yellow`, so the
    /// identity plate has to leave the pair rather than repeat the path plate.
    #[test]
    fn a_scheme_whose_orange_is_its_yellow_moves_the_identity_plate() {
        let colors = load_repo_colors("rose-pine");
        assert_eq!(colors.orange, colors.yellow, "fixture assumption");

        let plates = plates(&colors);
        assert_eq!(plates.path, colors.yellow);
        assert_eq!(plates.identity, colors.red);
    }
}
