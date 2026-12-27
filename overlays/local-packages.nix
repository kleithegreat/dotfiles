{ inputs }:

final: prev:
let
  # opencv4Full adds VTK and OCR models for preview windows alone.
  withPlainOpencv = package: package.override (old: {
    python3 = old.python3.override {
      packageOverrides = _: pyprev: { opencv4Full = pyprev.opencv4; };
    };
  });
in
{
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
  howdy = withPlainOpencv prev.howdy;
  kernelPackagesExtensions = prev.kernelPackagesExtensions ++ [
    (kfinal: kprev: { gpu-unlock = kfinal.callPackage ../pkgs/gpu-unlock { }; })
  ];
  laptop-panel-edid = final.callPackage ../pkgs/laptop-panel-edid { };
  linux-devmgmt = final.callPackage ../pkgs/linux-devmgmt { };
  linux-enable-ir-emitter = withPlainOpencv prev.linux-enable-ir-emitter;
  mactahoe-icon-theme = final.callPackage ../pkgs/mactahoe-icon-theme { };
  magnitude = final.callPackage ../pkgs/magnitude { };
  magnitude-tray = final.callPackage ../pkgs/magnitude-tray { };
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
  nerd-font-patched = final.callPackage ../pkgs/nerd-font-patched { };
  neuwaita = final.callPackage ../pkgs/neuwaita { };
  outdated = final.callPackage ../pkgs/outdated { };
  pi-subagents = final.callPackage ../pkgs/pi-subagents { };
  # Windows opened while the shell starts keep their workspace (docs/quickshell.md).
  quickshell = prev.quickshell.overrideAttrs (old: {
    patches = (old.patches or [ ]) ++ [ ../patches/quickshell/hyprland-snapshot-never-deletes-workspaces.patch ];
  });
  srbminer = final.callPackage ../pkgs/srbminer { };
  # kdePackages.sddm wraps this scope's sddm; the patch keeps a greeter after TerminateSession (docs/hyprland.md).
  qt6Packages = prev.qt6Packages.overrideScope (qfinal: qprev: {
    sddm-unwrapped = qprev.sddm-unwrapped.overrideAttrs (old: {
      patches = (old.patches or [ ]) ++ [ ../patches/sddm/sddm-helper-signal-is-not-auth-error.patch ];
    });
  });
  # The one scheduler the laptop runs, out of the twenty-odd built together.
  scx-lavd = final.runCommand "scx-lavd" { passthru.schedulers = [ "scx_lavd" ]; } /* bash */ ''
    install -D --target-directory="$out/bin" ${final.lib.getExe' final.scx.rustscheds "scx_lavd"}
  '';
  sddm-theme = final.callPackage ../pkgs/sddm-theme { };
  sf-pro = final.callPackage ../pkgs/sf-pro { };
  snappy-switcher = final.callPackage ../pkgs/snappy-switcher { };
  tree-sitter-bend2 = final.callPackage ../pkgs/tree-sitter-bend2 { };
  tx-02 = final.callPackage ../pkgs/tx-02 { };
  union-style = final.callPackage ../pkgs/union-style { };
  inherit (inputs) wallpapers;
  vibe-desktop = final.callPackage ../pkgs/vibe-desktop { };
  zsh-share-only = final.runCommand "zsh-share-only" { } /* bash */ ''
    mkdir --parents "$out/share"
    ln --symbolic ${final.zsh}/share/zsh "$out/share/zsh"
  '';
}
