# Plugins must build against this same patched compositor, or the ABI check rejects them.
{ inputs }:

final: _prev:
let
  system = final.stdenv.hostPlatform.system;

  appendPatches = patches: drv:
    drv.overrideAttrs (old: {
      patches = (old.patches or []) ++ patches;
    });

  guiutils =
    inputs.hyprland.inputs.hyprland-guiutils.packages.${system}.hyprland-guiutils.overrideAttrs (old: {
      buildInputs = (old.buildInputs or []) ++ [ final.pango ];
      preConfigure = (old.preConfigure or "") + /* bash */ ''
        export NIX_CFLAGS_COMPILE="$NIX_CFLAGS_COMPILE $(pkg-config --cflags pango)"
      '';
    });

  hyprland = final.optimize.cc (
    appendPatches [
      ../patches/hyprland/hyprland-floating-top-decoration-rounding.patch
      ../patches/hyprland/hyprland-refocus-stays-on-visible-workspace.patch
    ] (inputs.hyprland.packages.${system}.hyprland.override {
      hyprland-guiutils = guiutils;
    })
  );

  pluginHelpers = final.callPackage
    "${inputs.nixpkgs}/pkgs/applications/window-managers/hyprwm/hyprland-plugins/default.nix"
    {
      inherit hyprland;
    };

  upstreamPlugins = inputs.hyprland-plugins.packages.${system};

  hyprexpo = final.optimize.cc (final.callPackage ../pkgs/hyprland-plugins/hyprexpo {
    inherit hyprland;
    hyprlandPlugins = pluginHelpers;
  });
in
{
  hypr = {
    inherit hyprland hyprexpo;

    portal = final.optimize.cc (
      (inputs.hyprland.packages.${system}.xdg-desktop-portal-hyprland.override {
        pipewire = final.optimized.pipewire;
      }).overrideAttrs {
        # Upstream keeps its debug info, which holds GCC in the closure.
        dontStrip = false;
      }
    );

    pluginDir = final.symlinkJoin {
      name = "hyprland-plugins";
      paths = [
        (final.optimize.cc (upstreamPlugins.hyprbars.override {
          inherit hyprland;
          hyprlandPlugins = pluginHelpers;
        }))
        hyprexpo
      ];
    };
  };
}
