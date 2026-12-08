"""Post-process Nerd Font patched CozetteVector TTFs: strip partial hints, set gasp=15,
and embed 1-bit EBLC/EBDT bitmap strikes for crisp integer-pixel rendering across 13..=39 ppem.
"""

from collections import defaultdict
import glob
import math
import os
import sys

from fontTools.ttLib import TTFont, newTable
from fontTools.ttLib.tables import E_B_D_T_, E_B_L_C_, ttProgram

STRIKE_PPEMS = range(13, 40)
NATIVE_PPEM = 13
BOX_RANGE = range(0x2500, 0x25A0)


def extract_pixel_glyph(glyf, gname, step):
    """Return frozenset[(px, py)] if `gname` is an axis-aligned 13 px grid glyph, else None."""
    g = glyf[gname]
    if g.numberOfContours <= 0:
        return None
    coords, end_pts, flags = g.getCoordinates(glyf)
    if any((f & 1) == 0 for f in flags):
        return None

    rows = defaultdict(list)
    start = 0
    for end in end_pts:
        n = end - start + 1
        pts = []
        for i in range(n):
            x, y = coords[start + i]
            gx = round(x / step)
            gy = round(y / step)
            if abs(x - gx * step) > 2.5 or abs(y - gy * step) > 2.5:
                return None
            pts.append((gx, gy))
        for i in range(n):
            x0, y0 = pts[i]
            x1, y1 = pts[(i + 1) % n]
            if x0 != x1 and y0 != y1:
                return None
            if x0 == x1 and y0 != y1:
                lo, hi = (y0, y1) if y0 < y1 else (y1, y0)
                for py in range(lo, hi):
                    rows[py].append(x0)
        start = end + 1

    pixels = set()
    for py, xs in rows.items():
        xs.sort()
        for i in range(0, len(xs) - 1, 2):
            for px in range(xs[i], xs[i + 1]):
                pixels.add((px, py))
    return frozenset(pixels) if pixels else None


def sym_line(x0, y0, x1, y1):
    """Symmetric Bresenham line so reflected diagonals produce exact mirror pixels."""
    steps = max(abs(x1 - x0), abs(y1 - y0))
    if steps == 0:
        return ((x0, y0),)
    out = []
    for i in range(steps + 1):
        if 2 * i <= steps:
            nx = (x1 - x0) * i
            ny = (y1 - y0) * i
            rx = x0 + (math.floor(nx / steps + 0.5) if nx >= 0 else -math.floor(-nx / steps + 0.5))
            ry = y0 + (math.floor(ny / steps + 0.5) if ny >= 0 else -math.floor(-ny / steps + 0.5))
        else:
            j = steps - i
            nx = (x0 - x1) * j
            ny = (y0 - y1) * j
            rx = x1 + (math.floor(nx / steps + 0.5) if nx >= 0 else -math.floor(-nx / steps + 0.5))
            ry = y1 + (math.floor(ny / steps + 0.5) if ny >= 0 else -math.floor(-ny / steps + 0.5))
        out.append((rx, ry))
    return out


def make_coord_maps(ppem):
    """Return (map_x, map_y, adv, thickness) for upscaling 13 px Cozette to `ppem`."""
    adv = round(1102 * ppem / 2048)
    t = 1 if ppem <= 20 else (2 if ppem <= 33 else 3)

    l_margin = t
    ink_w = min(adv - l_margin - 1, max(5 * t, round(5 * ppem / NATIVE_PPEM)))
    if l_margin + ink_w >= adv:
        l_margin = max(0, adv - ink_w - 1)
    x_lo = l_margin
    x_hi = l_margin + ink_w - t
    x_mid = (x_lo + x_hi) // 2

    def map_x(x):
        if x == 1:
            return x_lo
        if x == 2:
            return min(x_lo + t, x_mid)
        if x == 3:
            return x_mid
        if x == 4:
            return max(x_hi - t, (x_lo + x_hi + 1) // 2)
        if x == 5:
            return x_hi
        if x < 1:
            return x_lo - round((1 - x) * (x_hi - x_lo) / 4.0)
        return x_hi + round((x - 5) * (x_hi - x_lo) / 4.0)

    xh = round(6 * ppem / NATIVE_PPEM)
    cap = round(8 * ppem / NATIVE_PPEM)
    y_xh = xh - t
    y_cap = cap - t

    def map_y(y):
        if y == 0:
            return 0
        if y == 1:
            return min(t, max(1, y_xh // 4))
        if y == 2:
            return round(2 * y_xh / 5.0)
        if y == 3:
            return round(3 * y_xh / 5.0)
        if y == 4:
            return max(y_xh - t, round(3 * y_xh / 5.0) + 1)
        if y == 5:
            return y_xh
        if y == 6:
            return max(y_xh + 1, y_cap - t)
        if y == 7:
            return y_cap
        if y > 7:
            return y_cap + round((y - 7) * ppem / NATIVE_PPEM)
        return round(y * ppem / NATIVE_PPEM)

    return map_x, map_y, adv, t


def upscale_pixels(pts, ppem, coord_maps):
    """Upscale a 13 px pixel set to `ppem`, using exact k x k tiling at multiples of 13."""
    if ppem % NATIVE_PPEM == 0:
        k = ppem // NATIVE_PPEM
        return {
            (x * k + dx, y * k + dy)
            for x, y in pts
            for dx in range(k)
            for dy in range(k)
        }

    map_x, map_y, _adv, t = coord_maps
    mx = {}
    my = {}
    for x, y in pts:
        if x not in mx:
            mx[x] = map_x(x)
        if y not in my:
            my[y] = map_y(y)

    out = set()
    offsets = [(dx, dy) for dx in range(t) for dy in range(t)]

    for x, y in pts:
        bx, by = mx[x], my[y]
        for dx, dy in offsets:
            out.add((bx + dx, by + dy))

        if (x + 1, y) in pts and (x, y + 1) in pts and (x + 1, y + 1) in pts:
            nx, ny = mx[x + 1], my[y + 1]
            for px in range(min(bx, nx), max(bx, nx) + t):
                for py in range(min(by, ny), max(by, ny) + t):
                    out.add((px, py))

        for dx, dy in ((1, 0), (0, 1)):
            if (x + dx, y + dy) in pts:
                for lx, ly in sym_line(bx, by, mx[x + dx], my[y + dy]):
                    for ox, oy in offsets:
                        out.add((lx + ox, ly + oy))

        for dx, dy in ((1, 1), (1, -1)):
            if (x + dx, y + dy) in pts and (x + dx, y) not in pts and (x, y + dy) not in pts:
                for lx, ly in sym_line(bx, by, mx[x + dx], my[y + dy]):
                    for ox, oy in offsets:
                        out.add((lx + ox, ly + oy))

    return out


def pack_ebdt_format_1(pts, adv, tt):
    """Pack a pixel set into an EBDT format-1 glyph bitmap, or None if out of bounds."""
    xs = [x for x, _ in pts]
    ys = [y for _, y in pts]
    min_x, max_x = min(xs), max(xs)
    min_y, max_y = min(ys), max(ys)
    width = max_x - min_x + 1
    height = max_y - min_y + 1
    bearing_x = min_x
    bearing_y = max_y + 1

    if not (
        0 < width <= 255
        and 0 < height <= 255
        and 0 <= adv <= 255
        and -128 <= bearing_x <= 127
        and -128 <= bearing_y <= 127
    ):
        return None

    row_bytes = (width + 7) // 8
    buf = bytearray(row_bytes * height)
    for x, y in pts:
        row = max_y - y
        col = x - min_x
        buf[row * row_bytes + (col >> 3)] |= 0x80 >> (col & 7)

    bm = E_B_D_T_.ebdt_bitmap_format_1(b"", tt)
    metrics = E_B_D_T_.SmallGlyphMetrics()
    metrics.height = height
    metrics.width = width
    metrics.BearingX = bearing_x
    metrics.BearingY = bearing_y
    metrics.Advance = adv
    bm.metrics = metrics
    bm.imageData = bytes(buf)
    return bm


def make_line_metrics(asc, desc, adv):
    lm = E_B_L_C_.SbitLineMetrics()
    lm.ascender = asc
    lm.descender = desc
    lm.widthMax = adv
    lm.caretSlopeNumerator = 0
    lm.caretSlopeDenominator = 0
    lm.caretOffset = 0
    lm.minOriginSB = 0
    lm.minAdvanceSB = 0
    lm.maxBeforeBL = asc
    lm.minAfterBL = desc
    lm.pad1 = 0
    lm.pad2 = 0
    return lm


def load_regular_reference(prep_regular_path):
    tt = TTFont(prep_regular_path)
    glyf = tt["glyf"]
    step = tt["head"].unitsPerEm / float(NATIVE_PPEM)
    by_name = {}
    for gname in tt.getGlyphOrder():
        pts = extract_pixel_glyph(glyf, gname, step)
        if pts is not None:
            by_name[gname] = pts
    tt.close()
    return by_name


def embed_bitmaps(tt, is_bold, reg_pixels, cache):
    glyf = tt["glyf"]
    upm = tt["head"].unitsPerEm
    step = upm / float(NATIVE_PPEM)
    cmap = tt.getBestCmap() or {}
    box_glyphs = {cmap[cp] for cp in BOX_RANGE if cp in cmap}
    glyph_order = tt.getGlyphOrder()
    gid_map = {gn: idx for idx, gn in enumerate(glyph_order)}

    # Identify all non-box 13 px grid glyphs and whether Bold is a pure +1 horizontal dilation of Regular.
    sources = {}
    for gname in glyph_order:
        if gname in box_glyphs:
            continue
        pts = extract_pixel_glyph(glyf, gname, step)
        if pts is None:
            continue
        reg_pts = reg_pixels.get(gname)
        if is_bold and reg_pts is not None and pts == (reg_pts | frozenset((x + 1, y) for x, y in reg_pts)):
            sources[gname] = (pts, reg_pts, True)
        else:
            sources[gname] = (pts, pts, False)

    eblc = newTable("EBLC")
    eblc.version = 2.0
    eblc.strikes = []

    ebdt = newTable("EBDT")
    ebdt.version = 2.0
    ebdt.strikeData = []

    coord_cache = {ppem: make_coord_maps(ppem) for ppem in STRIKE_PPEMS}

    for ppem in STRIKE_PPEMS:
        coord_maps = coord_cache[ppem]
        adv = coord_maps[2]
        t = coord_maps[3]
        asc = round(1733 * ppem / upm)
        desc = round(-630 * ppem / upm)

        strike_dict = {}
        for gname, (own_pts, reg_pts, is_dilated_bold) in sources.items():
            use_dilated = is_dilated_bold and (ppem % NATIVE_PPEM != 0)
            key = (ppem, reg_pts if use_dilated else own_pts, use_dilated)
            cached = cache.get(key)
            if cached is None:
                if use_dilated:
                    base = upscale_pixels(reg_pts, ppem, coord_maps)
                    upper_x = max(adv - 1, max(x for x, _ in base))
                    dilated = set(base)
                    for x, y in base:
                        for dx in range(1, t + 1):
                            if x + dx <= upper_x:
                                dilated.add((x + dx, y))
                    pts = dilated
                else:
                    pts = upscale_pixels(own_pts, ppem, coord_maps)
                cached = pack_ebdt_format_1(pts, adv, tt)
                cache[key] = cached
            if cached is not None:
                # Re-wrap with this TTFont reference so compile() binds cleanly if needed.
                bm = E_B_D_T_.ebdt_bitmap_format_1(b"", tt)
                bm.metrics = cached.metrics
                bm.imageData = cached.imageData
                strike_dict[gname] = bm

        if not strike_dict:
            continue

        ebdt.strikeData.append(strike_dict)

        strike = E_B_L_C_.Strike()
        bst = E_B_L_C_.BitmapSizeTable()
        bst.indexSubTableArrayOffset = 0
        bst.indexTablesSize = 0
        bst.numberOfIndexSubTables = 0
        bst.colorRef = 0
        bst.hori = make_line_metrics(asc, desc, adv)
        bst.vert = make_line_metrics(asc, desc, adv)
        bst.startGlyphIndex = 0
        bst.endGlyphIndex = 0
        bst.ppemX = ppem
        bst.ppemY = ppem
        bst.bitDepth = 1
        bst.flags = 1
        strike.bitmapSizeTable = bst

        sorted_names = sorted(strike_dict.keys(), key=gid_map.__getitem__)
        runs = []
        cur_run = []
        prev_gid = None
        for gname in sorted_names:
            gid = gid_map[gname]
            if prev_gid is not None and gid != prev_gid + 1:
                runs.append(cur_run)
                cur_run = []
            cur_run.append(gname)
            prev_gid = gid
        if cur_run:
            runs.append(cur_run)

        subtables = []
        for run in runs:
            ist = E_B_L_C_.eblc_index_sub_table_1(b"", tt)
            ist.indexFormat = 1
            ist.imageFormat = 1
            ist.names = run
            subtables.append(ist)
        strike.indexSubTables = subtables
        eblc.strikes.append(strike)

    tt["EBLC"] = eblc
    tt["EBDT"] = ebdt


def main():
    prep_regular, patched_dir = sys.argv[1], sys.argv[2]
    reg_pixels = load_regular_reference(prep_regular)
    cache = {}

    for path in sorted(glob.glob(os.path.join(patched_dir, "*.ttf"))):
        tt = TTFont(path)
        for table in ("cvt ", "fpgm", "prep"):
            if table in tt:
                del tt[table]
        for glyph_name in tt["glyf"].keys():
            glyph = tt["glyf"][glyph_name]
            if hasattr(glyph, "program"):
                glyph.program = ttProgram.Program()
        if "gasp" not in tt:
            tt["gasp"] = newTable("gasp")
            tt["gasp"].version = 1
        tt["gasp"].gaspRange = {65535: 15}

        is_bold = "-Bold" in os.path.basename(path)
        embed_bitmaps(tt, is_bold, reg_pixels, cache)
        tt.save(path)
        tt.close()


if __name__ == "__main__":
    main()
