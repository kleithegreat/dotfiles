use super::Target;
use crate::{
    cmd::{self, find_command},
    fs_util::{expand_user_path, prepare_temp_path},
    paths,
    theme::{
        dither, fnv1a_fingerprint,
        schema::{ColorScheme, ThemeState},
        wallpaper_browser::sanitize_stem,
        write_png,
    },
};
use image::{
    DynamicImage, ImageReader,
    codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder},
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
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

const LUTGEN_CACHE_VERSION: &str = "lutgen-apply-v2";
const DITHER_CACHE_VERSION: &str = "dither-v1";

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

fn cache_root() -> crate::Result<PathBuf> {
    Ok(paths::xdg_cache_home()?.join("desktopctl/wallpaper-filtered"))
}

fn wallpaper_identity_parts(wallpaper: &Path) -> crate::Result<(String, String, String)> {
    let stat = wallpaper.metadata()?;
    let resolved = wallpaper.canonicalize()?;
    let modified_ns = stat
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos()
        .to_string();
    Ok((
        resolved.to_string_lossy().into_owned(),
        stat.len().to_string(),
        modified_ns,
    ))
}

fn cache_key(colors: &ColorScheme, wallpaper: &Path) -> crate::Result<String> {
    let (resolved, len, modified_ns) = wallpaper_identity_parts(wallpaper)?;
    let mut input = String::new();
    input.push_str(LUTGEN_CACHE_VERSION);
    input.push_str(&resolved);
    input.push_str(&len);
    input.push_str(&modified_ns);
    for color in &colors.palette {
        input.push_str(&color.to_ascii_lowercase());
    }
    Ok(fnv1a_fingerprint(&input))
}

fn dither_cache_key(
    colors: &ColorScheme,
    state: &ThemeState,
    wallpaper: &Path,
) -> crate::Result<String> {
    let (resolved, len, modified_ns) = wallpaper_identity_parts(wallpaper)?;
    let mut input = String::new();
    input.push_str(DITHER_CACHE_VERSION);
    input.push_str(state.dither_wallpaper.as_str());
    input.push_str(&resolved);
    input.push_str(&len);
    input.push_str(&modified_ns);
    if state.filter_wallpaper {
        input.push_str(LUTGEN_CACHE_VERSION);
        input.push_str(colors.appearance.as_str());
        input.push_str(&colors.bg.to_ascii_lowercase());
        input.push_str(&colors.bg_dim.to_ascii_lowercase());
        for color in &colors.palette {
            input.push_str(&color.to_ascii_lowercase());
        }
    }
    Ok(fnv1a_fingerprint(&input))
}

pub(crate) fn wallpaper_needs_processing(state: &ThemeState) -> bool {
    state.filter_wallpaper || state.dither_wallpaper.is_enabled()
}

pub(crate) fn filtered_wallpaper_path(
    colors: &ColorScheme,
    state: &ThemeState,
) -> crate::Result<PathBuf> {
    let wallpaper = expand_user_path(&state.wallpaper)?;
    let stem = sanitize_stem(
        wallpaper
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default(),
    );
    let scheme = sanitize_stem(&state.color_scheme);
    Ok(cache_root()?.join(format!(
        "{stem}-{scheme}-{}.png",
        cache_key(colors, &wallpaper)?
    )))
}

pub(crate) fn processed_wallpaper_path(
    colors: &ColorScheme,
    state: &ThemeState,
) -> crate::Result<PathBuf> {
    if state.filter_wallpaper && !state.dither_wallpaper.is_enabled() {
        return filtered_wallpaper_path(colors, state);
    }

    let wallpaper = expand_user_path(&state.wallpaper)?;
    let stem = sanitize_stem(
        wallpaper
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default(),
    );
    let mode = state.dither_wallpaper.as_str();
    let hash = dither_cache_key(colors, state, &wallpaper)?;
    let file_name = if state.filter_wallpaper {
        let scheme = sanitize_stem(&state.color_scheme);
        format!("{stem}-{scheme}-{mode}-{hash}.png")
    } else {
        format!("{stem}-{mode}-{hash}.png")
    };
    Ok(cache_root()?.join(file_name))
}

pub(crate) fn selected_wallpaper_path(
    colors: &ColorScheme,
    state: &ThemeState,
) -> crate::Result<PathBuf> {
    let source = expand_user_path(&state.wallpaper)?;
    if !wallpaper_needs_processing(state) {
        return Ok(source);
    }

    match processed_wallpaper_path(colors, state) {
        Ok(processed) if processed.is_file() => Ok(processed),
        _ => Ok(source),
    }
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

fn fallback_to_source(source: &Path, reason: &str) {
    warn(&format!("{reason}; using original wallpaper"));
    apply_wallpaper(source);
}

fn ensure_lutgen_wallpaper(
    source: &Path,
    colors: &ColorScheme,
    state: &ThemeState,
) -> Option<PathBuf> {
    let filtered = match filtered_wallpaper_path(colors, state) {
        Ok(path) => path,
        Err(error) => {
            warn(&format!(
                "unexpected error while preparing filtered wallpaper: {error}"
            ));
            return None;
        }
    };
    if filtered.is_file() {
        return Some(filtered);
    }

    if find_command("lutgen").is_none() {
        warn("filter_wallpaper is enabled but 'lutgen' is not installed");
        return None;
    }

    let parent = filtered.parent().expect("filtered wallpaper parent");
    if let Err(error) = fs::create_dir_all(parent) {
        warn(&format!(
            "could not create wallpaper filter cache at {}: {error}",
            parent.display()
        ));
        return None;
    }

    let temp_filtered = match prepare_temp_path(&filtered, "lutgen") {
        Ok(path) => path,
        Err(error) => {
            warn(&format!("could not prepare temporary lutgen file: {error}"));
            return None;
        }
    };

    let mut lutgen = vec![
        "lutgen".to_owned(),
        "apply".to_owned(),
        "--cache".to_owned(),
        "--output".to_owned(),
        temp_filtered.display().to_string(),
        source.display().to_string(),
        "--".to_owned(),
    ];
    lutgen.extend(colors.palette.iter().cloned());
    if let Err(error) =
        cmd::run(&lutgen).and_then(|()| fs::rename(&temp_filtered, &filtered).map_err(Into::into))
    {
        let _ = fs::remove_file(&temp_filtered);
        warn(&format!(
            "could not generate filtered wallpaper with lutgen: {error}"
        ));
        return None;
    }

    Some(filtered)
}

fn generate_dithered_wallpaper(
    input: &Path,
    output: &Path,
    state: &ThemeState,
    colors: Option<&ColorScheme>,
) -> crate::Result<()> {
    let decoded = ImageReader::open(input)?.decode()?;
    let dithered = dither::apply_dither(&decoded, state.dither_wallpaper, colors);
    let image = DynamicImage::ImageRgb8(dithered);
    write_png(output, |out| {
        let encoder = PngEncoder::new_with_quality(out, CompressionType::Fast, PngFilterType::Sub);
        image.write_with_encoder(encoder)
    })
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

    if !wallpaper_needs_processing(state) {
        apply_wallpaper(&source);
        return Ok(());
    }

    let target_path = match processed_wallpaper_path(colors, state) {
        Ok(path) => path,
        Err(error) => {
            fallback_to_source(
                &source,
                &format!("unexpected error while preparing wallpaper: {error}"),
            );
            return Ok(());
        }
    };

    if !target_path.is_file() {
        if state.filter_wallpaper && !state.dither_wallpaper.is_enabled() {
            if ensure_lutgen_wallpaper(&source, colors, state).is_none() {
                warn("using original wallpaper");
                apply_wallpaper(&source);
                return Ok(());
            }
        } else {
            let (input_path, scheme_for_dither) = if state.filter_wallpaper {
                match ensure_lutgen_wallpaper(&source, colors, state) {
                    Some(tinted_path) => (tinted_path, Some(colors)),
                    None => {
                        warn("dithering original wallpaper without tint");
                        (source.clone(), None)
                    }
                }
            } else {
                (source.clone(), None)
            };

            if let Err(error) =
                generate_dithered_wallpaper(&input_path, &target_path, state, scheme_for_dither)
            {
                fallback_to_source(
                    &source,
                    &format!("could not generate dithered wallpaper: {error}"),
                );
                return Ok(());
            }
        }
    }

    apply_wallpaper(&target_path);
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

    #[test]
    fn processed_wallpaper_path_distinguishes_all_filter_and_dither_modes() -> crate::Result<()> {
        let _lock = env_lock();
        let dir = TempDir::new("desktopctl-wallpaper-cache-keys")?;
        let cache = dir.path().join("cache");
        let _cache = ScopedEnvVar::set("XDG_CACHE_HOME", cache.as_os_str());

        let source = dir.path().join("wall.png");
        RgbImage::from_pixel(4, 4, Rgb([10, 20, 30])).save(&source)?;

        let colors = load_repo_colors("gruvbox-dark");
        let mut base = dummy_state();
        base.wallpaper = source.display().to_string();
        base.color_scheme = "gruvbox-dark".to_owned();

        let mut off = base.clone();
        off.filter_wallpaper = false;
        off.dither_wallpaper = WallpaperDither::Off;
        assert_eq!(selected_wallpaper_path(&colors, &off)?, source);

        let combos = [
            (true, WallpaperDither::Off),
            (false, WallpaperDither::Bayer),
            (true, WallpaperDither::Bayer),
            (false, WallpaperDither::Halftone),
            (true, WallpaperDither::Halftone),
        ];

        let mut paths = HashSet::new();
        for (filter, dither) in combos {
            let mut state = base.clone();
            state.filter_wallpaper = filter;
            state.dither_wallpaper = dither;
            let path = processed_wallpaper_path(&colors, &state)?;
            assert!(
                paths.insert(path.clone()),
                "duplicate cache path for filter={filter} dither={dither:?}: {}",
                path.display()
            );
        }

        Ok(())
    }
}
