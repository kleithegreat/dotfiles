{ lib, stdenvNoCC, nerd-font-patcher, python3 }:

stdenvNoCC.mkDerivation {
  pname = "comic-code";
  version = "1.000";

  src = ./fonts;
  dontUnpack = true;

  nativeBuildInputs = [
    nerd-font-patcher
    python3
  ];

  buildPhase = /* bash */ ''
    runHook preBuild

    export HOME="$TMPDIR"
    mkdir --parents patched

    python3 - "$src" <<'PY'
import concurrent.futures, os, subprocess, sys

src_dir = sys.argv[1]
workers = max(1, int(os.environ.get("NIX_BUILD_CORES", "1")))
faces = [
    "Comic Code Ligatures.otf",
    "Comic Code Ligatures Bold.otf",
    "Comic Code Ligatures Italic.otf",
    "Comic Code Ligatures Bold Italic.otf",
]
jobs = []
for name in faces:
    path = os.path.join(src_dir, name)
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
    description = "Comic Code Ligatures monospace fonts, Nerd Font patched";
    homepage = "https://tosche.net/fonts/comic-code";
    license = lib.licenses.unfree;
    platforms = lib.platforms.all;
  };
}
