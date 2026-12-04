{ lib, stdenvNoCC, fontforge, nerd-font-patcher, python3, ttfautohint-nox }:

stdenvNoCC.mkDerivation {
  pname = "comic-code";
  version = "1.000";

  src = ./fonts;
  dontUnpack = true;

  nativeBuildInputs = [
    fontforge
    nerd-font-patcher
    python3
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
    # Restore OS/2.typo's 1.20 * UPM line height before nerd-font-patcher unifies metrics to hhea/win.
    f.hhea_ascent = 900
    f.hhea_ascent_add = 0
    f.hhea_descent = -300
    f.hhea_descent_add = 0
    f.hhea_linegap = 0
    f.os2_typoascent = 900
    f.os2_typoascent_add = 0
    f.os2_typodescent = -300
    f.os2_typodescent_add = 0
    f.os2_typolinegap = 0
    f.os2_winascent = 900
    f.os2_winascent_add = 0
    f.os2_windescent = 300
    f.os2_windescent_add = 0
    f.os2_use_typo_metrics = True
    f.generate(os.path.join(out_dir, name.replace(".otf", ".ttf")))
    f.close()
PY

    python3 - <<'PY'
import concurrent.futures, glob, os, subprocess

workers = max(1, int(os.environ.get("NIX_BUILD_CORES", "1")))
with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
    hint_jobs = [
        ["ttfautohint", "--no-info", path, os.path.join("hinted", os.path.basename(path))]
        for path in sorted(glob.glob("ttf/*.ttf"))
    ]
    for future in [pool.submit(subprocess.run, cmd, check=True) for cmd in hint_jobs]:
        future.result()

    patch_jobs = []
    for path in sorted(glob.glob("hinted/*.ttf")):
        patch_jobs.append(["nerd-font-patcher", "--complete", "--no-progressbars", "--quiet", "--outputdir", "patched", path])
        patch_jobs.append(["nerd-font-patcher", "--complete", "--mono", "--no-progressbars", "--quiet", "--outputdir", "patched", path])
    for future in [pool.submit(subprocess.run, cmd, check=True) for cmd in patch_jobs]:
        future.result()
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
    description = "Comic Code Ligatures monospace fonts, Nerd Font patched";
    homepage = "https://tosche.net/fonts/comic-code";
    license = lib.licenses.unfree;
    platforms = lib.platforms.all;
  };
}
