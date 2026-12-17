{ inputs }:

final: prev: {
  # Remote SSH file drop and Ctrl+Shift+V image-paste fallback (docs/desktopctl.md).
  alacritty = prev.alacritty.overrideAttrs (old: {
    patches = (old.patches or [ ]) ++ [ ../patches/alacritty/ssh-bridge-drop-and-image-paste.patch ];
  });
  bend2-lsp = final.callPackage ../pkgs/bend2-lsp { };
  bambu-studio = final.callPackage ../pkgs/bambu-studio {
    upstreamBambuStudio = prev.bambu-studio;
  };
  comic-code = final.callPackage ../pkgs/comic-code { };
  comfyui = final.callPackage ../pkgs/comfyui { upstreamComfyui = prev.comfyui; };
  cozette-nerd-font = final.callPackage ../pkgs/cozette-nerd-font { };
  ctx = final.callPackage ../pkgs/ctx { };
  dd-cli = final.callPackage ../pkgs/dd-cli { };
  desktopctl = final.callPackage ../desktopctl {
    inherit (inputs) owly;
    craneLib = inputs.crane.mkLib final;
  };
  helium = final.callPackage ../pkgs/helium { };
  # A field code cannot survive the dispatch string; see docs/hyprland.md.
  hypr-exec = final.writeShellScriptBin "hypr-exec" /* bash */ ''
    set -o errexit
    set -o nounset
    set -o pipefail

    cmd=$(printf '%q ' "$@")
    hyprctl dispatch "hl.dsp.exec_cmd([==[$cmd]==])"
  '';
  kernel-oom-notifier = final.callPackage ../pkgs/kernel-oom-notifier { };
  kernelPackagesExtensions = prev.kernelPackagesExtensions ++ [
    (kfinal: kprev: { gpu-unlock = kfinal.callPackage ../pkgs/gpu-unlock { }; })
  ];
  laptop-panel-edid = final.callPackage ../pkgs/laptop-panel-edid { };
  linux-devmgmt = final.callPackage ../pkgs/linux-devmgmt { };
  mactahoe-icon-theme = final.callPackage ../pkgs/mactahoe-icon-theme { };
  magnitude = final.callPackage ../pkgs/magnitude { };
  kdePackages = prev.kdePackages.overrideScope (kfinal: kprev: {
    union = kprev.union.overrideAttrs (old: {
      patches = (old.patches or [ ]) ++ [
        ../patches/union/class-palettes-keep-styled-text.patch
        ../patches/union/highlight-only-the-default-button.patch
        ../patches/union/item-views-hint-inactive.patch
        ../patches/union/progress-groove-leaves-room-for-label.patch
      ];
    });
  });
  # Shell-parent launcher (docs/nix.md).
  lmstudio = prev.lmstudio.overrideAttrs (finalAttrs: old: {
    version = "0.4.31-1";
    __intentionallyOverridingVersion = true;
    src = final.fetchurl {
      url = "https://installers.lmstudio.ai/linux/x64/${finalAttrs.version}/LM-Studio-${finalAttrs.version}-x64.AppImage";
      hash = "sha256-Dov7eO1sDRkP/rhXQR0Jr4Bm8ofZHP8EN8hrdBqUbvs=";
    };
    extraInstallCommands = old.extraInstallCommands + /* bash */ ''
      install -D --mode=755 /dev/stdin $out/bin/lm-studio-desktop <<EOF
      #!${final.runtimeShell}
      "$out/bin/lm-studio" "\$@"
      EOF
      substituteInPlace $out/share/applications/ai.elementlabs.lmstudio.desktop \
        --replace-fail 'Exec=lm-studio %U' "Exec=$out/bin/lm-studio-desktop %U"
    '';
  });
  lmstudio-magnitude = final.callPackage ../pkgs/lmstudio-magnitude { };
  neuwaita = final.callPackage ../pkgs/neuwaita { };
  srbminer = final.callPackage ../pkgs/srbminer { };
  # kdePackages.sddm wraps this scope's sddm; the patch keeps a greeter after TerminateSession (docs/hyprland.md).
  qt6Packages = prev.qt6Packages.overrideScope (qfinal: qprev: {
    sddm-unwrapped = qprev.sddm-unwrapped.overrideAttrs (old: {
      patches = (old.patches or [ ]) ++ [ ../patches/sddm/sddm-helper-signal-is-not-auth-error.patch ];
    });
  });
  sddm-theme = final.callPackage ../pkgs/sddm-theme { };
  sf-pro = final.callPackage ../pkgs/sf-pro { };
  snappy-switcher = final.callPackage ../pkgs/snappy-switcher { };
  tree-sitter-bend2 = final.callPackage ../pkgs/tree-sitter-bend2 { };
  tx-02 = final.callPackage ../pkgs/tx-02 { };
  union-style = final.callPackage ../pkgs/union-style { };
  inherit (inputs) wallpapers;
  zsh-share-only = final.runCommand "zsh-share-only" { } /* bash */ ''
    mkdir --parents "$out/share"
    ln --symbolic ${final.zsh}/share/zsh "$out/share/zsh"
  '';
}
