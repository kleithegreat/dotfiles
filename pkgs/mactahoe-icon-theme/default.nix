{
  lib,
  stdenvNoCC,
  fetchFromGitHub,
  gtk3,
  jdupes,
}:

stdenvNoCC.mkDerivation (finalAttrs: {
  pname = "mactahoe-icon-theme";
  version = "2026-09-10";

  src = fetchFromGitHub {
    owner = "vinceliuice";
    repo = "MacTahoe-icon-theme";
    tag = finalAttrs.version;
    hash = "sha256-NAahlBOYub0QlqkYStamoCbyWh+H5JG/iFm4Ws9EU3A=";
  };

  nativeBuildInputs = [
    gtk3
    jdupes
  ];

  dontPatchELF = true;
  dontRewriteSymlinks = true;
  dontDropIconThemeCache = true;

  postPatch = /* bash */ ''
    patchShebangs install.sh
  '';

  installPhase = /* bash */ ''
    runHook preInstall

    # install.sh defaults the theme name to $name, which stdenv sets to the derivation name.
    ./install.sh --dest $out/share/icons --name MacTahoe
    jdupes --link-soft --recurse $out/share

    runHook postInstall
  '';

  # Upstream's link tree points at icons it no longer ships.
  postFixup = /* bash */ ''
    find $out/share/icons -xtype l -delete
  '';

  meta = {
    description = "macOS Tahoe style icon theme for Linux desktops";
    homepage = "https://github.com/vinceliuice/MacTahoe-icon-theme";
    license = lib.licenses.gpl3Plus;
    platforms = lib.platforms.linux;
  };
})
