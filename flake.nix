{
  description = "Kevin's NixOS configuration";

  # Honoured only for trusted users; see docs/nix.md before the first rebuild.
  nixConfig = {
    experimental-features = [
      "flakes"
      "nix-command"
      "pipe-operators"
    ];

    http-connections = 50;
    show-trace = true;
    warn-dirty = false;
  };

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    nixpkgs-master.url = "github:NixOS/nixpkgs/master";
    home-manager = {
      url = "github:nix-community/home-manager/master";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    hyprland = {
      url = "github:hyprwm/Hyprland/v0.57.2";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    hyprland-plugins = {
      url = "github:hyprwm/hyprland-plugins/v0.57.0";
      inputs.hyprland.follows = "hyprland";
    };
    ableton-linux = {
      url = "github:shibco/ableton-linux";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    spicetify-nix = {
      url = "github:Gerg-L/spicetify-nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    crane.url = "github:ipetkov/crane";
    owly = {
      url = "github:t4t5/owly";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    # No follows: symbolics.cachix.org builds against its own pins.
    autolith.url = "github:lambda-symbolics/autolith";
    moneymachine = {
      url = "git+file:///home/kevin/repos/moneymachine";
    };
    wallpapers = {
      url = "git+file:///home/kevin/repos/wallpapers";
      flake = false;
    };
  };

  outputs =
    inputs:
    let
      lib = inputs.nixpkgs.lib;

      inherit (lib.attrsets) mapAttrs;

      system = "x86_64-linux";

      hosts = {
        desktop.nativeOptimizations = true;
        laptop.nativeOptimizations = true;
      };

      nixosHost =
        name: cfg:
        let
          host = cfg // { inherit name system; };
        in
        lib.nixosSystem {
          inherit system;

          specialArgs = { inherit host inputs; };

          modules = [
            ./system/configuration.nix
            ./hosts/${name}/system.nix
            inputs.home-manager.nixosModules.home-manager

            {
              # Order matters: native-optimized reads desktopctl from local-packages.
              nixpkgs.overlays = [
                inputs.self.overlays.default
                (final: _prev: {
                  ableton-wine = inputs.ableton-linux.packages.${final.stdenv.hostPlatform.system}.default;
                  autolith = inputs.autolith.packages.${final.stdenv.hostPlatform.system}.default;
                })
                (import ./overlays/hyprland.nix { inherit inputs; })
                (import ./overlays/native-optimized.nix { inherit lib host; })
              ];

              home-manager.useGlobalPkgs = true;
              home-manager.useUserPackages = true;
              home-manager.backupFileExtension = "bak";
              home-manager.sharedModules = [ inputs.spicetify-nix.homeManagerModules.spicetify ];
              home-manager.users.kevin = import ./home;
              home-manager.extraSpecialArgs = {
                dotfilesPath = inputs.self;
                inherit host;
              };
            }
          ];
        };
    in
    {
      # Host-independent packages only.
      overlays.default =
        final: prev:
        import ./overlays/local-packages.nix { inherit inputs; } final prev
        // import ./overlays/nixpkgs-master.nix { inherit (inputs) nixpkgs-master; } final prev;

      nixosConfigurations = hosts |> mapAttrs nixosHost;

      packages.${system} =
        let
          pkgs = import inputs.nixpkgs {
            inherit system;
            overlays = [ inputs.self.overlays.default ];
          };
        in
        {
          inherit (pkgs)
            desktopctl
            helium
            outdated
            snappy-switcher
            ;
        };

      devShells.${system}.default =
        let
          pkgs = import inputs.nixpkgs { inherit system; };
        in
        pkgs.mkShell {
          nativeBuildInputs = with pkgs; [
            cargo
            rustc
            rust-analyzer
            clippy
            rustfmt
            pkg-config
            sqlite
          ];
          # desktopctl builds owly-airdrop from the flake's own owly input.
          # The QML module metadata is for qmlls and qmllint; see docs/quickshell.md.
          shellHook = /* bash */ ''
            (
              shopt -s nullglob
              root="$(git rev-parse --show-toplevel)"
              ln --symbolic --force --no-dereference ${inputs.owly} "$root/desktopctl/.owly"

              mkdir --parents "$root/.qml-modules"
              ln --symbolic --force --no-dereference ../config/quickshell "$root/.qml-modules/qs"
              cd "$root/config/quickshell"
              printf '[General]\nimportPaths="%s"\n' "$root/.qml-modules" > .qmlls.ini
              find . -name qmldir -delete
              find . -type d | while read -r dir; do
                files=("$dir"/[A-Z]*.qml)
                (( ''${#files[@]} )) || continue
                {
                  echo "module qs$(tr / . <<< "''${dir#.}")"
                  for file in "''${files[@]}"; do
                    name="$(basename "$file" .qml)"
                    grep --quiet '^pragma Singleton' "$file" && printf 'singleton '
                    echo "$name 1.0 $name.qml"
                  done
                } > "$dir/qmldir"
              done
            )
          '';
        };
    };
}
