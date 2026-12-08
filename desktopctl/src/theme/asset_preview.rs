use super::{file_fingerprint, wallpaper_browser::sanitize_stem, write_png};
use crate::paths;
use image::{ImageFormat, Rgba, RgbaImage};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

const XCURSOR_MAGIC: &[u8; 4] = b"Xcur";
const XCURSOR_IMAGE_TYPE: u32 = 0xfffd_0002;
const CURSOR_TARGET_SIZE: u32 = 48;
const MAX_CURSOR_DIM: u32 = 512;
const MAX_INHERIT_DEPTH: usize = 4;

const CURSOR_ROLES: &[(&str, &[&str])] = &[
    ("default", &["default", "left_ptr", "arrow"]),
    ("pointer", &["pointer", "hand2", "hand1", "pointing_hand"]),
    ("text", &["text", "xterm", "ibeam"]),
    (
        "move",
        &["grab", "move", "fleur", "crosshair", "all-scroll"],
    ),
];

const ICON_SLOTS: &[&[&str]] = &[
    &["folder", "inode-directory", "system-file-manager"],
    &["utilities-terminal", "Alacritty", "terminal"],
    &["web-browser", "internet-web-browser", "firefox", "chromium"],
    &[
        "accessories-text-editor",
        "org.gnome.TextEditor",
        "text-x-generic",
    ],
    &[
        "preferences-system",
        "preferences-desktop",
        "system-settings",
    ],
];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct CursorPreview {
    pub(crate) role: String,
    pub(crate) path: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct CursorThemeEntry {
    pub(crate) name: String,
    pub(crate) previews: Vec<CursorPreview>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct IconThemeEntry {
    pub(crate) name: String,
    pub(crate) previews: Vec<String>,
}

pub(crate) fn list_cursors() -> crate::Result<Vec<CursorThemeEntry>> {
    list_cursors_in(&icon_search_dirs())
}

pub(crate) fn list_icons() -> crate::Result<Vec<IconThemeEntry>> {
    list_icons_in(&icon_search_dirs())
}

fn icon_search_dirs() -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = paths::xdg_data_dirs()
        .into_iter()
        .map(|dir| dir.join("icons"))
        .collect();
    if let Ok(home) = paths::home_dir() {
        candidates.insert(1.min(candidates.len()), home.join(".icons"));
    }

    let mut seen = HashSet::new();
    candidates
        .into_iter()
        .filter(|dir| {
            let Ok(canonical) = fs::canonicalize(dir) else {
                return false;
            };
            canonical.is_dir() && seen.insert(canonical)
        })
        .collect()
}

fn list_cursors_in(search_dirs: &[PathBuf]) -> crate::Result<Vec<CursorThemeEntry>> {
    let mut theme_dirs: BTreeMap<String, PathBuf> = BTreeMap::new();
    for base in search_dirs {
        let Ok(entries) = fs::read_dir(base) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(OsStr::to_str) else {
                continue;
            };
            if name == "default" || theme_dirs.contains_key(name) {
                continue;
            }
            let cursors_dir = path.join("cursors");
            if cursors_dir.is_dir() {
                theme_dirs.insert(name.to_owned(), cursors_dir);
            }
        }
    }

    let cache_dir = cursor_cache_dir()?;
    let mut results = Vec::with_capacity(theme_dirs.len());
    for (name, cursors_dir) in theme_dirs {
        let mut previews = Vec::new();
        for &(role, candidates) in CURSOR_ROLES {
            if let Some(cursor_path) = first_existing_file(&cursors_dir, candidates)
                && let Ok(cached_png) = ensure_cursor_preview(&cache_dir, &name, role, &cursor_path)
            {
                previews.push(CursorPreview {
                    role: role.to_owned(),
                    path: cached_png.to_string_lossy().into_owned(),
                });
            }
        }
        results.push(CursorThemeEntry { name, previews });
    }

    Ok(results)
}

fn first_existing_file(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    for candidate in names {
        let path = dir.join(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn cursor_cache_dir() -> crate::Result<PathBuf> {
    Ok(paths::xdg_cache_home()?.join("desktopctl/cursor-previews"))
}

fn ensure_cursor_preview(
    cache_dir: &Path,
    theme: &str,
    role: &str,
    source: &Path,
) -> crate::Result<PathBuf> {
    let fingerprint = file_fingerprint(source, true, &CURSOR_TARGET_SIZE.to_string())?;
    let out_path = cache_dir.join(format!(
        "{}-{fingerprint}-{role}.png",
        sanitize_stem(theme)
    ));
    if out_path.is_file() {
        return Ok(out_path);
    }

    let resolved = fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
    let bytes = fs::read(&resolved)?;
    let image = decode_xcursor_best_frame(&bytes, CURSOR_TARGET_SIZE)
        .ok_or_else(|| crate::invalid_data(format!("invalid Xcursor file: {}", source.display())))?;
    write_png(&out_path, |out| image.write_to(out, ImageFormat::Png))?;
    Ok(out_path)
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

pub(crate) fn decode_xcursor_best_frame(bytes: &[u8], target_size: u32) -> Option<RgbaImage> {
    if bytes.get(0..4)? != XCURSOR_MAGIC {
        return None;
    }
    let header_size = read_u32_le(bytes, 4)? as usize;
    let _version = read_u32_le(bytes, 8)?;
    let ntoc = read_u32_le(bytes, 12)? as usize;

    let toc_end = header_size.checked_add(ntoc.checked_mul(12)?)?;
    if header_size < 16 || toc_end > bytes.len() {
        return None;
    }

    let mut images = Vec::new();
    for index in 0..ntoc {
        let entry_offset = header_size + index * 12;
        let chunk_type = read_u32_le(bytes, entry_offset)?;
        let subtype = read_u32_le(bytes, entry_offset + 4)?;
        let position = read_u32_le(bytes, entry_offset + 8)? as usize;
        if chunk_type == XCURSOR_IMAGE_TYPE {
            images.push((subtype, position));
        }
    }

    if images.is_empty() {
        return None;
    }

    // Prefer the smallest nominal size >= target_size; otherwise fall back to largest available.
    let chosen = images
        .iter()
        .copied()
        .filter(|(size, _)| *size >= target_size)
        .min_by_key(|(size, _)| *size)
        .or_else(|| images.iter().copied().max_by_key(|(size, _)| *size))?;

    let pos = chosen.1;
    let chunk_header = read_u32_le(bytes, pos)? as usize;
    if chunk_header < 36 {
        return None;
    }
    let width = read_u32_le(bytes, pos + 16)?;
    let height = read_u32_le(bytes, pos + 20)?;
    if width == 0 || height == 0 || width > MAX_CURSOR_DIM || height > MAX_CURSOR_DIM {
        return None;
    }

    let pixel_count = (width as usize).checked_mul(height as usize)?;
    let pixel_start = pos.checked_add(chunk_header)?;
    let pixel_end = pixel_start.checked_add(pixel_count.checked_mul(4)?)?;
    let pixel_bytes = bytes.get(pixel_start..pixel_end)?;

    let mut image = RgbaImage::new(width, height);
    for (idx, pixel) in image.pixels_mut().enumerate() {
        let raw = read_u32_le(pixel_bytes, idx * 4)?;
        let a = (raw >> 24) & 0xff;
        let r = (raw >> 16) & 0xff;
        let g = (raw >> 8) & 0xff;
        let b = raw & 0xff;
        *pixel = if a == 0 {
            Rgba([0, 0, 0, 0])
        } else if a == 255 {
            Rgba([r as u8, g as u8, b as u8, 255])
        } else {
            let unpremul = |c: u32| ((c * 255 + a / 2) / a).min(255) as u8;
            Rgba([unpremul(r), unpremul(g), unpremul(b), a as u8])
        };
    }

    Some(image)
}

#[derive(Debug, Clone)]
struct ParsedIconTheme {
    roots: Vec<PathBuf>,
    inherits: Vec<String>,
    directories: Vec<String>,
}

fn list_icons_in(search_dirs: &[PathBuf]) -> crate::Result<Vec<IconThemeEntry>> {
    let mut themes: BTreeMap<String, ParsedIconTheme> = BTreeMap::new();

    for base in search_dirs {
        let Ok(entries) = fs::read_dir(base) else {
            continue;
        };
        for entry in entries.flatten() {
            let root = entry.path();
            if !root.is_dir() {
                continue;
            }
            let Some(name) = root.file_name().and_then(OsStr::to_str) else {
                continue;
            };
            if name == "default" {
                continue;
            }
            let index_path = root.join("index.theme");
            if !index_path.is_file() {
                continue;
            }
            let Ok(text) = fs::read_to_string(&index_path) else {
                continue;
            };
            let (inherits, directories) = parse_icon_index(&text);
            let entry = themes
                .entry(name.to_owned())
                .or_insert_with(|| ParsedIconTheme {
                    roots: Vec::new(),
                    inherits: Vec::new(),
                    directories: Vec::new(),
                });
            entry.roots.push(root);
            if entry.inherits.is_empty() {
                entry.inherits = inherits;
            }
            for dir in directories {
                if !entry.directories.contains(&dir) {
                    entry.directories.push(dir);
                }
            }
        }
    }

    let ranked_dirs: HashMap<String, (Vec<PathBuf>, Vec<PathBuf>)> = themes
        .iter()
        .map(|(name, info)| (name.clone(), rank_theme_directories(info)))
        .collect();

    let mut dir_entries_cache: HashMap<PathBuf, Option<HashSet<String>>> = HashMap::new();
    let mut slot_cache: HashMap<(String, usize, bool), Option<PathBuf>> = HashMap::new();
    let mut results = Vec::with_capacity(themes.len());
    for name in themes.keys() {
        let mut previews = Vec::new();
        for (slot_idx, candidates) in ICON_SLOTS.iter().enumerate() {
            if let Some(path) = resolve_icon_slot(
                name,
                slot_idx,
                candidates,
                &themes,
                &ranked_dirs,
                &mut dir_entries_cache,
                &mut slot_cache,
            ) {
                previews.push(path.to_string_lossy().into_owned());
            }
        }
        results.push(IconThemeEntry {
            name: name.clone(),
            previews,
        });
    }

    Ok(results)
}

fn parse_icon_index(contents: &str) -> (Vec<String>, Vec<String>) {
    let mut in_section = false;
    let mut inherits = Vec::new();
    let mut directories = Vec::new();

    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_section = trimmed == "[Icon Theme]";
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if key == "Inherits" {
            inherits = value
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect();
        } else if key == "Directories" {
            directories = value
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect();
        }
    }

    (inherits, directories)
}

fn dir_priority(rel: &str) -> (u8, i32) {
    let lower = rel.to_ascii_lowercase();
    let symbolic = lower.contains("symbolic");
    let context_rank = if lower.contains("apps") || lower.contains("places") {
        0
    } else if lower.contains("categories") || lower.contains("mimetypes") {
        1
    } else if lower.contains("devices") || lower.contains("status") {
        2
    } else {
        3
    };

    let size_rank = if lower.contains("scalable") {
        0
    } else if lower.contains("64") {
        1
    } else if lower.contains("48") {
        2
    } else if lower.contains("32") {
        3
    } else if lower.contains("128") {
        4
    } else if lower.contains("24") || lower.contains("22") {
        5
    } else if lower.contains("16") {
        6
    } else {
        7
    };

    (u8::from(symbolic), context_rank * 10 + size_rank)
}

fn rank_theme_directories(info: &ParsedIconTheme) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut candidates: Vec<(String, PathBuf)> = Vec::new();
    let mut seen = HashSet::new();

    for rel in &info.directories {
        for root in &info.roots {
            let full = root.join(rel);
            if seen.insert(full.clone()) {
                candidates.push((rel.clone(), full));
            }
        }
    }

    // Fallback scan for themes with sparse Directories= declarations.
    if candidates.is_empty() {
        for rel in [
            "scalable/places",
            "scalable/apps",
            "scalable/categories",
            "places/scalable",
            "apps/scalable",
            "64x64/places",
            "64x64/apps",
            "48x48/places",
            "48x48/apps",
            "32x32/places",
            "32x32/apps",
        ] {
            for root in &info.roots {
                let full = root.join(rel);
                if seen.insert(full.clone()) {
                    candidates.push((rel.to_owned(), full));
                }
            }
        }
    }

    candidates.sort_by_key(|(rel, _)| dir_priority(rel));

    let mut color_dirs = Vec::new();
    let mut symbolic_dirs = Vec::new();
    for (rel, path) in candidates {
        if rel.to_ascii_lowercase().contains("symbolic") {
            symbolic_dirs.push(path);
        } else {
            color_dirs.push(path);
        }
    }

    (color_dirs, symbolic_dirs)
}

fn dir_entries<'a>(
    dir: &Path,
    cache: &'a mut HashMap<PathBuf, Option<HashSet<String>>>,
) -> Option<&'a HashSet<String>> {
    if !cache.contains_key(dir) {
        let listing = fs::read_dir(dir).ok().map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
                .collect()
        });
        cache.insert(dir.to_path_buf(), listing);
    }
    cache.get(dir).and_then(Option::as_ref)
}

fn find_icon_in_dirs(
    dirs: &[PathBuf],
    names: &[&str],
    allow_symbolic_file: bool,
    dir_entries_cache: &mut HashMap<PathBuf, Option<HashSet<String>>>,
) -> Option<PathBuf> {
    for &name in names {
        let mut exts: Vec<String> = vec![format!("{name}.svg"), format!("{name}.png")];
        if allow_symbolic_file {
            exts.push(format!("{name}-symbolic.svg"));
            exts.push(format!("{name}-symbolic.png"));
        }
        for dir in dirs {
            let Some(entries) = dir_entries(dir, dir_entries_cache) else {
                continue;
            };
            for file_name in &exts {
                if entries.contains(file_name) {
                    let candidate = dir.join(file_name);
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }
    None
}

fn resolve_icon_slot(
    start_theme: &str,
    slot_idx: usize,
    names: &[&str],
    themes: &BTreeMap<String, ParsedIconTheme>,
    ranked_dirs: &HashMap<String, (Vec<PathBuf>, Vec<PathBuf>)>,
    dir_entries_cache: &mut HashMap<PathBuf, Option<HashSet<String>>>,
    slot_cache: &mut HashMap<(String, usize, bool), Option<PathBuf>>,
) -> Option<PathBuf> {
    // First pass: full-color icons along the theme + Inherits chain.
    if let Some(found) = walk_theme_chain(
        start_theme,
        slot_idx,
        names,
        themes,
        ranked_dirs,
        false,
        dir_entries_cache,
        slot_cache,
    ) {
        return Some(found);
    }
    // Second pass: symbolic fallback only when no full-color icon exists anywhere in the chain.
    walk_theme_chain(
        start_theme,
        slot_idx,
        names,
        themes,
        ranked_dirs,
        true,
        dir_entries_cache,
        slot_cache,
    )
}

#[allow(clippy::too_many_arguments)]
fn walk_theme_chain(
    start_theme: &str,
    slot_idx: usize,
    names: &[&str],
    themes: &BTreeMap<String, ParsedIconTheme>,
    ranked_dirs: &HashMap<String, (Vec<PathBuf>, Vec<PathBuf>)>,
    allow_symbolic: bool,
    dir_entries_cache: &mut HashMap<PathBuf, Option<HashSet<String>>>,
    slot_cache: &mut HashMap<(String, usize, bool), Option<PathBuf>>,
) -> Option<PathBuf> {
    let mut visited = HashSet::new();
    let mut queue = vec![(start_theme.to_owned(), 0usize)];
    let mut idx = 0;

    while idx < queue.len() {
        let (theme_name, depth) = queue[idx].clone();
        idx += 1;

        if !visited.insert(theme_name.clone()) {
            continue;
        }

        let cache_key = (theme_name.clone(), slot_idx, allow_symbolic);
        let found = if let Some(cached) = slot_cache.get(&cache_key) {
            cached.clone()
        } else {
            let computed = ranked_dirs.get(&theme_name).and_then(|(color_dirs, symbolic_dirs)| {
                find_icon_in_dirs(color_dirs, names, allow_symbolic, dir_entries_cache).or_else(|| {
                    if allow_symbolic {
                        find_icon_in_dirs(symbolic_dirs, names, true, dir_entries_cache)
                    } else {
                        None
                    }
                })
            });
            slot_cache.insert(cache_key, computed.clone());
            computed
        };
        if found.is_some() {
            return found;
        }

        if depth < MAX_INHERIT_DEPTH
            && let Some(info) = themes.get(&theme_name)
        {
            for parent in &info.inherits {
                if !visited.contains(parent) {
                    queue.push((parent.clone(), depth + 1));
                }
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{ScopedEnvVar, TempDir, env_lock};

    fn push_u32(out: &mut Vec<u8>, value: u32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn build_xcursor(chunks: &[(u32, u32, u32, &[u32])]) -> Vec<u8> {
        let header_size = 16u32;
        let toc_size = (chunks.len() * 12) as u32;
        let mut positions = Vec::with_capacity(chunks.len());
        let mut cursor = header_size + toc_size;
        for (_, w, h, _) in chunks {
            positions.push(cursor);
            cursor += 36 + w * h * 4;
        }

        let mut bytes = Vec::with_capacity(cursor as usize);
        bytes.extend_from_slice(XCURSOR_MAGIC);
        push_u32(&mut bytes, header_size);
        push_u32(&mut bytes, 0x0001_0000);
        push_u32(&mut bytes, chunks.len() as u32);

        for (idx, (nominal, _, _, _)) in chunks.iter().enumerate() {
            push_u32(&mut bytes, XCURSOR_IMAGE_TYPE);
            push_u32(&mut bytes, *nominal);
            push_u32(&mut bytes, positions[idx]);
        }

        for (nominal, width, height, pixels) in chunks {
            push_u32(&mut bytes, 36);
            push_u32(&mut bytes, XCURSOR_IMAGE_TYPE);
            push_u32(&mut bytes, *nominal);
            push_u32(&mut bytes, 1);
            push_u32(&mut bytes, *width);
            push_u32(&mut bytes, *height);
            push_u32(&mut bytes, 0);
            push_u32(&mut bytes, 0);
            push_u32(&mut bytes, 0);
            for px in *pixels {
                push_u32(&mut bytes, *px);
            }
        }

        bytes
    }

    #[test]
    fn xcursor_decoder_picks_target_size_and_unpremultiplies_alpha() {
        // 24px chunk (blue) vs 48px chunk (semi-transparent premultiplied red: A=128, R=64 => ~128).
        let small_px = [0xff00_00ffu32];
        let large_px = [0x8040_0000u32, 0x0000_0000u32, 0xff10_2030u32, 0xffff_ffffu32];
        let data = build_xcursor(&[(24, 1, 1, &small_px), (48, 2, 2, &large_px)]);

        let image = decode_xcursor_best_frame(&data, 48).expect("valid Xcursor should decode");
        assert_eq!(image.dimensions(), (2, 2));
        let p0 = image.get_pixel(0, 0).0;
        assert_eq!(p0[3], 128);
        assert!(p0[0] >= 127 && p0[0] <= 128, "unexpected red {p0:?}");
        assert_eq!(p0[1], 0);
        assert_eq!(p0[2], 0);
        assert_eq!(image.get_pixel(1, 0).0, [0, 0, 0, 0]);
        assert_eq!(image.get_pixel(0, 1).0, [0x10, 0x20, 0x30, 0xff]);
    }

    #[test]
    fn xcursor_decoder_rejects_invalid_and_truncated_inputs() {
        assert!(decode_xcursor_best_frame(b"notxcur", 48).is_none());
        assert!(decode_xcursor_best_frame(b"Xcur\x10\x00\x00\x00", 48).is_none());
    }

    #[test]
    fn list_cursors_and_icons_discover_themes_and_inherits() -> crate::Result<()> {
        let _lock = env_lock();
        let cache = TempDir::new("desktopctl-asset-cache")?;
        let _cache_env = ScopedEnvVar::set("XDG_CACHE_HOME", cache.path());
        let icons_dir = TempDir::new("desktopctl-icons-dir")?;

        // Cursor theme with symlinked default -> left_ptr
        let cursor_root = icons_dir.path().join("SampleCursor/cursors");
        fs::create_dir_all(&cursor_root)?;
        let xcur = build_xcursor(&[(48, 1, 1, &[0xffff_ffffu32])]);
        fs::write(cursor_root.join("left_ptr"), &xcur)?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(cursor_root.join("left_ptr"), cursor_root.join("default"))?;

        let cursors = list_cursors_in(&[icons_dir.path().to_path_buf()])?;
        assert_eq!(cursors.len(), 1);
        assert_eq!(cursors[0].name, "SampleCursor");
        assert_eq!(cursors[0].previews.len(), 1);
        assert_eq!(cursors[0].previews[0].role, "default");
        assert!(Path::new(&cursors[0].previews[0].path).is_file());

        // Parent + Child icon themes, skipping symbolic over full-color.
        let parent = icons_dir.path().join("BaseTheme");
        fs::create_dir_all(parent.join("scalable/apps"))?;
        fs::write(
            parent.join("index.theme"),
            "[Icon Theme]\nName=BaseTheme\nDirectories=scalable/apps\n",
        )?;
        fs::write(parent.join("scalable/apps/utilities-terminal.svg"), "<svg/>")?;

        let child = icons_dir.path().join("ChildTheme");
        fs::create_dir_all(child.join("symbolic/places"))?;
        fs::create_dir_all(child.join("48x48/places"))?;
        fs::write(
            child.join("index.theme"),
            "[Icon Theme]\nName=ChildTheme\nInherits=BaseTheme\nDirectories=symbolic/places,48x48/places\n",
        )?;
        fs::write(child.join("symbolic/places/folder-symbolic.svg"), "<svg/>")?;
        fs::write(child.join("48x48/places/folder.png"), "png")?;

        let icons = list_icons_in(&[icons_dir.path().to_path_buf()])?;
        let child_entry = icons
            .iter()
            .find(|item| item.name == "ChildTheme")
            .expect("ChildTheme should be discovered");
        assert_eq!(child_entry.previews.len(), 2);
        assert!(child_entry.previews[0].ends_with("48x48/places/folder.png"));
        assert!(child_entry.previews[1].ends_with("scalable/apps/utilities-terminal.svg"));

        Ok(())
    }
}
