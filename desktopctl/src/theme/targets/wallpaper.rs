use super::{Target, sddm};
use crate::{
    cmd::{self, find_command},
    fs_util::{expand_user_path, prepare_temp_path},
    paths,
    theme::{
        dither, file_fingerprint,
        schema::{ColorScheme, ThemeState},
        wallpaper_browser::sanitize_stem,
        write_png,
    },
};
use image::{DynamicImage, ImageReader};
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

pub const TARGET: Target = Target::hooks(
    "wallpaper",
    &[
        "color_scheme",
        "wallpaper",
        "filter_wallpaper",
        "dither_wallpaper",
    ],
)
.sync_safe(false)
.on_apply(on_apply);

fn awww_command(path: &str) -> Vec<String> {
    vec![
        "awww".to_owned(),
        "img".to_owned(),
        path.to_owned(),
        "--transition-type".to_owned(),
        "fade".to_owned(),
        "--transition-duration".to_owned(),
        "0.3".to_owned(),
    ]
}

/// Where a render of `source` is cached; `inputs` is everything else it depends on.
fn cached(source: &Path, tag: &str, inputs: &str) -> crate::Result<PathBuf> {
    let stem = sanitize_stem(
        source
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default(),
    );
    let fingerprint = file_fingerprint(source, true, inputs)?;
    Ok(paths::xdg_cache_home()?
        .join("desktopctl/wallpaper-filtered")
        .join(format!("{stem}-{tag}-{fingerprint}.png")))
}

fn tinted_path(source: &Path, colors: &ColorScheme, state: &ThemeState) -> crate::Result<PathBuf> {
    let scheme = sanitize_stem(&state.color_scheme);
    cached(source, &scheme, &format!("{:?}", colors.palette))
}

fn rendered_path(
    source: &Path,
    colors: &ColorScheme,
    state: &ThemeState,
) -> crate::Result<PathBuf> {
    let mode = state.dither_wallpaper;
    match (state.filter_wallpaper, mode.is_enabled()) {
        (false, false) => Ok(source.to_owned()),
        (true, false) => tinted_path(source, colors, state),
        (false, true) => cached(source, mode.as_str(), ""),
        (true, true) => {
            let scheme = sanitize_stem(&state.color_scheme);
            cached(
                source,
                &format!("{scheme}-{}", mode.as_str()),
                &format!("{colors:?}"),
            )
        }
    }
}

/// The render to show, or the source while there is none.
pub(crate) fn selected_wallpaper_path(
    colors: &ColorScheme,
    state: &ThemeState,
) -> crate::Result<PathBuf> {
    let source = expand_user_path(&state.wallpaper)?;
    Ok(rendered_path(&source, colors, state)
        .ok()
        .filter(|path| path.is_file())
        .unwrap_or(source))
}

fn warn(message: &str) {
    eprintln!("  wallpaper warning: {message}");
}

/// awww accepts connections before it has registered an output, and `img` fails with "none of the
/// requested outputs are valid" until it has; `awww query` prints one line per registered output.
fn awww_outputs() -> Option<String> {
    const TIMEOUT: Duration = Duration::from_secs(5);
    const POLL_INTERVAL: Duration = Duration::from_millis(50);

    find_command("awww")?;
    let deadline = Instant::now() + TIMEOUT;
    while Instant::now() < deadline {
        if let Ok(outputs) = cmd::output(["awww", "query"])
            && !outputs.trim().is_empty()
        {
            return Some(outputs);
        }
        thread::sleep(POLL_INTERVAL);
    }
    None
}

fn apply_wallpaper(path: &Path) {
    // Re-sending the image awww already shows costs a full decode of the source.
    let shown = format!("image: {}", path.display());
    if awww_outputs().is_some_and(|outputs| outputs.lines().all(|line| line.ends_with(&shown))) {
        return;
    }
    if let Err(error) = cmd::run(awww_command(&path.display().to_string())) {
        warn(&format!(
            "failed to apply wallpaper {}: {error}",
            path.display()
        ));
    }
}

fn tint(source: &Path, colors: &ColorScheme, state: &ThemeState) -> crate::Result<PathBuf> {
    let output = tinted_path(source, colors, state)?;
    if output.is_file() {
        return Ok(output);
    }
    let partial = prepare_temp_path(&output, "lutgen")?;
    let mut lutgen = vec![
        "lutgen".to_owned(),
        "apply".to_owned(),
        "--cache".to_owned(),
        "--output".to_owned(),
        partial.display().to_string(),
        source.display().to_string(),
        "--".to_owned(),
    ];
    lutgen.extend(colors.palette.iter().cloned());
    let tinted = cmd::run(&lutgen).and_then(|()| Ok(fs::rename(&partial, &output)?));
    if tinted.is_err() {
        let _ = fs::remove_file(&partial);
    }
    tinted.map(|()| output)
}

fn render(source: &Path, colors: &ColorScheme, state: &ThemeState) -> crate::Result<PathBuf> {
    let (input, scheme) = if state.filter_wallpaper {
        (tint(source, colors, state)?, Some(colors))
    } else {
        (source.to_owned(), None)
    };
    let output = rendered_path(source, colors, state)?;
    if !output.is_file() {
        let decoded = ImageReader::open(input)?.decode()?;
        let dithered = dither::apply_dither(&decoded, state.dither_wallpaper, scheme);
        write_png(&output, &DynamicImage::ImageRgb8(dithered))?;
    }
    Ok(output)
}

pub fn on_apply(colors: &ColorScheme, state: &ThemeState) -> crate::Result<()> {
    let source = expand_user_path(&state.wallpaper)?;
    if !source.is_file() {
        warn(&format!(
            "source wallpaper does not exist: {}",
            source.display()
        ));
        return Ok(());
    }

    let staged = selected_wallpaper_path(colors, state)?;
    let shown = render(&source, colors, state).unwrap_or_else(|error| {
        warn(&format!("{error}; using the original wallpaper"));
        source
    });
    apply_wallpaper(&shown);
    if shown != staged {
        // The greeter was staged before this render existed.
        sddm::persist(colors, state)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{ScopedEnvVar, TempDir, env_lock};
    use crate::theme::schema::WallpaperDither;
    use crate::theme::targets::testsupport::{dummy_state, load_repo_colors};
    use image::{Rgb, RgbImage};
    use std::collections::HashSet;

    fn wallpaper_state(dir: &TempDir) -> ThemeState {
        let source = dir.path().join("wall.png");
        RgbImage::from_pixel(4, 4, Rgb([10, 20, 30]))
            .save(&source)
            .expect("save wallpaper");
        let mut state = dummy_state();
        state.wallpaper = source.display().to_string();
        state.color_scheme = "gruvbox-dark".to_owned();
        state
    }

    #[test]
    fn every_filter_and_dither_mode_and_scheme_has_its_own_render() -> crate::Result<()> {
        let _lock = env_lock();
        let dir = TempDir::new("desktopctl-wallpaper-cache-keys")?;
        let _cache = ScopedEnvVar::set("XDG_CACHE_HOME", dir.path().join("cache"));
        let mut state = wallpaper_state(&dir);
        let source = PathBuf::from(&state.wallpaper);
        let colors = load_repo_colors("gruvbox-dark");
        let mut recolored = colors.clone();
        recolored.accent = "#123456".to_owned();

        let mut paths = HashSet::new();
        for filter in [false, true] {
            for dither in [
                WallpaperDither::Off,
                WallpaperDither::Bayer,
                WallpaperDither::Halftone,
            ] {
                state.filter_wallpaper = filter;
                state.dither_wallpaper = dither;
                assert!(paths.insert(rendered_path(&source, &colors, &state)?));
                assert_eq!(
                    rendered_path(&source, &recolored, &state)?
                        != rendered_path(&source, &colors, &state)?,
                    filter && dither.is_enabled(),
                    "accent reaches only the dithered palette"
                );
            }
        }
        assert!(paths.contains(&source));
        Ok(())
    }

    #[test]
    fn a_failed_tint_leaves_nothing_in_the_cache() -> crate::Result<()> {
        let _lock = env_lock();
        let dir = TempDir::new("desktopctl-wallpaper-no-lutgen")?;
        let _cache = ScopedEnvVar::set("XDG_CACHE_HOME", dir.path().join("cache"));
        let _path = ScopedEnvVar::set("PATH", dir.path());
        let mut state = wallpaper_state(&dir);
        let colors = load_repo_colors("gruvbox-dark");
        state.dither_wallpaper = WallpaperDither::Bayer;
        state.filter_wallpaper = true;
        let source = PathBuf::from(&state.wallpaper);
        assert!(render(&source, &colors, &state).is_err());
        assert!(!rendered_path(&source, &colors, &state)?.exists());
        assert_eq!(selected_wallpaper_path(&colors, &state)?, source);

        state.filter_wallpaper = false;
        let rendered = render(&source, &colors, &state)?;
        assert_eq!(selected_wallpaper_path(&colors, &state)?, rendered);
        Ok(())
    }
}
