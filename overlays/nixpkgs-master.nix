# Releases that reach master first; a repo-local npm pin broke against the moving builder.
{ nixpkgs-master }:

final: prev: {
  anki = final.callPackage "${nixpkgs-master}/pkgs/by-name/an/anki/package.nix" { };
  antigravity-cli = final.callPackage "${nixpkgs-master}/pkgs/by-name/an/antigravity-cli/package.nix" { };
  claude-code = final.callPackage "${nixpkgs-master}/pkgs/by-name/cl/claude-code/package.nix" { };
  codex = final.callPackage "${nixpkgs-master}/pkgs/by-name/co/codex/package.nix" { };
  opencode = final.callPackage "${nixpkgs-master}/pkgs/by-name/op/opencode/package.nix" { };
  pi-coding-agent = final.callPackage "${nixpkgs-master}/pkgs/by-name/pi/pi-coding-agent/package.nix" { };
  solaar = prev.solaar.override {
    python3Packages = final.python3Packages.overrideScope (pyfinal: _: {
      hid-parser = pyfinal.callPackage "${nixpkgs-master}/pkgs/development/python-modules/hid-parser" { };
    });
  };
  t3code = final.callPackage "${nixpkgs-master}/pkgs/by-name/t3/t3code/package.nix" { };
}
