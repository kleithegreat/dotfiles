{
  lib,
  stdenv,
  fetchurl,
  autoPatchelfHook,
  dpkg,
  makeWrapper,
  wrapGAppsHook3,
  alsa-lib,
  at-spi2-atk,
  cairo,
  cups,
  dbus,
  expat,
  glib,
  gtk3,
  libGL,
  libdrm,
  libgbm,
  libnotify,
  libpulseaudio,
  libsecret,
  libx11,
  libxcb,
  libxcomposite,
  libxdamage,
  libxext,
  libxfixes,
  libxkbcommon,
  libxkbfile,
  libxrandr,
  nspr,
  nss,
  pango,
  pipewire,
  systemdLibs,
  wayland,
  xdg-utils,
  zlib,
}:

let
  bucket = "https://storage.googleapis.com/mistralai-ci-desktop-app";
in
stdenv.mkDerivation (finalAttrs: {
  pname = "vibe-desktop";
  version = "1.14.0";

  src = fetchurl {
    url = "${bucket}/vibe-${finalAttrs.version}-amd64-linux.deb";
    hash = "sha256-s5v7gmaYWg1L568gZpOXS5Adj4/qiCgcopPopQtIVkE=";
  };

  nativeBuildInputs = [
    autoPatchelfHook
    dpkg
    makeWrapper
    wrapGAppsHook3
  ];

  buildInputs = [
    alsa-lib
    at-spi2-atk
    cairo
    cups
    dbus
    expat
    glib
    gtk3
    libdrm
    libgbm
    libpulseaudio
    libx11
    libxcb
    libxcomposite
    libxdamage
    libxext
    libxfixes
    libxkbcommon
    libxkbfile
    libxrandr
    nspr
    nss
    pango
    pipewire
    stdenv.cc.cc.lib
    systemdLibs
    zlib
  ];

  # Loaded with dlopen, so autoPatchelf cannot see them.
  appendRunpaths = [
    (lib.makeLibraryPath [
      libGL
      libnotify
      libpulseaudio
      libsecret
      pipewire
      systemdLibs
      wayland
    ])
  ];
  autoPatchelfIgnoreMissingDeps = [ "libc.musl-x86_64.so.1" ];

  # The deb's setuid chrome-sandbox makes a plain `dpkg --extract` fail.
  unpackCmd = "dpkg-deb --fsys-tarfile $curSrc | tar --extract --no-same-permissions --one-top-level=source";

  dontConfigure = true;
  dontBuild = true;
  # vibe-app-server is a PyInstaller bundle; stripped, local coding sessions never start.
  dontStrip = true;
  dontWrapGApps = true;

  installPhase = /* bash */ ''
    runHook preInstall

    install --directory "$out/bin" "$out/libexec"
    cp --recursive opt/Vibe "$out/libexec/vibe-desktop"
    cp --recursive usr/share "$out/share"

    # Without it the updater takes this for an AppImage run by hand, and stays off.
    rm "$out/libexec/vibe-desktop/resources/package-type"

    substituteInPlace "$out/share/applications/ai.mistral.lechat.desktop.desktop" \
      --replace-fail "Exec=/opt/Vibe/le-chat-desktop" "Exec=$out/bin/vibe-desktop"

    runHook postInstall
  '';

  # Chromium only recognises GNOME and KDE as having a keyring; elsewhere it would forget the sign-in.
  postFixup = /* bash */ ''
    makeWrapper "$out/libexec/vibe-desktop/le-chat-desktop" "$out/bin/vibe-desktop" \
      "''${gappsWrapperArgs[@]}" \
      --suffix PATH : ${lib.makeBinPath [ xdg-utils ]} \
      --add-flags "--password-store=gnome-libsecret"
  '';

  meta = {
    description = "Desktop app for Mistral's Vibe chat and coding agent";
    homepage = "https://mistral.ai/products/vibe/";
    # The update feed: release notes, and the version `outdated` compares.
    changelog = "${bucket}/latest-linux.yml";
    license = lib.licenses.unfree;
    mainProgram = "vibe-desktop";
    platforms = [ "x86_64-linux" ];
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
})
