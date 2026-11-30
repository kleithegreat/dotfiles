use serde_json::Value;
use std::{fs, process::Command};

/// JetBrains Mono's `sxHeight / unitsPerEm` (`550 / 1000`), used as the reference so
/// the default monospace family scales by `1.0`.
pub const REFERENCE_X_HEIGHT_RATIO: f64 = 0.55;

const MIN_SCALE: f64 = 0.75;
const MAX_SCALE: f64 = 1.5;

/// Escapes Fontconfig pattern delimiters so family names like `TX-02` are not
/// parsed as `<family>-<pointsize>`.
pub fn escape_fc_pattern(family: &str) -> String {
    let mut escaped = String::with_capacity(family.len());
    for ch in family.chars() {
        if matches!(ch, '\\' | '-' | ':' | ',') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

fn be_u16(data: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        data.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn be_i16(data: &[u8], offset: usize) -> Option<i16> {
    Some(i16::from_be_bytes(
        data.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn be_u32(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        data.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

/// Extracts `OS/2.sxHeight / head.unitsPerEm` from an SFNT (`.ttf`/`.otf`) or
/// TrueType collection (`.ttc`) byte slice.
pub fn x_height_ratio(data: &[u8]) -> Option<f64> {
    let sfnt_off = if data.get(0..4) == Some(b"ttcf") {
        let num_fonts = be_u32(data, 8)?;
        if num_fonts == 0 {
            return None;
        }
        usize::try_from(be_u32(data, 12)?).ok()?
    } else {
        0
    };

    let sfnt_tag = data.get(sfnt_off..sfnt_off + 4)?;
    if !matches!(sfnt_tag, b"\x00\x01\x00\x00" | b"true" | b"OTTO") {
        return None;
    }

    let num_tables = usize::from(be_u16(data, sfnt_off + 4)?);
    let mut head = None;
    let mut os2 = None;

    for index in 0..num_tables {
        let record = sfnt_off + 12 + index * 16;
        let tag = data.get(record..record + 4)?;
        let offset = usize::try_from(be_u32(data, record + 8)?).ok()?;
        let length = usize::try_from(be_u32(data, record + 12)?).ok()?;
        match tag {
            b"head" => head = Some((offset, length)),
            b"OS/2" => os2 = Some((offset, length)),
            _ => {}
        }
    }

    let (head_off, head_len) = head?;
    let (os2_off, os2_len) = os2?;
    if head_len < 20 || os2_len < 88 {
        return None;
    }

    let units_per_em = be_u16(data, head_off + 18)?;
    let os2_version = be_u16(data, os2_off)?;
    let sx_height = be_i16(data, os2_off + 86)?;
    if units_per_em == 0 || os2_version < 2 || sx_height <= 0 {
        return None;
    }

    Some(f64::from(sx_height) / f64::from(units_per_em))
}

pub fn scale_from_x_height_ratio(ratio: f64) -> f64 {
    if ratio.is_finite() && ratio > 0.0 {
        (REFERENCE_X_HEIGHT_RATIO / ratio).clamp(MIN_SCALE, MAX_SCALE)
    } else {
        1.0
    }
}

/// Computes the visual normalization multiplier for `family` from the font file
/// Fontconfig resolves for it; falls back to `1.0` if missing or unreadable.
pub fn mono_font_scale(family: &str) -> f64 {
    let trimmed = family.trim();
    if trimmed.is_empty() {
        return 1.0;
    }

    let Ok(output) = Command::new("fc-match")
        .args(["--format=%{family}\t%{file}", &escape_fc_pattern(trimmed)])
        .output()
    else {
        return 1.0;
    };
    if !output.status.success() {
        return 1.0;
    }

    let Ok(stdout) = std::str::from_utf8(&output.stdout) else {
        return 1.0;
    };
    let Some((matched_families, file_path)) = stdout.trim().split_once('\t') else {
        return 1.0;
    };
    if !matched_families
        .split(',')
        .any(|candidate| candidate.trim().eq_ignore_ascii_case(trimmed))
    {
        return 1.0;
    }

    let Ok(bytes) = fs::read(file_path.trim()) else {
        return 1.0;
    };
    x_height_ratio(&bytes).map_or(1.0, scale_from_x_height_ratio)
}

pub fn scale_font_size(base: i64, scale: f64) -> f64 {
    (((base as f64 * scale) * 10.0).round() / 10.0).max(1.0)
}

pub fn format_font_size(size: f64) -> String {
    if size.fract().abs() < 1e-9 {
        format!("{}", size.round() as i64)
    } else {
        format!("{size:.1}")
    }
}

pub fn json_font_size(size: f64) -> Value {
    if size.fract().abs() < 1e-9 {
        Value::from(size.round() as i64)
    } else {
        serde_json::json!(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_font(sfnt_tag: &[u8; 4], upm: u16, os2_version: u16, sx_height: i16) -> Vec<u8> {
        let head_off = 12 + 2 * 16;
        let head_len = 54usize;
        let os2_off = head_off + head_len;
        let os2_len = 96usize;
        let mut buf = vec![0u8; os2_off + os2_len];

        buf[0..4].copy_from_slice(sfnt_tag);
        buf[4..6].copy_from_slice(&2u16.to_be_bytes());

        // Table record 0: head
        let rec0 = 12;
        buf[rec0..rec0 + 4].copy_from_slice(b"head");
        buf[rec0 + 8..rec0 + 12].copy_from_slice(&(head_off as u32).to_be_bytes());
        buf[rec0 + 12..rec0 + 16].copy_from_slice(&(head_len as u32).to_be_bytes());

        // Table record 1: OS/2
        let rec1 = 12 + 16;
        buf[rec1..rec1 + 4].copy_from_slice(b"OS/2");
        buf[rec1 + 8..rec1 + 12].copy_from_slice(&(os2_off as u32).to_be_bytes());
        buf[rec1 + 12..rec1 + 16].copy_from_slice(&(os2_len as u32).to_be_bytes());

        buf[head_off + 18..head_off + 20].copy_from_slice(&upm.to_be_bytes());
        buf[os2_off..os2_off + 2].copy_from_slice(&os2_version.to_be_bytes());
        buf[os2_off + 86..os2_off + 88].copy_from_slice(&sx_height.to_be_bytes());
        buf
    }

    #[test]
    fn escape_fc_pattern_escapes_delimiters_and_keeps_spaces() {
        assert_eq!(escape_fc_pattern("TX-02"), r"TX\-02");
        assert_eq!(
            escape_fc_pattern(r"Foo:Bar,Baz\Qux"),
            r"Foo\:Bar\,Baz\\Qux"
        );
        assert_eq!(escape_fc_pattern("Comic Code Ligatures"), "Comic Code Ligatures");
    }

    #[test]
    fn x_height_ratio_parses_ttf_otf_and_ttc() {
        let otf = synthetic_font(b"OTTO", 1000, 3, 518);
        assert_eq!(x_height_ratio(&otf), Some(0.518));

        let ttf = synthetic_font(b"\x00\x01\x00\x00", 2048, 4, 945);
        assert_eq!(x_height_ratio(&ttf), Some(945.0 / 2048.0));

        // Wrap `otf` inside a minimal TTC container at offset 16.
        let shift = 16usize;
        let mut ttc = vec![0u8; shift + otf.len()];
        ttc[0..4].copy_from_slice(b"ttcf");
        ttc[8..12].copy_from_slice(&1u32.to_be_bytes());
        ttc[12..16].copy_from_slice(&(shift as u32).to_be_bytes());
        // Fix up the embedded SFNT table offsets after shifting by `shift`.
        ttc[shift..].copy_from_slice(&otf);
        let head_off = u32::from_be_bytes(ttc[shift + 20..shift + 24].try_into().unwrap()) + shift as u32;
        let os2_off = u32::from_be_bytes(ttc[shift + 36..shift + 40].try_into().unwrap()) + shift as u32;
        ttc[shift + 20..shift + 24].copy_from_slice(&head_off.to_be_bytes());
        ttc[shift + 36..shift + 40].copy_from_slice(&os2_off.to_be_bytes());
        assert_eq!(x_height_ratio(&ttc), Some(0.518));
    }

    #[test]
    fn x_height_ratio_rejects_invalid_or_legacy_tables() {
        assert_eq!(x_height_ratio(&synthetic_font(b"OTTO", 1000, 1, 550)), None);
        assert_eq!(x_height_ratio(&synthetic_font(b"OTTO", 0, 3, 550)), None);
        assert_eq!(x_height_ratio(&synthetic_font(b"OTTO", 1000, 3, 0)), None);
        assert_eq!(x_height_ratio(&synthetic_font(b"OTTO", 1000, 3, -10)), None);
        assert_eq!(x_height_ratio(b"OTTO"), None);
    }

    #[test]
    fn scaling_and_formatting_match_expected_precision() {
        assert_eq!(scale_font_size(11, 1.0), 11.0);
        assert_eq!(format_font_size(11.0), "11");
        assert_eq!(json_font_size(11.0), serde_json::json!(11));

        let tx02_scale = scale_from_x_height_ratio(0.518);
        let tx02_size = scale_font_size(11, tx02_scale);
        assert_eq!(tx02_size, 11.7);
        assert_eq!(format_font_size(tx02_size), "11.7");
        assert_eq!(json_font_size(tx02_size), serde_json::json!(11.7));

        let cozette_scale = scale_from_x_height_ratio(945.0 / 2048.0);
        let cozette_size = scale_font_size(11, cozette_scale);
        assert_eq!(cozette_size, 13.1);
        assert_eq!(format_font_size(cozette_size), "13.1");

        assert_eq!(scale_font_size(-3, 1.0), 1.0);
        assert_eq!(scale_from_x_height_ratio(0.0), 1.0);
    }
}
