{ lib, stdenvNoCC, fontforge, nerd-font-patcher, ttfautohint-nox }:

stdenvNoCC.mkDerivation {
  pname = "comic-code";
  version = "1.000";

  src = ./fonts;
  dontUnpack = true;

  nativeBuildInputs = [
    fontforge
    nerd-font-patcher
    ttfautohint-nox
  ];

  buildPhase = /* bash */ ''
    runHook preBuild

    export HOME="$TMPDIR"
    mkdir --parents ttf hinted patched

    # Convert CFF OTFs to TrueType + ttfautohint so FreeType hints strokes crisply instead of Adobe CFF stem darkening.
    fontforge -lang=py -script - "$src" ttf <<'PY'
import os, sys, fontforge

src_dir, out_dir = sys.argv[1], sys.argv[2]
for name in [
    "Comic Code Ligatures.otf",
    "Comic Code Ligatures Bold.otf",
    "Comic Code Ligatures Italic.otf",
    "Comic Code Ligatures Bold Italic.otf",
]:
    f = fontforge.open(os.path.join(src_dir, name))
    old_w, new_w = 620, 650
    dx = (new_w - old_w) / 2.0
    sx = new_w / old_w
    for g in f.glyphs():
        if g.width <= 0:
            continue
        if (0x2500 <= g.unicode <= 0x259F) or any(tok in g.glyphname for tok in (".ini", ".med", ".fin")):
            g.transform((sx, 0, 0, 1.0, 0, 0))
        elif "_" in g.glyphname or g.glyphname == "slash.left":
            if g.glyphname.count("_") == 2:
                g.transform((1.0, 0, 0, 1.0, -dx, 0))
        else:
            g.transform((1.0, 0, 0, 1.0, dx, 0))
        g.width = new_w

    # 1000/-270 (1.27 * UPM) keeps ceil(asc)-floor(desc) == round(tot) == 19 px at 11 pt while widening horizontal advance to 650.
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
PY

    (
      cd ttf
      printf '%s\0' *.ttf | xargs --null --max-procs="$NIX_BUILD_CORES" --replace={} ttfautohint --no-info {} ../hinted/{}
    )
    printf '%s\0' hinted/*.ttf | xargs --null --max-procs="$NIX_BUILD_CORES" --max-args=1 nerd-font-patcher --complete --no-progressbars --quiet --outputdir patched
    printf '%s\0' hinted/*.ttf | xargs --null --max-procs="$NIX_BUILD_CORES" --max-args=1 nerd-font-patcher --complete --mono --no-progressbars --quiet --outputdir patched

    runHook postBuild
  '';

  installPhase = /* bash */ ''
    runHook preInstall

    install --directory "$out/share/fonts/truetype"
    install --mode=0644 --target-directory="$out/share/fonts/truetype" patched/*.ttf

    runHook postInstall
  '';

  meta = {
    description = "Comic Code Ligatures monospace fonts, Nerd Font patched";
    homepage = "https://tosche.net/fonts/comic-code";
    license = lib.licenses.unfree;
    platforms = lib.platforms.all;
  };
}
