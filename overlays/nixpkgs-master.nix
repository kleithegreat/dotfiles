# Releases that reach master first; a repo-local npm pin broke against the moving builder.
{ nixpkgs-master }:

final: _prev: {
  claude-code = final.callPackage "${nixpkgs-master}/pkgs/by-name/cl/claude-code/package.nix" { };
  t3code = final.callPackage "${nixpkgs-master}/pkgs/by-name/t3/t3code/package.nix" { };
}
