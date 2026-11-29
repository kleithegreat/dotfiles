{ config, lib, pkgs, ... }:

{
  programs.zsh.enable = true;

  users.users.kevin = {
    isNormalUser = true;
    uid = 1000;
    extraGroups = [
      "wheel"
      "networkmanager"
      "video"
      "render"
      "i2c"
      "libvirtd"
      "lp"
    ];
    initialPassword = "changeme";
    shell = pkgs.zsh;
  };

  # Home Manager must finish before kevin's session starts, not before the greeter.
  systemd.services.home-manager-kevin.before =
    lib.mkForce [ "user@${toString config.users.users.kevin.uid}.service" ];

  services.openssh = {
    enable = lib.mkDefault true;
    settings = {
      PasswordAuthentication = false;
      KbdInteractiveAuthentication = false;
      AcceptEnv = [ "COLORTERM" "DESKTOPCTL_SCHEME" ];
    };
  };

  programs.ssh.extraConfig = ''
    Host *
      SendEnv COLORTERM
      # System ssh_config does not expand ~; %d is the invoking user's home.
      Include %d/.config/ssh/theme.conf
  '';

  # Editors fetch generic-linux binaries: Zed's language servers, Antigravity's
  # `agy` backend, and the remote servers VS Code and Zed push over SSH.
  programs.nix-ld.enable = true;
}
