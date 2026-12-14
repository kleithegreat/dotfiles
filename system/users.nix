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
      StreamLocalBindUnlink = true;
      AcceptEnv = [ "COLORTERM" "DESKTOPCTL_SCHEME" ];
    };
  };

  programs.ssh.extraConfig = ''
    # Trusted hosts get the local UX bridge (browser open + clipboard); scoped off Host *
    # so untrusted servers cannot read the clipboard and git hosts emit no forwarding warnings.
    Host nixos-desktop nixos-laptop prodesk* gmktec 192.168.8.* *.ts.net
      RemoteForward .cache/desktopctl-bridge.sock /run/user/%i/desktopctl-bridge.sock

    Host *
      ControlMaster auto
      ControlPath /run/user/%i/ssh-cm-%C
      ControlPersist 10m
      ServerAliveInterval 15
      ServerAliveCountMax 3
      SendEnv COLORTERM
      # System ssh_config does not expand ~; %d is the invoking user's home.
      Include %d/.config/ssh/theme.conf
  '';

  # Editors fetch generic-linux binaries: Zed's language servers, Antigravity's
  # `agy` backend, and the remote servers VS Code and Zed push over SSH.
  programs.nix-ld.enable = true;
}
