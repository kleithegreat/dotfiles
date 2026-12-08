# Model-support releases reach master first; a repo-local npm pin broke against the moving builder.
{ nixpkgs-claude }:

final: _prev: {
  claude-code = final.callPackage "${nixpkgs-claude}/pkgs/by-name/cl/claude-code/package.nix" { };
}
