{
  lib,
  craneLib,
  makeWrapper,
  pkg-config,
  sqlite,
  coreutils,
  fontconfig,
  geoclue2-with-demo-agent,
  openssh,
  wl-clipboard,
  xdg-utils,
  runtimeShell,
  owly,
}:

let
  # `.owly` is the flake's owly input, so flake.lock is owly's only pin.
  common = {
    src = craneLib.cleanCargoSource ./.;
    strictDeps = true;
    nativeBuildInputs = [ pkg-config ];
    buildInputs = [ sqlite ];
    postUnpack = /* bash */ ''
      ln --symbolic ${owly} $sourceRoot/.owly
    '';
  };
in
craneLib.buildPackage (common // {
  cargoArtifacts = craneLib.buildDepsOnly common;

  nativeBuildInputs = common.nativeBuildInputs ++ [ makeWrapper ];

  postUnpack = common.postUnpack + /* bash */ ''
    cp --recursive ${../styling} $sourceRoot/../styling
  '';

  postInstall = /* bash */ ''
    # Theming data travels in the closure (docs/desktopctl.md).
    mkdir --parents "$out/share/desktopctl/styling"
    # Writable: crane rewrites every installed file to drop toolchain references.
    cp --recursive --no-preserve=mode \
      ../styling/colors ../styling/bases ../styling/state.json \
      "$out/share/desktopctl/styling/"

    wrapProgram "$out/bin/desktopctl" \
      --set-default DESKTOPCTL_DATA "$out/share/desktopctl/styling" \
      --prefix PATH : ${lib.makeBinPath [ coreutils fontconfig ]} \
      --prefix PATH : ${geoclue2-with-demo-agent}/libexec/geoclue-2.0/demos \
      --suffix PATH : ${lib.makeBinPath [ openssh wl-clipboard xdg-utils ]}

    mkdir --parents "$out/libexec/desktopctl/ssh-shims"
    for spec in "wl-paste:wl-paste" "wl-copy:wl-copy" "xdg-open:open"; do
      shim=''${spec%%:*}
      subcmd=''${spec##*:}
      install -D --mode=0755 /dev/stdin "$out/libexec/desktopctl/ssh-shims/$shim" <<EOF
#!${runtimeShell}
export DESKTOPCTL_SHIM_DIR="$out/libexec/desktopctl/ssh-shims"
exec "$out/bin/desktopctl" bridge "$subcmd" "\$@"
EOF
    done
  '';

  meta = {
    description = "Unified desktop daemon and CLI for the dotfiles desktop stack";
    mainProgram = "desktopctl";
    platforms = lib.platforms.linux;
  };
})
