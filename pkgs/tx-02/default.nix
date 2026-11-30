{ lib, stdenvNoCC, fontforge, nerd-font-patcher, python3 }:

stdenvNoCC.mkDerivation {
  pname = "tx-02";
  version = "2.000";

  src = ./fonts;
  dontUnpack = true;

  nativeBuildInputs = [
    fontforge
    nerd-font-patcher
    python3
  ];

  buildPhase = /* bash */ ''
    runHook preBuild

    export HOME="$TMPDIR"
    mkdir --parents prep patched

    # Raw TX-02 faces share fullname "TX-02", which makes nerd-font-patcher emit every weight as Regular.
    fontforge -lang=py -script - "$src" prep <<'PY'
import os, sys, fontforge

src_dir, out_dir = sys.argv[1], sys.argv[2]
specs = [
    ("TX-02-Regular.otf",      "TX-02", "Regular",      "Book", 400, False),
    ("TX-02-Bold.otf",         "TX-02", "Bold",         "Bold", 700, False),
    ("TX-02-Oblique.otf",      "TX-02", "Oblique",      "Book", 400, True),
    ("TX-02-Bold-Oblique.otf", "TX-02", "Bold Oblique", "Bold", 700, True),
]
for filename, fam, style, weight, os2w, oblique in specs:
    f = fontforge.open(os.path.join(src_dir, filename))
    f.familyname = fam
    f.fullname = f"{fam} {style}"
    f.fontname = f'{fam}-{style.replace(" ", "")}'
    f.weight = weight
    f.os2_weight = os2w
    if oblique:
        if f.italicangle == 0:
            f.italicangle = -11.0
        f.os2_stylemap = (f.os2_stylemap | 0x01) & ~0x40
    f.generate(os.path.join(out_dir, filename))
    f.close()
PY

    python3 - <<'PY'
import concurrent.futures, glob, os, subprocess

workers = max(1, int(os.environ.get("NIX_BUILD_CORES", "1")))
jobs = []
for path in sorted(glob.glob("prep/*.otf")):
    jobs.append(["nerd-font-patcher", "--complete", "--no-progressbars", "--quiet", "--outputdir", "patched", path])
    jobs.append(["nerd-font-patcher", "--complete", "--mono", "--no-progressbars", "--quiet", "--outputdir", "patched", path])

with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
    for future in [pool.submit(subprocess.run, cmd, check=True) for cmd in jobs]:
        future.result()
PY

    runHook postBuild
  '';

  installPhase = /* bash */ ''
    runHook preInstall

    install --directory "$out/share/fonts/opentype"
    install --mode=0644 --target-directory="$out/share/fonts/opentype" patched/*.otf

    runHook postInstall
  '';

  meta = {
    description = "TX-02 (Berkeley Mono v2) monospace fonts, Nerd Font patched";
    homepage = "https://usgraphics.com/products/berkeley-mono";
    license = lib.licenses.unfree;
    platforms = lib.platforms.all;
  };
}
