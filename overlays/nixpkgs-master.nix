# Releases that reach master first; a repo-local npm pin broke against the moving builder.
{ nixpkgs-master }:

final: _prev: {
  antigravity-cli = final.callPackage "${nixpkgs-master}/pkgs/by-name/an/antigravity-cli/package.nix" { };
  claude-code = final.callPackage "${nixpkgs-master}/pkgs/by-name/cl/claude-code/package.nix" { };
  codex = final.callPackage "${nixpkgs-master}/pkgs/by-name/co/codex/package.nix" { };
  opencode = final.callPackage "${nixpkgs-master}/pkgs/by-name/op/opencode/package.nix" { };
  pi-coding-agent = final.callPackage "${nixpkgs-master}/pkgs/by-name/pi/pi-coding-agent/package.nix" { };
  t3code = final.callPackage "${nixpkgs-master}/pkgs/by-name/t3/t3code/package.nix" { };
}
