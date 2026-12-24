"""Unify Regular/Bold under one family, equalize advance width (1102), and add 15 px
(11/-4 px) integer-pixel line spacing.
"""

import os
import sys

import fontforge

coz_dir, out_dir = sys.argv[1], sys.argv[2]
for filename, style, weight, os2w in [
    ("CozetteVector.ttf",     "Regular", "Regular", 400),
    ("CozetteVectorBold.ttf", "Bold",    "Bold",    700),
]:
    f = fontforge.open(os.path.join(coz_dir, filename))
    f.familyname = "CozetteVector"
    f.fullname = f"CozetteVector {style}"
    f.fontname = f"CozetteVector-{style}"
    f.weight = weight
    f.os2_weight = os2w
    f.os2_stylemap = 0x20 if os2w >= 700 else 0x40
    for lang, nid, _ in list(f.sfnt_names):
        if nid in (1, 2, 4, 6, 16, 17):
            f.appendSFNTName(lang, nid, "")
    f.appendSFNTName("English (US)", 1, "CozetteVector")
    f.appendSFNTName("English (US)", 2, style)
    f.appendSFNTName("English (US)", 4, f"CozetteVector {style}")
    f.appendSFNTName("English (US)", 6, f"CozetteVector-{style}")

    # Keep f.em == 2048 (do not set f.ascent/f.descent); stretch box/block glyphs vertically into 2363 (15 px).
    sy = 2363.0 / 2048.0
    ty = -630.0 - (-473.0 * sy)
    for g in f.glyphs():
        if g.width > 0:
            if 0x2500 <= g.unicode <= 0x259F:
                g.transform((1.0, 0, 0, sy, 0, ty))
            g.width = 1102

    f.hhea_ascent = 1733
    f.hhea_ascent_add = 0
    f.hhea_descent = -630
    f.hhea_descent_add = 0
    f.hhea_linegap = 0
    f.os2_typoascent = 1733
    f.os2_typoascent_add = 0
    f.os2_typodescent = -630
    f.os2_typodescent_add = 0
    f.os2_typolinegap = 0
    f.os2_winascent = 1733
    f.os2_winascent_add = 0
    f.os2_windescent = 630
    f.os2_windescent_add = 0
    f.os2_use_typo_metrics = True

    f.generate(os.path.join(out_dir, f"CozetteVector-{style}.ttf"))
    f.close()
