{ pkgs, ... }:

{
  boot.kernelModules = [ "ntsync" ];
  home-manager.users.kevin.home.packages = [ pkgs.ableton-wine ];
}
