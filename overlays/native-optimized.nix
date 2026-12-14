# Host-native builds under `pkgs.optimized`; see docs/nix.md for what stays out.
{ lib, host }:

final: prev:
let
  inherit (lib.attrsets) optionalAttrs;
  inherit (lib.lists) filter unique;
  inherit (lib.strings) concatStringsSep;

  enabled = host.nativeOptimizations;
  hostFeature = "native-optimized-${host.name}";

  joinFlags = flags: flags |> filter (flag: flag != null && flag != "") |> concatStringsSep " ";

  # Existing flags live in `env` under structured attrs, top level otherwise.
  existingFlags =
    old: name:
    if (old.env or { }) ? ${name} then
      toString old.env.${name}
    else if old ? ${name} then
      toString old.${name}
    else
      null;

  optimizer =
    name: flags: drv:
    if !enabled then
      drv
    else
      drv.overrideAttrs (
        old:
        let
          merged = joinFlags [
            (existingFlags old name)
            (joinFlags flags)
          ];
          flagOverride =
            if old ? ${name} && !((old.env or { }) ? ${name}) then
              { ${name} = merged; }
            else
              { env = (old.env or { }) // { ${name} = merged; }; };
        in
        {
          requiredSystemFeatures = unique ((old.requiredSystemFeatures or [ ]) ++ [ hostFeature ]);
        }
        // flagOverride
        // optionalAttrs (old.cargoArtifacts or null != null) {
          # crane's prebuilt dependencies need the same flags, or cargo rebuilds them all.
          cargoArtifacts = optimizer name flags old.cargoArtifacts;
        }
      );

  optimize = {
    inherit enabled hostFeature;

    cc = optimizer "NIX_CFLAGS_COMPILE" [
      "-O3"
      "-march=native"
    ];

    rust = optimizer "RUSTFLAGS" [
      "-C"
      "target-cpu=native"
    ];
  };

  # Wired by hand, or the consumers below link a second, stock copy.
  pipewire = optimize.cc prev.pipewire;
  lsp-plugins = optimize.cc prev.lsp-plugins;
in
{
  inherit optimize;

  optimized = {
    inherit pipewire lsp-plugins;

    easyeffects = optimize.cc (prev.easyeffects.override { inherit pipewire lsp-plugins; });
    wireplumber = optimize.cc (prev.wireplumber.override { inherit pipewire; });
    p7zip = optimize.cc prev.p7zip;
    quickshell = optimize.cc (prev.quickshell.override { inherit pipewire; });

    ripgrep = optimize.rust prev.ripgrep;
    fd = optimize.rust prev.fd;
    desktopctl = optimize.rust prev.desktopctl;
    alacritty = optimize.rust prev.alacritty;
  };
}
