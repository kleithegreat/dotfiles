use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    process::Command,
    sync::{Mutex, OnceLock},
};

/// JetBrains Mono's `sxHeight / unitsPerEm` (`550 / 1000`), used as the reference so
/// the default monospace family scales by `1.0`.
pub const REFERENCE_X_HEIGHT_RATIO: f64 = 0.55;

const MIN_SCALE: f64 = 0.75;
const MAX_SCALE: f64 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontUnit {
    Points,
    Pixels,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MonoFontMetrics {
    pub scale: f64,
    pub pixel_grid_ppem: Option<u16>,
    pub bitmap_strikes: Vec<u16>,
}

impl Default for MonoFontMetrics {
    fn default() -> Self {
        Self {
            scale: 1.0,
            pixel_grid_ppem: None,
            bitmap_strikes: Vec::new(),
        }
    }
}

#[cfg(test)]
impl MonoFontMetrics {
    pub const fn scaled(scale: f64) -> Self {
        Self {
            scale,
            pixel_grid_ppem: None,
            bitmap_strikes: Vec::new(),
        }
    }
}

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

struct Sfnt<'a> {
    data: &'a [u8],
    tag: &'a [u8],
    dir_off: usize,
    num_tables: usize,
}

impl<'a> Sfnt<'a> {
    fn parse(data: &'a [u8]) -> Option<Self> {
        let sfnt_off = if data.get(0..4) == Some(b"ttcf") {
            let num_fonts = be_u32(data, 8)?;
            if num_fonts == 0 {
                return None;
            }
            usize::try_from(be_u32(data, 12)?).ok()?
        } else {
            0
        };

        let tag = data.get(sfnt_off..sfnt_off + 4)?;
        if !matches!(tag, b"\x00\x01\x00\x00" | b"true" | b"OTTO") {
            return None;
        }
        let num_tables = usize::from(be_u16(data, sfnt_off + 4)?);
        Some(Self {
            data,
            tag,
            dir_off: sfnt_off + 12,
            num_tables,
        })
    }

    fn table(&self, want: &[u8; 4]) -> Option<&'a [u8]> {
        for index in 0..self.num_tables {
            let record = self.dir_off + index * 16;
            if self.data.get(record..record + 4)? == want {
                let offset = usize::try_from(be_u32(self.data, record + 8)?).ok()?;
                let length = usize::try_from(be_u32(self.data, record + 12)?).ok()?;
                return self.data.get(offset..offset + length);
            }
        }
        None
    }
}

/// Extracts `OS/2.sxHeight / head.unitsPerEm` from an SFNT (`.ttf`/`.otf`) or
/// TrueType collection (`.ttc`) byte slice.
pub fn x_height_ratio(data: &[u8]) -> Option<f64> {
    let sfnt = Sfnt::parse(data)?;
    let head = sfnt.table(b"head")?;
    let os2 = sfnt.table(b"OS/2")?;
    if head.len() < 20 || os2.len() < 88 {
        return None;
    }

    let units_per_em = be_u16(head, 18)?;
    let os2_version = be_u16(os2, 0)?;
    let sx_height = be_i16(os2, 86)?;
    if units_per_em == 0 || os2_version < 2 || sx_height <= 0 {
        return None;
    }

    Some(f64::from(sx_height) / f64::from(units_per_em))
}

fn cmap_format4_gid(cmap: &[u8], cp: u16) -> Option<u16> {
    let num_subtables = usize::from(be_u16(cmap, 2)?);
    for index in 0..num_subtables {
        let rec = 4 + index * 8;
        let sub_off = usize::try_from(be_u32(cmap, rec + 4)?).ok()?;
        let sub = cmap.get(sub_off..)?;
        if be_u16(sub, 0)? != 4 {
            continue;
        }
        let seg_count_x2 = usize::from(be_u16(sub, 6)?);
        if seg_count_x2 < 2 || !seg_count_x2.is_multiple_of(2) {
            continue;
        }
        let seg_count = seg_count_x2 / 2;
        let end_off = 14;
        let start_off = end_off + seg_count_x2 + 2;
        let delta_off = start_off + seg_count_x2;
        let range_off = delta_off + seg_count_x2;
        for seg in 0..seg_count {
            let end_code = be_u16(sub, end_off + 2 * seg)?;
            let start_code = be_u16(sub, start_off + 2 * seg)?;
            if cp < start_code || cp > end_code {
                continue;
            }
            let delta = be_i16(sub, delta_off + 2 * seg)?;
            let range = be_u16(sub, range_off + 2 * seg)?;
            let gid = if range == 0 {
                (i32::from(cp) + i32::from(delta)) as u16
            } else {
                let addr = range_off
                    + 2 * seg
                    + usize::from(range)
                    + 2 * usize::from(cp - start_code);
                let raw = be_u16(sub, addr)?;
                if raw == 0 {
                    0
                } else {
                    (i32::from(raw) + i32::from(delta)) as u16
                }
            };
            return (gid != 0).then_some(gid);
        }
        return None;
    }
    None
}

fn decode_tt_deltas(
    glyph: &[u8],
    cursor: &mut usize,
    flags: &[u8],
    short_bit: u8,
    same_bit: u8,
) -> Option<Vec<i32>> {
    let mut coords = Vec::with_capacity(flags.len());
    let mut acc = 0i32;
    for &flag in flags {
        if flag & short_bit != 0 {
            let mag = i32::from(*glyph.get(*cursor)?);
            *cursor += 1;
            acc += if flag & same_bit != 0 { mag } else { -mag };
        } else if flag & same_bit == 0 {
            acc += i32::from(be_i16(glyph, *cursor)?);
            *cursor += 2;
        }
        coords.push(acc);
    }
    Some(coords)
}

fn collect_glyph_axis_steps(glyph: &[u8], steps: &mut Vec<i32>) -> Option<()> {
    let num_contours = be_i16(glyph, 0)?;
    if num_contours <= 0 {
        return None;
    }
    let nc = num_contours as usize;
    let mut ends = Vec::with_capacity(nc);
    let mut prev_end = None;
    for index in 0..nc {
        let end = usize::from(be_u16(glyph, 10 + index * 2)?);
        if let Some(prev) = prev_end
            && end <= prev
        {
            return None;
        }
        prev_end = Some(end);
        ends.push(end);
    }
    let npts = *ends.last()? + 1;
    let ilen = usize::from(be_u16(glyph, 10 + nc * 2)?);
    let mut cursor = 10 + nc * 2 + 2 + ilen;

    let mut flags = Vec::with_capacity(npts);
    while flags.len() < npts {
        let flag = *glyph.get(cursor)?;
        cursor += 1;
        flags.push(flag);
        if flag & 0x08 != 0 {
            let repeat = usize::from(*glyph.get(cursor)?);
            cursor += 1;
            if flags.len() + repeat > npts {
                return None;
            }
            flags.resize(flags.len() + repeat, flag);
        }
    }
    // Every vertex in a pixel-grid glyph must be on-curve.
    if flags.iter().any(|&flag| flag & 0x01 == 0) {
        return None;
    }

    let xs = decode_tt_deltas(glyph, &mut cursor, &flags, 0x02, 0x10)?;
    let ys = decode_tt_deltas(glyph, &mut cursor, &flags, 0x04, 0x20)?;

    let mut start = 0;
    for end in ends {
        let count = end - start + 1;
        for step in 0..count {
            let i1 = start + step;
            let i2 = start + (step + 1) % count;
            let dx = (xs[i2] - xs[i1]).abs();
            let dy = (ys[i2] - ys[i1]).abs();
            if dx != 0 && dy != 0 {
                return None;
            }
            if dx > 0 {
                steps.push(dx);
            }
            if dy > 0 {
                steps.push(dy);
            }
        }
        start = end + 1;
    }
    Some(())
}

/// Detects the native PPEM of a vectorized pixel font when its sample ASCII
/// outlines are purely axis-aligned on-curve rectangles on a uniform grid.
pub fn pixel_grid_ppem(data: &[u8]) -> Option<u16> {
    let sfnt = Sfnt::parse(data)?;
    if !matches!(sfnt.tag, b"\x00\x01\x00\x00" | b"true") {
        return None;
    }
    let head = sfnt.table(b"head")?;
    let cmap = sfnt.table(b"cmap")?;
    let loca = sfnt.table(b"loca")?;
    let glyf = sfnt.table(b"glyf")?;
    if head.len() < 52 {
        return None;
    }

    let units_per_em = be_u16(head, 18)?;
    let idx_fmt = be_i16(head, 50)?;
    if units_per_em == 0 || !matches!(idx_fmt, 0 | 1) {
        return None;
    }

    let mut steps = Vec::new();
    for ch in b"aeosxHM0" {
        let gid = usize::from(cmap_format4_gid(cmap, u16::from(*ch))?);
        let (o1, o2) = if idx_fmt == 0 {
            (
                usize::from(be_u16(loca, gid * 2)?) * 2,
                usize::from(be_u16(loca, (gid + 1) * 2)?) * 2,
            )
        } else {
            (
                usize::try_from(be_u32(loca, gid * 4)?).ok()?,
                usize::try_from(be_u32(loca, (gid + 1) * 4)?).ok()?,
            )
        };
        if o2 <= o1 {
            return None;
        }
        collect_glyph_axis_steps(glyf.get(o1..o2)?, &mut steps)?;
    }

    let unit = f64::from(*steps.iter().min()?);
    if unit <= 0.0 {
        return None;
    }
    let mut refined_sum = 0.0;
    for &step in &steps {
        let step_f = f64::from(step);
        let multiple = (step_f / unit).round().max(1.0);
        if (step_f - multiple * unit).abs() > (0.05 * unit * multiple).max(2.0) {
            return None;
        }
        refined_sum += step_f / multiple;
    }

    let refined_unit = refined_sum / steps.len() as f64;
    let ppem = (f64::from(units_per_em) / refined_unit).round();
    if (4.0..=64.0).contains(&ppem) {
        Some(ppem as u16)
    } else {
        None
    }
}

pub fn eblc_bitmap_strikes(data: &[u8]) -> Vec<u16> {
    let Some(sfnt) = Sfnt::parse(data) else {
        return Vec::new();
    };
    let Some(eblc) = sfnt.table(b"EBLC") else {
        return Vec::new();
    };
    if eblc.len() < 8 || be_u16(eblc, 0) != Some(2) || be_u16(eblc, 2) != Some(0) {
        return Vec::new();
    }
    let Some(num_sizes) = be_u32(eblc, 4).and_then(|n| usize::try_from(n).ok()) else {
        return Vec::new();
    };
    let Some(table_end) = num_sizes.checked_mul(48).and_then(|n| n.checked_add(8)) else {
        return Vec::new();
    };
    if eblc.len() < table_end {
        return Vec::new();
    }

    let mut strikes = Vec::with_capacity(num_sizes);
    for index in 0..num_sizes {
        let rec = 8 + index * 48;
        let ppem_x = eblc[rec + 44];
        let ppem_y = eblc[rec + 45];
        if ppem_x > 0 && ppem_x == ppem_y {
            strikes.push(u16::from(ppem_x));
        }
    }
    strikes.sort_unstable();
    strikes.dedup();
    strikes
}

pub fn scale_from_x_height_ratio(ratio: f64) -> f64 {
    if ratio.is_finite() && ratio > 0.0 {
        (REFERENCE_X_HEIGHT_RATIO / ratio).clamp(MIN_SCALE, MAX_SCALE)
    } else {
        1.0
    }
}

/// Computes the visual normalization metrics for `family` from the font file
/// Fontconfig resolves for it; falls back to `MonoFontMetrics::default()` if
/// missing or unreadable.
pub fn mono_font_metrics(family: &str) -> MonoFontMetrics {
    static CACHE: OnceLock<Mutex<HashMap<String, MonoFontMetrics>>> = OnceLock::new();

    let trimmed = family.trim();
    if trimmed.is_empty() {
        return MonoFontMetrics::default();
    }

    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(metrics) = guard.get(trimmed)
    {
        return metrics.clone();
    }

    let metrics = compute_mono_font_metrics(trimmed);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(trimmed.to_owned(), metrics.clone());
    }
    metrics
}

fn compute_mono_font_metrics(trimmed: &str) -> MonoFontMetrics {

    let Ok(output) = Command::new("fc-match")
        .args(["--format=%{family}\t%{file}", &escape_fc_pattern(trimmed)])
        .output()
    else {
        return MonoFontMetrics::default();
    };
    if !output.status.success() {
        return MonoFontMetrics::default();
    }

    let Ok(stdout) = std::str::from_utf8(&output.stdout) else {
        return MonoFontMetrics::default();
    };
    let Some((matched_families, file_path)) = stdout.trim().split_once('\t') else {
        return MonoFontMetrics::default();
    };
    if !matched_families
        .split(',')
        .any(|candidate| candidate.trim().eq_ignore_ascii_case(trimmed))
    {
        return MonoFontMetrics::default();
    }

    let Ok(bytes) = fs::read(file_path.trim()) else {
        return MonoFontMetrics::default();
    };
    MonoFontMetrics {
        scale: x_height_ratio(&bytes).map_or(1.0, scale_from_x_height_ratio),
        pixel_grid_ppem: pixel_grid_ppem(&bytes),
        bitmap_strikes: eblc_bitmap_strikes(&bytes),
    }
}

pub fn scale_font_size(base: i64, metrics: &MonoFontMetrics, unit: FontUnit) -> f64 {
    if let Some(grid) = metrics.pixel_grid_ppem {
        let desired_px = match unit {
            FontUnit::Points => base as f64 * metrics.scale * (96.0 / 72.0),
            FontUnit::Pixels => base as f64 * metrics.scale,
        };
        let grid_f = f64::from(grid);
        let mut snapped_px = (desired_px / grid_f).round().max(1.0) * grid_f;
        for &strike in &metrics.bitmap_strikes {
            let strike_f = f64::from(strike);
            if (strike_f - desired_px).abs() < (snapped_px - desired_px).abs() {
                snapped_px = strike_f;
            }
        }
        match unit {
            FontUnit::Points => (snapped_px * (72.0 / 96.0) * 100.0).round() / 100.0,
            FontUnit::Pixels => snapped_px,
        }
    } else {
        (((base as f64 * metrics.scale) * 10.0).round() / 10.0).max(1.0)
    }
}

pub fn format_font_size(size: f64) -> String {
    let formatted = format!("{size:.2}");
    formatted
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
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

    fn build_sfnt(sfnt_tag: &[u8; 4], tables: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let dir_len = 12 + tables.len() * 16;
        let mut offset = dir_len;
        let total_len: usize = dir_len + tables.iter().map(|(_, data)| data.len()).sum::<usize>();
        let mut buf = vec![0u8; total_len];
        buf[0..4].copy_from_slice(sfnt_tag);
        buf[4..6].copy_from_slice(&(tables.len() as u16).to_be_bytes());
        for (index, (tag, data)) in tables.iter().enumerate() {
            let rec = 12 + index * 16;
            buf[rec..rec + 4].copy_from_slice(*tag);
            buf[rec + 8..rec + 12].copy_from_slice(&(offset as u32).to_be_bytes());
            buf[rec + 12..rec + 16].copy_from_slice(&(data.len() as u32).to_be_bytes());
            buf[offset..offset + data.len()].copy_from_slice(data);
            offset += data.len();
        }
        buf
    }

    fn synthetic_font(sfnt_tag: &[u8; 4], upm: u16, os2_version: u16, sx_height: i16) -> Vec<u8> {
        let mut head = vec![0u8; 54];
        head[18..20].copy_from_slice(&upm.to_be_bytes());
        let mut os2 = vec![0u8; 96];
        os2[0..2].copy_from_slice(&os2_version.to_be_bytes());
        os2[86..88].copy_from_slice(&sx_height.to_be_bytes());
        build_sfnt(sfnt_tag, &[(b"head", head), (b"OS/2", os2)])
    }

    fn synthetic_pixel_font(
        sfnt_tag: &[u8; 4],
        upm: u16,
        points: &[(i16, i16)],
        on_curve: bool,
    ) -> Vec<u8> {
        let mut head = vec![0u8; 54];
        head[18..20].copy_from_slice(&upm.to_be_bytes());

        // Single-segment format 4 cmap mapping ASCII '0'..'z' (0x30..0x7A) -> gid 1..
        let mut cmap = Vec::new();
        cmap.extend_from_slice(&0u16.to_be_bytes()); // version
        cmap.extend_from_slice(&1u16.to_be_bytes()); // numTables
        cmap.extend_from_slice(&3u16.to_be_bytes()); // platformID
        cmap.extend_from_slice(&1u16.to_be_bytes()); // encodingID
        cmap.extend_from_slice(&12u32.to_be_bytes()); // offset
        let seg_count_x2 = 4u16;
        cmap.extend_from_slice(&4u16.to_be_bytes()); // format 4
        cmap.extend_from_slice(&32u16.to_be_bytes()); // length
        cmap.extend_from_slice(&0u16.to_be_bytes()); // language
        cmap.extend_from_slice(&seg_count_x2.to_be_bytes());
        cmap.extend_from_slice(&4u16.to_be_bytes()); // searchRange
        cmap.extend_from_slice(&1u16.to_be_bytes()); // entrySelector
        cmap.extend_from_slice(&0u16.to_be_bytes()); // rangeShift
        for val in [0x007Au16, 0xFFFF] {
            cmap.extend_from_slice(&val.to_be_bytes()); // endCode
        }
        cmap.extend_from_slice(&0u16.to_be_bytes()); // reservedPad
        for val in [0x0030u16, 0xFFFF] {
            cmap.extend_from_slice(&val.to_be_bytes()); // startCode
        }
        // idDelta: 0x30 ('0') -> gid 1 => delta = -0x2F
        cmap.extend_from_slice(&(-0x2Fi16).to_be_bytes());
        cmap.extend_from_slice(&1i16.to_be_bytes());
        for val in [0u16, 0] {
            cmap.extend_from_slice(&val.to_be_bytes()); // idRangeOffset
        }

        // Encode 1-contour simple glyph reused across every mapped GID.
        let mut glyph = Vec::new();
        glyph.extend_from_slice(&1i16.to_be_bytes()); // numberOfContours
        glyph.extend_from_slice(&0i16.to_be_bytes()); // xMin
        glyph.extend_from_slice(&0i16.to_be_bytes()); // yMin
        glyph.extend_from_slice(&1000i16.to_be_bytes()); // xMax
        glyph.extend_from_slice(&1000i16.to_be_bytes()); // yMax
        glyph.extend_from_slice(&((points.len() - 1) as u16).to_be_bytes()); // endPtsOfContours
        glyph.extend_from_slice(&0u16.to_be_bytes()); // instructionLength
        for idx in 0..points.len() {
            let flag = if idx == 0 || on_curve { 0x01u8 } else { 0x00u8 };
            glyph.push(flag); // 16-bit x/y deltas
        }
        let mut prev_x = 0i16;
        for &(x, _) in points {
            glyph.extend_from_slice(&(x - prev_x).to_be_bytes());
            prev_x = x;
        }
        let mut prev_y = 0i16;
        for &(_, y) in points {
            glyph.extend_from_slice(&(y - prev_y).to_be_bytes());
            prev_y = y;
        }

        let max_gid = (0x7A - 0x30 + 2) as usize; // +1 for end sentinel
        if glyph.len() % 2 == 1 {
            glyph.push(0);
        }
        let glyph_units = (glyph.len() / 2) as u16;
        let mut glyf = Vec::with_capacity(max_gid * glyph.len());
        let mut loca = Vec::with_capacity((max_gid + 2) * 2);
        loca.extend_from_slice(&0u16.to_be_bytes());
        loca.extend_from_slice(&0u16.to_be_bytes()); // gid 0 is empty
        for gid in 1..=max_gid {
            glyf.extend_from_slice(&glyph);
            loca.extend_from_slice(&(gid as u16 * glyph_units).to_be_bytes());
        }

        build_sfnt(
            sfnt_tag,
            &[
                (b"head", head),
                (b"cmap", cmap),
                (b"loca", loca),
                (b"glyf", glyf),
            ],
        )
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
    fn pixel_grid_ppem_detects_axis_aligned_grids_and_rejects_curves_diagonals_and_cff() {
        // 2048 UPM on a 13 px grid: 1 px ≈ 157.54 units, 5 px wide x 6 px tall rectangle
        let pixel_rect = [(158, 0), (158, 945), (315, 945), (315, 158), (945, 158), (945, 0)];
        let ttf = synthetic_pixel_font(b"\x00\x01\x00\x00", 2048, &pixel_rect, true);
        assert_eq!(pixel_grid_ppem(&ttf), Some(13));

        let curved = synthetic_pixel_font(b"\x00\x01\x00\x00", 2048, &pixel_rect, false);
        assert_eq!(pixel_grid_ppem(&curved), None);

        let diagonal = synthetic_pixel_font(
            b"\x00\x01\x00\x00",
            2048,
            &[(0, 0), (158, 945), (945, 945), (945, 0)],
            true,
        );
        assert_eq!(pixel_grid_ppem(&diagonal), None);

        let otf = synthetic_pixel_font(b"OTTO", 2048, &pixel_rect, true);
        assert_eq!(pixel_grid_ppem(&otf), None);
    }

    fn synthetic_eblc(major: u16, minor: u16, sizes: &[(u8, u8)]) -> Vec<u8> {
        let mut eblc = vec![0u8; 8 + sizes.len() * 48];
        eblc[0..2].copy_from_slice(&major.to_be_bytes());
        eblc[2..4].copy_from_slice(&minor.to_be_bytes());
        eblc[4..8].copy_from_slice(&(sizes.len() as u32).to_be_bytes());
        for (index, &(px, py)) in sizes.iter().enumerate() {
            let rec = 8 + index * 48;
            eblc[rec + 44] = px;
            eblc[rec + 45] = py;
        }
        build_sfnt(b"\x00\x01\x00\x00", &[(b"EBLC", eblc)])
    }

    #[test]
    fn eblc_bitmap_strikes_parses_square_strikes_and_rejects_malformed() {
        let sfnt = synthetic_eblc(2, 0, &[(26, 26), (13, 13), (17, 17), (13, 13), (16, 18), (0, 0)]);
        assert_eq!(eblc_bitmap_strikes(&sfnt), vec![13, 17, 26]);

        assert!(eblc_bitmap_strikes(&synthetic_eblc(1, 0, &[(13, 13)])).is_empty());
        let mut truncated = synthetic_eblc(2, 0, &[(13, 13)]);
        truncated.pop();
        assert!(eblc_bitmap_strikes(&truncated).is_empty());
        assert!(eblc_bitmap_strikes(&synthetic_font(b"OTTO", 1000, 3, 550)).is_empty());
    }

    #[test]
    fn scaling_and_formatting_match_expected_precision() {
        assert_eq!(
            scale_font_size(11, &MonoFontMetrics::default(), FontUnit::Points),
            11.0
        );
        assert_eq!(format_font_size(11.0), "11");
        assert_eq!(json_font_size(11.0), serde_json::json!(11));

        let tx02_metrics = MonoFontMetrics::scaled(scale_from_x_height_ratio(0.518));
        let tx02_size = scale_font_size(11, &tx02_metrics, FontUnit::Points);
        assert_eq!(tx02_size, 11.7);
        assert_eq!(format_font_size(tx02_size), "11.7");
        assert_eq!(json_font_size(tx02_size), serde_json::json!(11.7));

        let cozette_grid_only = MonoFontMetrics {
            scale: scale_from_x_height_ratio(945.0 / 2048.0),
            pixel_grid_ppem: Some(13),
            bitmap_strikes: Vec::new(),
        };
        let coz_11_pt = scale_font_size(11, &cozette_grid_only, FontUnit::Points);
        assert_eq!(coz_11_pt, 9.75);
        assert_eq!(format_font_size(coz_11_pt), "9.75");

        let coz_13_pt = scale_font_size(13, &cozette_grid_only, FontUnit::Points);
        assert_eq!(coz_13_pt, 19.5);
        assert_eq!(format_font_size(coz_13_pt), "19.5");

        assert_eq!(scale_font_size(14, &cozette_grid_only, FontUnit::Pixels), 13.0);
        assert_eq!(scale_font_size(12, &cozette_grid_only, FontUnit::Pixels), 13.0);
        assert_eq!(scale_font_size(17, &cozette_grid_only, FontUnit::Pixels), 26.0);

        let cozette_with_strikes = MonoFontMetrics {
            scale: scale_from_x_height_ratio(945.0 / 2048.0),
            pixel_grid_ppem: Some(13),
            bitmap_strikes: (13..=39).collect(),
        };
        assert_eq!(scale_font_size(10, &cozette_with_strikes, FontUnit::Points), 12.0);
        assert_eq!(scale_font_size(11, &cozette_with_strikes, FontUnit::Points), 12.75);
        assert_eq!(scale_font_size(12, &cozette_with_strikes, FontUnit::Points), 14.25);
        assert_eq!(scale_font_size(13, &cozette_with_strikes, FontUnit::Points), 15.75);
        assert_eq!(scale_font_size(14, &cozette_with_strikes, FontUnit::Points), 16.5);
        assert_eq!(scale_font_size(15, &cozette_with_strikes, FontUnit::Points), 18.0);
        assert_eq!(scale_font_size(16, &cozette_with_strikes, FontUnit::Points), 18.75);
        assert_eq!(scale_font_size(12, &cozette_with_strikes, FontUnit::Pixels), 14.0);
        assert_eq!(scale_font_size(14, &cozette_with_strikes, FontUnit::Pixels), 17.0);
        assert_eq!(scale_font_size(17, &cozette_with_strikes, FontUnit::Pixels), 20.0);
        // Above the embedded strike range, falls back to integer multiples of the native 13 px grid.
        assert_eq!(scale_font_size(30, &cozette_with_strikes, FontUnit::Points), 39.0);

        // Non-pixel fonts ignore any EBLC strikes.
        let non_pixel_with_strikes = MonoFontMetrics {
            scale: scale_from_x_height_ratio(0.518),
            pixel_grid_ppem: None,
            bitmap_strikes: vec![13, 17, 26],
        };
        assert_eq!(scale_font_size(11, &non_pixel_with_strikes, FontUnit::Points), 11.7);

        assert_eq!(json_font_size(13.0), serde_json::json!(13));

        assert_eq!(
            scale_font_size(-3, &MonoFontMetrics::default(), FontUnit::Points),
            1.0
        );
        assert_eq!(scale_from_x_height_ratio(0.0), 1.0);
    }
}
