{ lib, nerd-font-patched, python3 }:

nerd-font-patched {
  pname = "tx-02";
  version = "2.000";
  format = "opentype";

  src = ./fonts;

  nativeBuildInputs = [
    (python3.withPackages (ps: [ ps.fonttools ps.psautohint ]))
  ];

  buildPhase = /* bash */ ''
    runHook preBuild

    mkdir normalized
    python3 ${./normalize.py} "$src" normalized
    (
      cd normalized
      printf '%s\0' *.otf | xargs --null --max-procs="$NIX_BUILD_CORES" --replace={} psautohint --output ../prepared/{} {}
    )

    runHook postBuild
  '';

  meta = {
    description = "TX-02 (Berkeley Mono v2) monospace fonts, Nerd Font patched";
    homepage = "https://usgraphics.com/products/berkeley-mono";
    license = lib.licenses.unfree;
    platforms = lib.platforms.all;
  };
}
