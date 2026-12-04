{ lib, stdenvNoCC, cozette, fontforge, nerd-font-patcher, python3 }:

let
  pythonEnv = python3.withPackages (ps: [ ps.fonttools ]);
in
stdenvNoCC.mkDerivation {
  pname = "cozette-nerd-font";
  inherit (cozette) version;

  dontUnpack = true;

  nativeBuildInputs = [
    fontforge
    nerd-font-patcher
    pythonEnv
  ];

  buildPhase = /* bash */ ''
    runHook preBuild

    export HOME="$TMPDIR"
    mkdir --parents prep patched

    # Unify Regular/Bold under one family, equalize advance width (1102), and add 15 px (11/-4 px) integer-pixel line spacing.
    fontforge -lang=py -script - "${cozette}/share/fonts/truetype" prep <<'PY'
import os, sys, fontforge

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
PY

    python3 - <<'PY'
import concurrent.futures, glob, os, subprocess
from fontTools.ttLib import TTFont, newTable
from fontTools.ttLib.tables import ttProgram

workers = max(1, int(os.environ.get("NIX_BUILD_CORES", "1")))
jobs = []
for path in sorted(glob.glob("prep/*.ttf")):
    jobs.append(["nerd-font-patcher", "--complete", "--no-progressbars", "--quiet", "--outputdir", "patched", path])
    jobs.append(["nerd-font-patcher", "--complete", "--mono", "--no-progressbars", "--quiet", "--outputdir", "patched", path])

with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
    for future in [pool.submit(subprocess.run, cmd, check=True) for cmd in jobs]:
        future.result()

# nerd-font-patcher leaves a single hinted .notdef + cvt and gasp = 2, marking the font hinted while ASCII stays unhinted.
for path in sorted(glob.glob("patched/*.ttf")):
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
    tt.save(path)
PY

    runHook postBuild
  '';

  installPhase = /* bash */ ''
    runHook preInstall

    install --directory "$out/share/fonts/truetype"
    install --mode=0644 --target-directory="$out/share/fonts/truetype" patched/*.ttf

    runHook postInstall
  '';

  meta = {
    description = "CozetteVector patched with Nerd Fonts and uniform monospace metrics";
    homepage = cozette.meta.homepage;
    license = lib.licenses.mit;
    platforms = lib.platforms.all;
  };
}
