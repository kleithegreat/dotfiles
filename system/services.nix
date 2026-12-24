{ config, lib, pkgs, ... }:

{
  # desktopctl writes the greeter's theme here, since SDDM cannot read the 0700 home ([[theming]]).
  systemd.tmpfiles.rules = [
    "d ${pkgs.sddm-theme.themeDir} 0755 kevin ${config.users.users.kevin.group} - -"
  ];

  security.pki.certificateFiles = [
    ../certs/homelab-ca.crt
  ];

  networking.nftables.enable = true;
  networking.firewall = {
    allowedTCPPortRanges = [{ from = 1714; to = 1764; }];
    allowedUDPPorts = [ 5353 ];
    allowedUDPPortRanges = [{ from = 1714; to = 1764; }];
  };

  xdg.portal = {
    enable = true;
    extraPortals = [
      config.programs.hyprland.portalPackage
      pkgs.xdg-desktop-portal-gtk
    ];
    config.common = {
      default = [ "hyprland" "gtk" ];
      "org.freedesktop.impl.portal.FileChooser" = [ "gtk" ];
    };
  };

  services.displayManager.sddm = {
    enable = true;
    wayland.enable = true;
    # Weston's kiosk shell piles every per-output greeter onto one display.
    wayland.compositor = "kwin";
    # Hyprland's max bpc, so switching to and from the greeter never modesets (docs/hyprland.md).
    settings.General.GreeterEnvironment = "KWIN_DRM_PREFER_COLOR_DEPTH=24";
    theme = "desktopctl";
  };
  # Wipe the boot log off VT 1 before SDDM's greeter briefly shows it.
  systemd.services.display-manager.serviceConfig = {
    TTYPath = "/dev/tty1";
    TTYVTDisallocate = true;
  };

  services.upower.enable = true;
  services.power-profiles-daemon.enable = true;
  services.owly.enable = true;
  # owly powers the adapter up for a send and back down after.
  hardware.bluetooth = {
    enable = true;
    powerOnBoot = false;
    # The AirPods card's advertisement monitor is experimental in BlueZ ([[airpods]]).
    settings.General = {
      Experimental = true;
      # Nothing registers a pairing agent, without which the adapter will not bond ([[airpods]]).
      AlwaysPairable = true;
    };
  };

  # The stock unit would also trim the Windows NVMe's EFI partition.
  systemd.services.fstrim.serviceConfig.ExecStart = [
    ""
    "${lib.getExe' pkgs.util-linux "fstrim"} --verbose /"
  ];

  services.pipewire = {
    enable = true;
    package = pkgs.optimized.pipewire;
    alsa.enable = true;
    pulse.enable = true;
    wireplumber = {
      enable = true;
      package = pkgs.optimized.wireplumber;
    };
  };
  security.rtkit.enable = true;
  # On with any graphical desktop; nothing here uses TTS, and mbrola's voices are ~650 MiB.
  services.speechd.enable = false;

  virtualisation.podman = {
    enable = true;
    dockerCompat = true;
    defaultNetwork.settings.dns_enabled = true;
  };
  virtualisation.libvirtd = {
    enable = true;
    qemu = {
      package = pkgs.qemu_kvm;
      swtpm.enable = true;
    };
  };
  # Socket-activated only; there are no guests to resume at boot.
  systemd.services.libvirtd.wantedBy = lib.mkForce [ ];
  systemd.services.libvirt-guests.wantedBy = lib.mkForce [ "libvirtd.service" ];
  programs.virt-manager.enable = true;

  location.provider = "geoclue2";
  services.geoclue2 = {
    enable = true;
    enableDemoAgent = true;
    appConfig.where-am-i = {
      isAllowed = true;
      isSystem = false;
    };
  };
  # The module's geoclue.conf has no `[ip]` section, which disables the IP source.
  environment.etc."geoclue/conf.d/50-ip.conf".text = lib.generators.toINI { } {
    ip = {
      enable = true;
      method = "ichnaea";
    };
  };
  systemd.services.geoclue.restartTriggers = [
    config.environment.etc."geoclue/conf.d/50-ip.conf".source
  ];
  services.tailscale = {
    enable = true;
    extraSetFlags = [ "--operator=kevin" ];
  };
  # wgengine teardown races can otherwise eat most of the 90s stop timeout.
  systemd.services.tailscaled.serviceConfig.TimeoutStopSec = "15s";
  services.mullvad-vpn = {
    enable = true;
    gui.enable = true;
  };

  services.gnome.gnome-keyring.enable = true;
  # gcr's agent for every PAM login; pam_env runs before pam_systemd, so name the uid.
  environment.sessionVariables.SSH_AUTH_SOCK = "/run/user/${toString config.users.users.kevin.uid}/gcr/ssh";
  # SDDM includes `login`, which carries pam_gnome_keyring for both.
  security.pam.services.login.enableGnomeKeyring = true;
  security.pam.services.hyprlock.enableGnomeKeyring = true;
  security.pam.services.passwd.enableGnomeKeyring = true;

  services.gvfs.enable = true;
  programs.dconf.enable = true;
  programs.partition-manager.enable = true;

  environment.systemPackages = [
    # SDDM discovers themes under /run/current-system/sw/share/sddm/themes (systemPackages), not extraPackages.
    pkgs.sddm-theme
    pkgs.bitwarden-desktop
  ];
}
