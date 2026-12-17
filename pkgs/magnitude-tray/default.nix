{
  lib,
  stdenvNoCC,
  python3,
  gobject-introspection,
  wrapGAppsNoGuiHook,
  glib,
  magnitude,
  systemd,
}:

stdenvNoCC.mkDerivation {
  pname = "magnitude-tray";
  inherit (magnitude) version;

  dontUnpack = true;

  nativeBuildInputs = [
    gobject-introspection
    wrapGAppsNoGuiHook
  ];

  buildInputs = [
    glib
    (python3.withPackages (ps: [ ps.pygobject3 ]))
  ];

  installPhase = /* bash */ ''
    runHook preInstall

    install -D --mode=0755 ${./magnitude-tray.py} $out/bin/magnitude-tray
    substituteInPlace $out/bin/magnitude-tray \
      --replace-fail '@magnitude@' '${lib.getExe magnitude}' \
      --replace-fail '@systemctl@' '${lib.getExe' systemd "systemctl"}'

    runHook postInstall
  '';

  meta = {
    description = "Tray icon for the Magnitude server";
    mainProgram = "magnitude-tray";
    platforms = lib.platforms.linux;
  };
}
