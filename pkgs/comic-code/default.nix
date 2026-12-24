{ lib, fontforge, nerd-font-patched, ttfautohint-nox }:

nerd-font-patched {
  pname = "comic-code";
  version = "1.000";
  format = "truetype";

  src = ./fonts;

  nativeBuildInputs = [
    fontforge
    ttfautohint-nox
  ];

  buildPhase = /* bash */ ''
    runHook preBuild

    mkdir converted
    fontforge -lang=py -script ${./to_truetype.py} "$src" converted
    (
      cd converted
      printf '%s\0' *.ttf | xargs --null --max-procs="$NIX_BUILD_CORES" --replace={} ttfautohint --no-info {} ../prepared/{}
    )

    runHook postBuild
  '';

  meta = {
    description = "Comic Code Ligatures monospace fonts, Nerd Font patched";
    homepage = "https://tosche.net/fonts/comic-code";
    license = lib.licenses.unfree;
    platforms = lib.platforms.all;
  };
}
