{ pkgs, ... }:

{
  # Settings stay with desktopctl's `zed` target ([[theming]]); only the wrapper's PATH is set here.
  programs.zed-editor = {
    enable = true;
    # Zed downloads most language servers itself; its nix extension only searches PATH.
    extraPackages = [ pkgs.nixd ];
  };
}
