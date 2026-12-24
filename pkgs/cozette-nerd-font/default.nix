{ lib, cozette, fontforge, nerd-font-patched, python3 }:

nerd-font-patched {
  pname = "cozette-nerd-font";
  inherit (cozette) version;
  format = "truetype";

  nativeBuildInputs = [
    fontforge
    (python3.withPackages (ps: [ ps.fonttools ]))
  ];

  buildPhase = /* bash */ ''
    runHook preBuild
    fontforge -lang=py -script ${./unify.py} "${cozette}/share/fonts/truetype" prepared
    runHook postBuild
  '';

  postInstall = /* bash */ ''
    python3 ${./patch.py} prepared/CozetteVector-Regular.ttf "$out/share/fonts/truetype"
  '';

  meta = {
    description = "CozetteVector patched with Nerd Fonts and uniform monospace metrics";
    homepage = cozette.meta.homepage;
    license = lib.licenses.mit;
    platforms = lib.platforms.all;
  };
}
