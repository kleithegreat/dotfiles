"""Raw TX-02 has head.flags=0 (doubles lsb in FontForge), unsorted BlueValues, no CFF hints,
and a shared fullname; see docs/theming.md.
"""

import os
import sys

from fontTools.ttLib import TTFont

src_dir, out_dir = sys.argv[1], sys.argv[2]
specs = [
    ("TX-02-Regular.otf",      "TX-02", "Regular",      "Book", 400, False),
    ("TX-02-Bold.otf",         "TX-02", "Bold",         "Bold", 700, False),
    ("TX-02-Oblique.otf",      "TX-02", "Oblique",      "Book", 400, True),
    ("TX-02-Bold-Oblique.otf", "TX-02", "Bold Oblique", "Bold", 700, True),
]
for filename, fam, style, weight, os2w, oblique in specs:
    tt = TTFont(os.path.join(src_dir, filename))
    tt["head"].flags |= 0x0003
    ps_name = f'{fam}-{style.replace(" ", "")}'
    full_name = f"{fam} {style}"

    cff = tt["CFF "].cff
    cff.fontNames = [ps_name]
    top = cff.topDictIndex[0]
    top.FamilyName = fam
    top.FullName = full_name
    top.Weight = weight
    if oblique and getattr(top, "ItalicAngle", 0) == 0:
        top.ItalicAngle = -11

    priv = top.Private
    if hasattr(priv, "BlueValues") and priv.BlueValues:
        pairs = sorted((priv.BlueValues[i], priv.BlueValues[i + 1]) for i in range(0, len(priv.BlueValues), 2))
        priv.BlueValues = [v for pair in pairs for v in pair]
    if hasattr(priv, "OtherBlues") and priv.OtherBlues:
        pairs = sorted(
            (priv.OtherBlues[i] - (10 if priv.OtherBlues[i] == priv.OtherBlues[i + 1] else 0), priv.OtherBlues[i + 1])
            for i in range(0, len(priv.OtherBlues), 2)
        )
        priv.OtherBlues = [v for pair in pairs for v in pair]

    tt["OS/2"].usWeightClass = os2w
    if oblique:
        if tt["post"].italicAngle == 0:
            tt["post"].italicAngle = -11.0
        tt["OS/2"].fsSelection = (tt["OS/2"].fsSelection | 0x01) & ~0x40
        tt["head"].macStyle |= 0x02
    if os2w >= 700:
        tt["OS/2"].fsSelection = (tt["OS/2"].fsSelection | 0x20) & ~0x40
        tt["head"].macStyle |= 0x01

    name_tbl = tt["name"]
    name_tbl.names = [r for r in name_tbl.names if r.nameID not in (1, 2, 4, 6, 16, 17)]
    for nid, val in [(1, fam), (2, style), (4, full_name), (6, ps_name)]:
        name_tbl.setName(val, nid, 3, 1, 0x0409)
        name_tbl.setName(val, nid, 1, 0, 0)

    tt.save(os.path.join(out_dir, filename))
