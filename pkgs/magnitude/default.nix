{
  lib,
  stdenvNoCC,
  fetchurl,
  makeWrapper,
  jq,
  addDriverRunpath,
  stdenv,
  vulkan-loader,
  zlib,
  openssl,
}:

let
  version = "0.3.47";

  cliSrc = fetchurl {
    url = "https://github.com/magnitudedev/magnitude/releases/download/%40magnitudedev/cli%40${version}/magnitude-cli-only-linux-x64-gnu.tar.gz";
    hash = "sha256-SLuN+jFfzbH5HWtpH86PS/cj4HC24FWhxXDD0myZbvg=";
  };

  icnSrc = fetchurl {
    url = "https://github.com/magnitudedev/magnitude/releases/download/%40magnitudedev/cli%40${version}/magnitude-icn-base-linux-x64-gnu.tar.gz";
    hash = "sha256-rJmigN0lEFWGWC0RcHrj3Iv3P0dHTwM5kCo5mZnv338=";
  };

  runtimeLibs = [
    stdenv.cc.cc.lib
    vulkan-loader
    zlib
    openssl
  ];

  driverLibPath = "${addDriverRunpath.driverLink}/lib";
in
stdenvNoCC.mkDerivation {
  pname = "magnitude";
  inherit version;

  dontUnpack = true;
  # Bun single-file executables append their payload to the ELF; stripping or patchelf breaks them.
  dontFixup = true;

  nativeBuildInputs = [
    makeWrapper
    jq
  ];

  installPhase = /* bash */ ''
    runHook preInstall

    local base="$out/libexec/magnitude"
    local cli_dir="$base/cli/${version}"
    local inference_dir="$base/inference"
    local lib_path="${lib.makeLibraryPath runtimeLibs}:${driverLibPath}:$inference_dir/runtime"

    install --directory "$cli_dir" "$inference_dir" "$out/bin"

    tar --extract --gzip --no-same-owner --file "${cliSrc}" --directory "$cli_dir"
    # Disables self-updates against the immutable Nix store.
    printf '{"format":"docker"}\n' > "$cli_dir/update-package.json"
    ln --symbolic "${version}" "$base/cli/current"

    tar --extract --gzip --no-same-owner --file "${icnSrc}" --directory "$inference_dir"
    ${stdenv.cc.bintools.dynamicLinker} --library-path "${lib.makeLibraryPath [ stdenv.cc.cc.lib ]}" \
      "$inference_dir/bin/magnitude-inference" version --json \
      | jq --compact-output '{schemaVersion: 1, nativeBuild: .native_build}' > "$inference_dir/installation.json"

    makeWrapper "$base/cli/current/magnitude" "$out/bin/magnitude" \
      --set-default MAGNITUDE_ICN_PATH "$inference_dir/installation.json" \
      --prefix NIX_LD_LIBRARY_PATH : "$lib_path"

    install -D --mode=0644 ${./magnitude.svg} "$out/share/icons/hicolor/scalable/apps/magnitude.svg"

    runHook postInstall
  '';

  meta = {
    description = "Local LLM inference engine and server with dynamic VRAM/RAM/SSD expert tiering";
    homepage = "https://magnitude.dev";
    changelog = "https://github.com/magnitudedev/magnitude/releases";
    license = [
      lib.licenses.asl20
      lib.licenses.unfreeRedistributable
    ];
    mainProgram = "magnitude";
    platforms = [ "x86_64-linux" ];
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
}
