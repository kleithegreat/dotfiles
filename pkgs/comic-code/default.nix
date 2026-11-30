{ lib, stdenvNoCC }:

stdenvNoCC.mkDerivation {
  pname = "comic-code";
  version = "1.000";

  src = ./fonts;
  dontUnpack = true;

  installPhase = /* bash */ ''
    runHook preInstall

    install --directory "$out/share/fonts/opentype"
    install --mode=0644 --target-directory="$out/share/fonts/opentype" "$src"/*.otf

    runHook postInstall
  '';

  meta = {
    description = "Comic Code monospace fonts";
    homepage = "https://tosche.net/fonts/comic-code";
    license = lib.licenses.unfree;
    platforms = lib.platforms.all;
  };
}
