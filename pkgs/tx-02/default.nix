{ lib, stdenvNoCC }:

stdenvNoCC.mkDerivation {
  pname = "tx-02";
  version = "2.000";

  src = ./fonts;
  dontUnpack = true;

  installPhase = /* bash */ ''
    runHook preInstall

    install --directory "$out/share/fonts/opentype"
    install --mode=0644 --target-directory="$out/share/fonts/opentype" "$src"/*.otf

    runHook postInstall
  '';

  meta = {
    description = "TX-02 (Berkeley Mono v2) monospace fonts";
    homepage = "https://usgraphics.com/products/berkeley-mono";
    license = lib.licenses.unfree;
    platforms = lib.platforms.all;
  };
}
