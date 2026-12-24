use crate::theme::{
    color::{linear_to_srgb, parse_hex, rgb_to_oklab, srgb_to_linear},
    schema::{ColorScheme, WallpaperDither},
};
use image::{DynamicImage, RgbImage};
use std::{sync::Mutex, thread};

const BAYER_8X8: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

struct PaletteEntry {
    rgb: [u8; 3],
    lab: (f64, f64, f64),
}

pub fn apply_dither(
    image: &DynamicImage,
    mode: WallpaperDither,
    colors: Option<&ColorScheme>,
) -> RgbImage {
    let rgb = image.to_rgb8();
    match mode {
        WallpaperDither::Off => rgb,
        WallpaperDither::Bayer => apply_bayer(&rgb, colors),
        WallpaperDither::Halftone => apply_halftone(&rgb, colors),
    }
}

fn scheme_palette(scheme: &ColorScheme) -> Vec<PaletteEntry> {
    let hexes = [
        &scheme.bg_dim,
        &scheme.bg,
        &scheme.bg1,
        &scheme.bg2,
        &scheme.bg3,
        &scheme.fg,
        &scheme.fg2,
        &scheme.fg3,
        &scheme.fg4,
        &scheme.comment,
        &scheme.accent,
        &scheme.red,
        &scheme.green,
        &scheme.yellow,
        &scheme.blue,
        &scheme.purple,
        &scheme.cyan,
        &scheme.orange,
        &scheme.red_bright,
        &scheme.green_bright,
        &scheme.yellow_bright,
        &scheme.blue_bright,
        &scheme.purple_bright,
        &scheme.cyan_bright,
        &scheme.orange_bright,
    ];

    let mut entries = Vec::with_capacity(hexes.len());
    for hex in hexes {
        let rgb = parse_hex(hex).expect("scheme colors are validated #rrggbb");
        if entries.iter().any(|entry: &PaletteEntry| entry.rgb == rgb) {
            continue;
        }
        entries.push(PaletteEntry {
            rgb,
            lab: rgb_to_oklab(rgb),
        });
    }
    entries
}

fn lab_dist_sq(a: (f64, f64, f64), b: (f64, f64, f64)) -> f64 {
    let dl = a.0 - b.0;
    let da = a.1 - b.1;
    let db = a.2 - b.2;
    dl * dl + da * da + db * db
}

fn pick_bayer_palette_rgb(
    cell_rgb: [f64; 3],
    palette: &[PaletteEntry],
    threshold: f64,
) -> [u8; 3] {
    let srgb = cell_rgb.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    let lab = rgb_to_oklab(srgb);

    let mut best_idx = 0usize;
    let mut best_dist = f64::INFINITY;
    let mut second_idx = 0usize;
    let mut second_dist = f64::INFINITY;

    for (idx, entry) in palette.iter().enumerate() {
        let d = lab_dist_sq(lab, entry.lab);
        if d < best_dist {
            second_idx = best_idx;
            second_dist = best_dist;
            best_idx = idx;
            best_dist = d;
        } else if d < second_dist {
            second_idx = idx;
            second_dist = d;
        }
    }

    let (idx_a, idx_b) = if best_idx <= second_idx {
        (best_idx, second_idx)
    } else {
        (second_idx, best_idx)
    };
    let a = &palette[idx_a];
    let b = &palette[idx_b];

    let ab = (b.lab.0 - a.lab.0, b.lab.1 - a.lab.1, b.lab.2 - a.lab.2);
    let len_sq = ab.0 * ab.0 + ab.1 * ab.1 + ab.2 * ab.2;
    let alpha = if len_sq == 0.0 {
        0.0
    } else {
        let ac = (lab.0 - a.lab.0, lab.1 - a.lab.1, lab.2 - a.lab.2);
        ((ac.0 * ab.0 + ac.1 * ab.1 + ac.2 * ab.2) / len_sq).clamp(0.0, 1.0)
    };

    if alpha > threshold { b.rgb } else { a.rgb }
}

/// Paints each band of `cell` pixel rows with `paint(cell_row, band)`, on every core.
fn paint_bands(out: &mut RgbImage, cell: u32, paint: impl Fn(u32, &mut Band) + Sync) {
    let width = out.width() as usize;
    let bands = Mutex::new((0..).zip(out.chunks_mut(width * 3 * cell as usize)));
    let next = || bands.lock().ok()?.next();
    let workers = thread::available_parallelism().map_or(1, usize::from);
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some((row, pixels)) = next() {
                    let top = (row * cell) as usize;
                    paint(row, &mut Band { pixels, width, top });
                }
            });
        }
    });
}

struct Band<'a> {
    pixels: &'a mut [u8],
    width: usize,
    top: usize,
}

impl Band<'_> {
    fn put(&mut self, x: u32, y: u32, rgb: [u8; 3]) {
        let offset = ((y as usize - self.top) * self.width + x as usize) * 3;
        self.pixels[offset..offset + 3].copy_from_slice(&rgb);
    }
}

fn apply_bayer(src: &RgbImage, colors: Option<&ColorScheme>) -> RgbImage {
    let (width, height) = src.dimensions();
    let mut out = RgbImage::new(width, height);
    if width == 0 || height == 0 {
        return out;
    }

    let cell = (width / 480).max(1);
    let palette = colors.map(scheme_palette);
    let cells_x = width.div_ceil(cell);

    paint_bands(&mut out, cell, |cy, band| {
        let y0 = cy * cell;
        let y1 = (y0 + cell).min(height);
        for cx in 0..cells_x {
            let x0 = cx * cell;
            let x1 = (x0 + cell).min(width);
            let mut sum = [0.0f64; 3];
            let mut count = 0u64;

            for y in y0..y1 {
                for x in x0..x1 {
                    let p = src.get_pixel(x, y).0;
                    sum[0] += p[0] as f64 / 255.0;
                    sum[1] += p[1] as f64 / 255.0;
                    sum[2] += p[2] as f64 / 255.0;
                    count += 1;
                }
            }

            let inv = 1.0 / count as f64;
            let mean = [sum[0] * inv, sum[1] * inv, sum[2] * inv];
            let threshold = (BAYER_8X8[(cy & 7) as usize][(cx & 7) as usize] as f64 + 0.5) / 64.0;

            let chosen = match palette.as_deref() {
                Some(entries) => pick_bayer_palette_rgb(mean, entries, threshold),
                None => {
                    let t = threshold - 0.5;
                    mean.map(|c| ((c * 3.0 + t).clamp(0.0, 3.0).round() / 3.0 * 255.0).round() as u8)
                }
            };

            for y in y0..y1 {
                for x in x0..x1 {
                    band.put(x, y, chosen);
                }
            }
        }
    });

    out
}

fn apply_halftone(src: &RgbImage, colors: Option<&ColorScheme>) -> RgbImage {
    let (width, height) = src.dimensions();
    let mut out = RgbImage::new(width, height);
    if width == 0 || height == 0 {
        return out;
    }

    let pitch = if width < 8 {
        width.max(1)
    } else {
        (width / 220).max(4)
    };
    let (bg_rgb, inverted) = match colors {
        None => ([11, 12, 16], false),
        Some(scheme) if scheme.is_light() => (
            parse_hex(&scheme.bg).expect("scheme colors are validated #rrggbb"),
            true,
        ),
        Some(scheme) => (
            parse_hex(&scheme.bg_dim).expect("scheme colors are validated #rrggbb"),
            false,
        ),
    };

    let bg_lin = bg_rgb.map(srgb_to_linear);
    let max_r = 0.49 * pitch as f64;
    let cells_x = width.div_ceil(pitch);

    paint_bands(&mut out, pitch, |cy, band| {
        let y0 = cy * pitch;
        let y1 = (y0 + pitch).min(height);
        let center_y = (cy as f64 + 0.5) * pitch as f64;

        for cx in 0..cells_x {
            let x0 = cx * pitch;
            let x1 = (x0 + pitch).min(width);
            let center_x = (cx as f64 + 0.5) * pitch as f64;

            let mut sum_lin = [0.0f64; 3];
            let mut count = 0u64;
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = src.get_pixel(x, y).0;
                    sum_lin[0] += srgb_to_linear(p[0]);
                    sum_lin[1] += srgb_to_linear(p[1]);
                    sum_lin[2] += srgb_to_linear(p[2]);
                    count += 1;
                }
            }

            let inv = 1.0 / count as f64;
            let avg_lin = [sum_lin[0] * inv, sum_lin[1] * inv, sum_lin[2] * inv];
            let lum = (0.2126 * avg_lin[0] + 0.7152 * avg_lin[1] + 0.0722 * avg_lin[2])
                .clamp(0.0, 1.0);

            let (r, dot_lin) = if inverted {
                let darkness = (1.0 - lum).clamp(0.0, 1.0);
                (
                    max_r * darkness.sqrt(),
                    avg_lin.map(|c| (c * 0.85).clamp(0.0, 1.0)),
                )
            } else {
                let scale = if lum > 1e-4 {
                    1.0 / lum.powf(0.55).max(0.20)
                } else {
                    1.0
                };
                (
                    max_r * lum.sqrt(),
                    avg_lin.map(|c| (c * scale).clamp(0.0, 1.0)),
                )
            };

            let blend = |coverage: f64| {
                std::array::from_fn(|channel| {
                    let bg = bg_lin[channel];
                    linear_to_srgb(bg + (dot_lin[channel] - bg) * coverage)
                })
            };
            let dot = blend(1.0);
            for y in y0..y1 {
                let dy = (y as f64 + 0.5) - center_y;
                for x in x0..x1 {
                    let dx = (x as f64 + 0.5) - center_x;
                    let coverage = r - (dx * dx + dy * dy).sqrt() + 0.5;
                    let pixel = if coverage >= 1.0 {
                        dot
                    } else if coverage > 0.0 {
                        blend(coverage)
                    } else {
                        bg_rgb
                    };
                    band.put(x, y, pixel);
                }
            }
        }
    });

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    use crate::theme::targets::testsupport::load_repo_colors;
    use std::collections::HashSet;

    fn solid_image(width: u32, height: u32, rgb: [u8; 3]) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_pixel(width, height, Rgb(rgb)))
    }

    fn gradient_image(width: u32, height: u32) -> DynamicImage {
        let img = RgbImage::from_fn(width, height, |x, y| {
            let r = ((x * 255) / width.max(1)) as u8;
            let g = ((y * 255) / height.max(1)) as u8;
            let b = (((x + y) * 127) / (width + height).max(1)) as u8;
            Rgb([r, g, b])
        });
        DynamicImage::ImageRgb8(img)
    }

    #[test]
    fn bayer_untinted_preserves_dimensions_extremes_and_produces_pattern() {
        let black = apply_dither(&solid_image(16, 16, [0, 0, 0]), WallpaperDither::Bayer, None);
        assert_eq!(black.dimensions(), (16, 16));
        assert!(black.pixels().all(|p| p.0 == [0, 0, 0]));

        let white = apply_dither(
            &solid_image(16, 16, [255, 255, 255]),
            WallpaperDither::Bayer,
            None,
        );
        assert_eq!(white.dimensions(), (16, 16));
        assert!(white.pixels().all(|p| p.0 == [255, 255, 255]));

        let grad = apply_dither(&gradient_image(64, 64), WallpaperDither::Bayer, None);
        assert_eq!(grad.dimensions(), (64, 64));
        let unique: HashSet<[u8; 3]> = grad.pixels().map(|p| p.0).collect();
        assert!(unique.len() > 2, "expected multi-valued bayer output");
        for rgb in unique {
            for ch in rgb {
                assert!(
                    matches!(ch, 0 | 85 | 170 | 255),
                    "unexpected quantized channel {ch}"
                );
            }
        }
    }

    #[test]
    fn bayer_tinted_uses_only_scheme_palette_colors() {
        let grad = gradient_image(64, 64);
        for scheme_name in ["gruvbox-dark", "nord-light"] {
            let scheme = load_repo_colors(scheme_name);
            let allowed: HashSet<[u8; 3]> = scheme_palette(&scheme)
                .into_iter()
                .map(|entry| entry.rgb)
                .collect();
            let dithered = apply_dither(&grad, WallpaperDither::Bayer, Some(&scheme));
            assert_eq!(dithered.dimensions(), (64, 64));
            let used: HashSet<[u8; 3]> = dithered.pixels().map(|p| p.0).collect();
            assert!(used.len() > 1, "{scheme_name}: expected multiple palette colors");
            for rgb in used {
                assert!(
                    allowed.contains(&rgb),
                    "{scheme_name}: unexpected pixel {rgb:?} outside scheme palette"
                );
            }
        }
    }

    #[test]
    fn halftone_renders_backgrounds_at_extremes_and_circles_on_midtones() {
        let untinted_black = apply_dither(
            &solid_image(24, 24, [0, 0, 0]),
            WallpaperDither::Halftone,
            None,
        );
        assert_eq!(untinted_black.dimensions(), (24, 24));
        assert!(untinted_black.pixels().all(|p| p.0 == [11, 12, 16]));

        let dark_scheme = load_repo_colors("gruvbox-dark");
        let dark_bg = parse_hex(&dark_scheme.bg_dim).expect("bg_dim");
        let dark_black = apply_dither(
            &solid_image(24, 24, [0, 0, 0]),
            WallpaperDither::Halftone,
            Some(&dark_scheme),
        );
        assert!(dark_black.pixels().all(|p| p.0 == dark_bg));

        let light_scheme = load_repo_colors("nord-light");
        let light_bg = parse_hex(&light_scheme.bg).expect("bg");
        let light_white = apply_dither(
            &solid_image(24, 24, [255, 255, 255]),
            WallpaperDither::Halftone,
            Some(&light_scheme),
        );
        assert!(light_white.pixels().all(|p| p.0 == light_bg));

        // 1760px wide -> pitch = 8; a midtone should produce anti-aliased circles (>2 tones).
        let midtone = apply_dither(
            &solid_image(1760, 16, [128, 128, 128]),
            WallpaperDither::Halftone,
            None,
        );
        assert_eq!(midtone.dimensions(), (1760, 16));
        let unique: HashSet<[u8; 3]> = midtone.pixels().map(|p| p.0).collect();
        assert!(
            unique.len() > 2,
            "expected anti-aliased halftone circle tones, got {unique:?}"
        );
        assert!(unique.contains(&[11, 12, 16]), "corners should retain background");
    }
}
