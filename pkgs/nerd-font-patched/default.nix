{ stdenvNoCC, nerd-font-patcher }:

# Patches every font the caller's `buildPhase` leaves in `prepared/`, in both the
# proportional-icon and the `Mono` variants.
{ format, nativeBuildInputs ? [ ], ... }@args:

let
  extension = {
    opentype = "otf";
    truetype = "ttf";
  }.${format};
in
stdenvNoCC.mkDerivation (removeAttrs args [ "format" ] // {
  dontUnpack = true;
  nativeBuildInputs = nativeBuildInputs ++ [ nerd-font-patcher ];

  preBuild = /* bash */ ''
    export HOME="$TMPDIR"
    mkdir --parents prepared patched
  '';

  preInstall = /* bash */ ''
    for variant in "" --mono; do
      printf '%s\0' prepared/*.${extension} | xargs --null --max-procs="$NIX_BUILD_CORES" --max-args=1 \
        nerd-font-patcher --complete $variant --no-progressbars --quiet --outputdir patched
    done
  '';

  installPhase = /* bash */ ''
    runHook preInstall
    install -D --mode=0644 --target-directory="$out/share/fonts/${format}" patched/*.${extension}
    runHook postInstall
  '';
})
