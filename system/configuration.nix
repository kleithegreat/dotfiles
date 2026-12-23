{ config, lib, pkgs, host, inputs, ... }:

let
  # Exactly what either closure asks for; `cuda_compat` is a probe and stays refused.
  allowedUnfreePackageNames = [
    # Applications — home.packages
    "antigravity-cli"
    "antigravity-ide"
    "apple_cursor"
    "bambu-studio"
    "claude-code"
    "copilot-language-server"
    "dd-cli"
    "discord"
    "discord-unwrapped"
    "magnitude"
    "obsidian"
    "slack"
    "spotify"
    "srbminer"
    "unrar"
    "vscode"
    "zoom"

    # Steam
    "steam"
    "steam-unwrapped"

    # Fonts — fonts.packages
    "comic-code"
    "sf-pro"
    "symbola"
    "tx-02"

    # NVIDIA driver and tools — hardware.nvidia
    "gpu-unlock-firmware"
    "nvidia-settings"
    "nvidia-x11"

    # CUDA userspace — comfyui -> torch
    "cccl"
    "cuda-bindings"
    "cuda_crt"
    "cuda_cudart"
    "cuda_cupti"
    "cuda_nvcc"
    "cuda_nvml_dev"
    "cuda_nvrtc"
    "cuda_nvtx"
    "cuda_profiler_api"
    "cudnn"
    "libcublas"
    "libcufft"
    "libcufile"
    "libcurand"
    "libcusolver"
    "libcusparse"
    "libcusparse_lt"
    "libnvfatbin"
    "libnvjitlink"
    "libnvshmem"
    "libnvvm"
    "torch"
    "triton"
  ];
  allowedUnfree = lib.attrsets.genAttrs allowedUnfreePackageNames (_: true);
in
{
  imports = [
    ./users.nix
    ./services.nix
    # ./ableton-live.nix
    inputs.owly.nixosModules.default
  ];

  # ── Boot & kernel ────────────────────────────────────────────
  boot.tmp.useTmpfs = true;
  boot.kernelParams = [
    "vt.global_cursor_default=0"
    "mitigations=off"
    "transparent_hugepage=madvise"
  ];
  boot.kernelModules = [
    "kvm-intel"
    # The sysctls below would autoload these behind every pending driver probe.
    "tcp_bbr"
    "sch_fq"
  ];
  # Interim: drops nixpkgs' eager nvidia_uvm, which udev now loads; see docs/nvidia.md.
  environment.etc."modules-load.d/nixos.conf".source = lib.mkForce (
    config.boot.kernelModules
    |> lib.lists.remove "nvidia_uvm"
    |> lib.strings.concatLines
    |> pkgs.writeText "nixos.conf"
  );
  boot.loader.timeout = 2;
  boot.loader.grub = {
    enable = true;
    efiSupport = true;
    device = "nodev";
    useOSProber = false; # other EFI installs are chainloaded explicitly below, never discovered
    memtest86.enable = true;
    extraEntries = ''
      menuentry "Windows Boot Manager" {
        search --set=root --file /EFI/Microsoft/Boot/bootmgfw.efi
        chainloader /EFI/Microsoft/Boot/bootmgfw.efi
      }
      menuentry "UEFI Firmware Settings" {
        fwsetup
      }
    '';
  };
  boot.loader.efi = {
    canTouchEfiVariables = true;
    efiSysMountPoint = "/boot/efi";
  };
  # Every root is plain ext4: stage 1 carries no TPM2, FIDO2, LVM or bcache stack.
  boot.initrd.systemd.tpm2.enable = false;
  boot.initrd.systemd.fido2.enable = false;
  services.lvm.enable = false;
  boot.bcache.enable = false;
  boot.kernel.sysctl = {
    "kernel.sched_autogroup_enabled" = 1;
    "net.core.default_qdisc" = "fq";
    "net.ipv4.tcp_congestion_control" = "bbr";
    # zram-only swap: swapping is cheaper than dropping page cache.
    "vm.swappiness" = 180;
  };
  fileSystems."/".fsType = "ext4";
  fileSystems."/boot/efi" = {
    fsType = "vfat";
    options = [ "fmask=0077" "dmask=0077" "noauto" "x-systemd.automount" ];
  };
  zramSwap = {
    enable = true;
    memoryPercent = 100;
  };

  systemd.services.mglru-tuning = {
    description = "Apply physical-host MGLRU tuning";
    wantedBy = [ "multi-user.target" ];
    after = [ "local-fs.target" ];
    serviceConfig = {
      Type = "oneshot";
      RemainAfterExit = true;
    };
    script = /* bash */ ''
      if [ -w /sys/kernel/mm/lru_gen/enabled ]; then
        printf 'y' > /sys/kernel/mm/lru_gen/enabled
      fi

      if [ -w /sys/kernel/mm/lru_gen/min_ttl_ms ]; then
        printf '1000' > /sys/kernel/mm/lru_gen/min_ttl_ms
      fi
    '';
  };

  systemd.services.kernel-oom-notifier = {
    description = "Notify the desktop session about kernel OOM kills";
    wantedBy = [ "multi-user.target" ];
    after = [ "systemd-journald.service" ];
    serviceConfig = {
      ExecStart = lib.getExe pkgs.kernel-oom-notifier;
      Restart = "always";
      RestartSec = "2s";
    };
  };

  nix.settings = {
    experimental-features = [ "nix-command" "flakes" "pipe-operators" ];
    # Without it nix ignores the flake's `nixConfig` as untrusted.
    trusted-users = [ "root" "@wheel" ];
    system-features = lib.mkIf pkgs.optimize.enabled (lib.mkAfter [ pkgs.optimize.hostFeature ]);
    auto-optimise-store = true;
    # autolith's binary cache; it re-serves its crane build inputs under nix-community's signature.
    substituters = [ "https://symbolics.cachix.org" ];
    trusted-public-keys = [
      "symbolics.cachix.org-1:Wdgpxequ4fzP4FAckIf4MqMG9OpNxWz6CttNwiGf4AI="
      "nix-community.cachix.org-1:mB9FSh9qf2dCimDSUo8Zy7bkq5CX+/rkCWyvRCYg3Fs="
    ];
  };
  # Off the tmpfs /tmp, where CUDA builds OOM; no age, since survivors are `--keep-failed` trees.
  systemd.services.nix-daemon.environment.TMPDIR = "/var/tmp/nix-daemon";
  # Builders inherit the score, so the kernel and oomd kill builds before the session.
  systemd.services.nix-daemon.serviceConfig = {
    OOMScoreAdjust = 1000;
    ManagedOOMMemoryPressure = "kill";
    ManagedOOMMemoryPressureLimit = "50%";
  };
  systemd.tmpfiles.rules = [ "d /var/tmp/nix-daemon 0755 root root -" ];
  nix.gc = {
    automatic = true;
    dates = "weekly";
    options = "--delete-older-than 30d";
  };
  services.journald.settings.Journal = {
    SystemMaxUse = "500M";
    MaxRetentionSec = "1month";
  };
  systemd.coredump.settings.Coredump.MaxUse = "1G";
  nix.registry = {
    nixpkgs.flake = inputs.nixpkgs;
    hyprland.flake = inputs.hyprland;
  };
  nixpkgs.config.allowUnfreePredicate = pkg:
    allowedUnfree ? ${lib.getName pkg};
  # Both hosts are sm_86; widening this OOMs libnvshmem (docs/nvidia.md).
  nixpkgs.config.cudaCapabilities = [ "8.6" ];

  networking.hostName = host.name;
  networking.useDHCP = lib.mkDefault true;
  networking.networkmanager.enable = true;
  # iwlwifi powersave measured 30% loss and up to 1.2s RTT to the first hop on an idle link.
  networking.networkmanager.wifi.powersave = false;

  hardware.enableRedistributableFirmware = true;
  hardware.graphics.enable = true;
  hardware.i2c.enable = true;
  # The tray process is owned by Hyprland autostart, not `userService`.
  programs.solaar.enable = true;
  hardware.cpu.intel.updateMicrocode =
    lib.mkDefault config.hardware.enableRedistributableFirmware;

  # What Mission Center's inert "Run Additional Setup" would install; see docs/nix.md.
  security.wrappers.nethogs = {
    owner = "root";
    group = "root";
    capabilities = "cap_net_admin,cap_net_raw,cap_dac_read_search,cap_sys_ptrace+ep";
    source = lib.getExe pkgs.nethogs;
  };

  # Re-opens energy_uj, which the kernel closed against PLATYPUS.
  services.udev.extraRules = /* udev */ ''
    SUBSYSTEM=="powercap", KERNEL=="intel-rapl*", RUN+="${lib.getExe' pkgs.coreutils "chmod"} a+r /sys%p/energy_uj"
  '';

  programs.steam = {
    enable = true;
    remotePlay.openFirewall = true;
    localNetworkGameTransfers.openFirewall = true;
    extest.enable = true;
  };

  # ── Qt ───────────────────────────────────────────────────────
  # KDE's platform theme makes kdeglobals the one input every Qt app reads (docs/theming.md).
  qt = {
    enable = true;
    platformTheme = "kde";
  };
  environment.pathsToLink = [ "/share/union" ];
  environment.variables = {
    # Union picks its Plasma platform plugin only on a KDE session.
    UNION_FORCE_PLATFORM = "plasma";
    # Its cache is validated by mtime, and every store mtime is equal.
    UNION_DISABLE_STYLE_CACHE = "1";
  };

  # ── Hyprland ─────────────────────────────────────────────────
  programs.hyprland = {
    enable = true;
    package = pkgs.hypr.hyprland;
    portalPackage = pkgs.hypr.portal;
  };

  # The kernel closes the event socket however Hyprland ends, which ends the session.
  systemd.user.services."hyprland-session@" = {
    description = "Hyprland instance %i";
    bindsTo = [ "graphical-session.target" ];
    before = [ "graphical-session.target" ];
    unitConfig.PropagatesStopTo = [ "graphical-session.target" ];
    serviceConfig = {
      ExecStart = "${lib.getExe pkgs.socat} -u UNIX-CONNECT:%t/hypr/%i/.socket2.sock STDOUT";
      StandardOutput = "null";
    };
  };

  programs.hyprlock.enable = true;
  # hypridle.conf calls desktopctl.
  systemd.user.services.hypridle.path = [ pkgs.optimized.desktopctl ];

  # ── Fonts ────────────────────────────────────────────────────
  fonts.packages = with pkgs; [
    nerd-fonts.jetbrains-mono
    nerd-fonts.fira-code
    nerd-fonts.recursive-mono
    nerd-fonts.commit-mono
    cozette-nerd-font
    comic-code
    tx-02
    overpass
    geist-font
    ibm-plex
    rubik
    noto-fonts
    cantarell-fonts
    source-sans
    sf-pro
    noto-fonts-cjk-sans
    noto-fonts-color-emoji
    roboto
    dejavu_fonts
    symbola
  ];

  fonts.fontconfig = {
    subpixel.rgba = "rgb";
    localConf = ''
  <?xml version='1.0'?>
  <!DOCTYPE fontconfig SYSTEM 'urn:fontconfig:fonts.dtd'>
  <fontconfig>
    <!-- Otherwise generic "SF Pro" resolves to the soft variable catch-all face. -->
    <match target="pattern">
      <test name="family" qual="any">
        <string>SF Pro</string>
      </test>
      <edit name="family" mode="prepend" binding="strong">
        <string>SF Pro Text</string>
      </edit>
    </match>
    <!-- Cozette is a pixel font: use its 1-bit EBDT strikes and drop RGB subpixel filtering so 1px strokes stay monochrome-sharp. -->
    <match target="font">
      <test name="family" compare="contains">
        <string>CozetteVector Nerd Font</string>
      </test>
      <edit name="rgba" mode="assign">
        <const>none</const>
      </edit>
      <edit name="embeddedbitmap" mode="assign">
        <bool>true</bool>
      </edit>
    </match>
  </fontconfig>
    '';
  };

  environment.sessionVariables.NIXOS_OZONE_WL = "1";
  environment.sessionVariables.HYPR_PLUGIN_DIR = pkgs.hypr.pluginDir;

  documentation.dev.enable = true;

  time.timeZone = "America/New_York";
  i18n.defaultLocale = "en_US.UTF-8";

  environment.systemPackages = with pkgs; [
    vim
    wget
    curl
    cifs-utils
    ntfs3g
    dosfstools
    kdePackages.union
  ];

  system.stateVersion = "25.05";
}
