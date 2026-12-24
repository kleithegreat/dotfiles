"""Convert the CFF OTFs to TrueType, so FreeType hints strokes crisply (ttfautohint) instead of
Adobe CFF stem darkening.
"""

import os
import sys

import fontforge

src_dir, out_dir = sys.argv[1], sys.argv[2]
for name in [
    "Comic Code Ligatures.otf",
    "Comic Code Ligatures Bold.otf",
    "Comic Code Ligatures Italic.otf",
    "Comic Code Ligatures Bold Italic.otf",
]:
    f = fontforge.open(os.path.join(src_dir, name))
    # 1000/-270 (1.27 * UPM) adds vertical breathing room while keeping ceil(asc)-floor(desc) == round(tot) == 19 px at 11 pt.
    f.hhea_ascent = 1000
    f.hhea_ascent_add = 0
    f.hhea_descent = -270
    f.hhea_descent_add = 0
    f.hhea_linegap = 0
    f.os2_typoascent = 1000
    f.os2_typoascent_add = 0
    f.os2_typodescent = -270
    f.os2_typodescent_add = 0
    f.os2_typolinegap = 0
    f.os2_winascent = 1000
    f.os2_winascent_add = 0
    f.os2_windescent = 270
    f.os2_windescent_add = 0
    f.os2_use_typo_metrics = True
    f.generate(os.path.join(out_dir, name.replace(".otf", ".ttf")))
    f.close()
