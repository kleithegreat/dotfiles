{
  lib,
  rustPlatform,
  fetchFromGitHub,
  llvmPackages,
  cmake,
  pkg-config,
  wayland,
  wayland-scanner,
  libxkbcommon,
  libGL,
  rust-jemalloc-sys,
}:

rustPlatform.buildRustPackage {
  pname = "reims-vgpu";
  version = "0-unstable-2026-10-31";

  src = fetchFromGitHub {
    owner = "steelbrain";
    repo = "reims-vgpu";
    rev = "0e88fde0d93eb76b207815506ce5125aa679f276";
    hash = "sha256-ERlTru8viPILeznFZPaKgoXucTeyqR8ckPy+EJZ4lOg=";
  };

  # Upstream's Cargo.lock omits its git sources (docs/macos-vm.md).
  cargoPatches = [ ./cargo-lock-git-sources.patch ];
  cargoHash = "sha256-B0mscSyqoKjtE4TMeH9B5h6cN5AwEEHfpSuoF5+b7+8=";

  nativeBuildInputs = [
    cmake
    pkg-config
    wayland-scanner
    # The option ROM links with lld-link, which the cc-wrapper's hardening flags break.
    llvmPackages.clang-unwrapped
    llvmPackages.lld
  ];

  # SDL3 builds in Wayland-only; with libx11 present it would demand every X11 extension.
  buildInputs = [
    wayland
    libxkbcommon
    libGL
  ];

  # The generated reims-vgpu.pc names `-ljemalloc` for static consumers (QEMU).
  propagatedBuildInputs = [ rust-jemalloc-sys ];

  dontUseCmakeConfigure = true;

  # metal2vulkan's build script finds its sibling by the git checkout's name, not the vendored one.
  preBuild = /* bash */ ''
    git="$NIX_BUILD_TOP/$(stripHash "$cargoDeps")/source-git-0"
    chmod u+w "$git"
    ln --symbolic metal2vulkan-air-0.2.0 "$git/metal2vulkan-air"
  '';

  buildPhase = /* bash */ ''
    runHook preBuild
    cargo xtask dist --out dist
    runHook postBuild
  '';

  installPhase = /* bash */ ''
    runHook preInstall
    cp --recursive dist "$out"
    runHook postInstall
  '';

  doCheck = false;

  meta = {
    description = "Host side of an experimental paravirtual GPU for macOS guests";
    homepage = "https://reims-vgpu.com/";
    license = with lib.licenses; [
      gpl2Plus
      lgpl3Plus
    ];
    platforms = [ "x86_64-linux" ];
  };
}
