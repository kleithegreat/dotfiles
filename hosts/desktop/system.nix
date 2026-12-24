{ config, inputs, lib, pkgs, ... }:

let
  inherit (lib.strings) concatMapStringsSep concatStringsSep;

  homelabNodes = [
    { hostName = "192.168.8.229"; maxJobs = 2; speedFactor = 1; publicKey = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILiiPONFXceOnj/Beb2hlGsk6PUrr2fk0qy9ZD0z9DpM"; } # prodesk5, 6 cores
    { hostName = "192.168.8.153"; maxJobs = 2; speedFactor = 2; publicKey = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOob/yYh9OcZp82JqHi2p36lAzFZZad8EHL0gwKut4Sz"; } # gmktec, 8 cores, also runs game servers
    { hostName = "192.168.8.222"; maxJobs = 1; speedFactor = 1; publicKey = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAnCkztjTq/OoQg/oxm0W7wyx73rHtaJIVuzRnHu2+dh"; } # prodesk7, inside mmtest.slice
  ];
  homelabIps = map (n: n.hostName) homelabNodes;
  homelabIpSet = concatStringsSep ", " homelabIps;
  homelabTailscaleIps = [
    "100.85.166.28" # prodesk5
    "100.64.218.45" # gmktec
    "100.91.172.124" # prodesk7
  ];
  homelabTailscaleIpSet = concatStringsSep ", " homelabTailscaleIps;
  mirrorIps = homelabIps ++ homelabTailscaleIps;
  inherit (config.networking.networkmanager.ensureProfiles.profiles.homelab.connection) interface-name;
in
{
  boot.initrd.availableKernelModules = [ "xhci_pci" "ahci" "nvme" "usbhid" "usb_storage" "sd_mod" ];
  boot.kernel.sysctl = {
    "vm.dirty_ratio" = 10;
    "vm.dirty_background_ratio" = 5;
  };
  # Preserved VRAM must survive suspend, and /tmp is tmpfs; without it resumes garble.
  boot.extraModprobeConfig = ''
    options nvidia NVreg_TemporaryFilePath=/var/tmp
  '';

  # The i5-11400's blob alone; the full bundle is 15 MiB of every boot's initrd.
  hardware.cpu.intel.microcodePackage = pkgs.microcode-intel.overrideAttrs {
    preInstall = "find intel-ucode -type f ! -name 06-a7-01 -delete";
  };

  fileSystems."/".device = "/dev/disk/by-uuid/431cdfea-3583-453d-b2dd-9a46d01c4a33";
  fileSystems."/boot/efi".device = "/dev/disk/by-uuid/ECCF-6FDB";

  fileSystems."/mnt/shared" = {
    device = "/dev/disk/by-uuid/426244fd-2b88-4eae-81fe-3466fc631d43";
    fsType = "ext4";
    options = [ "nofail" "x-systemd.device-timeout=10s" ];
  };

  systemd.services.power-profiles-daemon.postStart = /* bash */ ''
    ${lib.getExe' config.services.power-profiles-daemon.package "powerprofilesctl"} set performance
  '';

  hardware.nvidia = {
    modesetting.enable = true;
    open = true;
    powerManagement.enable = true;
    # Held until the resume validation in TODO.md passes.
    powerManagement.kernelSuspendNotifier = false;
    # The module's own softdep must carry gpu_unlock and nvidia-uvm; see docs/nvidia.md.
    package = config.boot.kernelPackages.nvidiaPackages.stable.overrideAttrs (old: {
      passthru = old.passthru // {
        open = old.passthru.open.overrideAttrs (open: {
          patches = open.patches ++ [ ../../patches/nvidia/open-softdep-pre-gpu-unlock-post-nvidia-uvm.patch ];
        });
      };
    });
  };
  services.xserver.videoDrivers = [ "nvidia" ];
  # Without this the greeter starts on simpledrm, which the driver then removes; see docs/nvidia.md.
  services.udev.extraRules = /* udev */ ''
    SUBSYSTEM=="drm", ENV{DEVTYPE}=="drm_minor", KERNEL=="card[0-9]*", SUBSYSTEMS=="pci", DRIVERS=="nvidia", SYMLINK+="dri/nvidia-gpu", TAG+="systemd"
  '';
  systemd.services.display-manager = {
    wants = [ "dev-dri-nvidia\\x2dgpu.device" ];
    after = [ "dev-dri-nvidia\\x2dgpu.device" ];
  };

  # ── Tensor unlock ─────────────────────────────────────────────
  boot.extraModulePackages = [ config.boot.kernelPackages.gpu-unlock ];
  hardware.firmware = [ config.boot.kernelPackages.gpu-unlock.firmware ];
  # Only the opt-in lives here; the firmware must stay in the default system (docs/nvidia.md).
  specialisation.gpu-unlock.configuration = {
    boot.loader.grub.configurationName = "GPU unlock";
    boot.kernelParams = [ "gpu_unlock.targets=all" ];
  };

  # Freezing user sessions on suspend black-screens resume (nixpkgs #371058).
  systemd.services.systemd-suspend.environment.SYSTEMD_SLEEP_FREEZE_USER_SESSIONS = "false";

  environment.sessionVariables.__EGL_VENDOR_LIBRARY_FILENAMES =
    "/run/opengl-driver/share/glvnd/egl_vendor.d/10_nvidia.json:/run/opengl-driver/share/glvnd/egl_vendor.d/50_mesa.json";

  # ── GPU fans ──────────────────────────────────────────────────
  services.lact.enable = true;
  # Not `services.lact.settings`: lactd needs integer curve keys, which it can only emit as strings.
  environment.etc."lact/config.yaml".text = /* yaml */ ''
    version: 7
    daemon:
      log_level: info
      admin_group: wheel
    gpus:
      10DE:2206-10DE:1467-0000:01:00.0:
        fan_control_enabled: true
        fan_control_settings:
          mode: curve
          static_speed: 1.0
          temperature_key: GPU
          interval_ms: 500
          curve:
            50: 0.50
            60: 0.65
            70: 0.85
            75: 1.0
          spindown_delay_ms: 5000
          change_threshold: 2
          # Manual mode can't stop the fans; below this the vBIOS's zero-RPM idle takes over.
          auto_threshold: 45
  '';
  systemd.services.lactd.restartTriggers = [ config.environment.etc."lact/config.yaml".source ];

  # ── Location ──────────────────────────────────────────────────
  # Stationary: pinned, not geolocated (docs/sun-schedule.md). Ithaca, NY.
  environment.sessionVariables.DESKTOPCTL_LOCATION = "42.4440,-76.5019";

  # ── AirDrop ───────────────────────────────────────────────────
  # Keep the untested concurrent mode scoped to the AX200.
  services.owly.settings = {
    station = "wlp5s0";
    allow_untested = true;
  };
  environment.etc."owly/drivers.toml".text = /* toml */ ''
    [devices."8086:2723"]
    status = "untested"
    mode = "concurrent"
    channels = [6]
  '';

  # ── Heater ────────────────────────────────────────────────────
  # Wanted by nothing: the shell's Power pane starts and stops it.
  systemd.user.targets.heater.description = "Mine on the GPU and every core as a space heater";
  systemd.user.services = let
    account = "kevvinlei89@gmail.com/%H";
  in {
    heater-gpu = {
      description = "Mine Pearl on the GPU";
      partOf = [ "heater.target" ];
      requiredBy = [ "heater.target" ];
      serviceConfig = {
        # Compute-bound on purpose: a DAG coin fills the 10 GB card and starves the desktop of VRAM.
        # Without a TTY it prints nothing; the log file is the journal's only feed.
        ExecStart = "${lib.getExe pkgs.srbminer} --disable-cpu --algorithm pearlhash --pool prl-us.kryptex.network:7048 --wallet ${account} --log-file /dev/stdout";
        # Autotune results and compiled kernels land in the working directory.
        StateDirectory = "heater";
        WorkingDirectory = "%S/heater";
        Restart = "on-failure";
        RestartSec = 30;
      };
    };
    heater-cpu = {
      description = "Mine Monero on every core";
      partOf = [ "heater.target" ];
      requiredBy = [ "heater.target" ];
      serviceConfig = {
        ExecStart = "${lib.getExe pkgs.xmrig} --coin=XMR --url=xmr-us.kryptex.network:7029 --user=${account} --no-color";
        CPUSchedulingPolicy = "idle";
        Restart = "on-failure";
        RestartSec = 30;
      };
    };
  };

  # ── Remote builders ───────────────────────────────────────────
  # Homelab nodes build as the untrusted `nixremote` (Homelab role `nix-remote-builder`); this PC signs what they accept.
  nix.distributedBuilds = true;
  nix.settings.builders-use-substitutes = true;
  # nix key generate-secret --key-name desktop-builds-1
  nix.settings.secret-key-files = [ "/etc/nix/desktop-builds.sec" ];
  # The key signs only what this PC builds; an output a builder sends back must be signed too, or the next builder
  # that needs it as an input rejects it.
  nix.settings.post-build-hook = pkgs.writeShellScript "sign-outputs" /* bash */ ''
    exec ${lib.getExe config.nix.package} store sign --key-file /etc/nix/desktop-builds.sec $OUT_PATHS
  '';
  nix.buildMachines =
    homelabNodes
    |> map (n: {
      inherit (n) hostName maxJobs speedFactor;
      protocol = "ssh-ng";
      sshUser = "nixremote";
      sshKey = "/etc/nix/remote-builder_ed25519";
      systems = [ "x86_64-linux" ];
      supportedFeatures = [ "big-parallel" ];
    });
  # Each node's /etc/ssh/ssh_host_ed25519_key.pub, filled in by the human.
  programs.ssh.knownHosts =
    homelabNodes
    |> map (n: {
      name = n.hostName;
      value.publicKey = n.publicKey;
    })
    |> builtins.listToAttrs;

  # ── Recording health and local mirror verification ───────────
  home-manager.users.kevin.imports = [ inputs.moneymachine.homeManagerModules.default ];

  # ── Homelab mirror ─────────────────────────────────────────────
  # The cluster's live recordings are copied here, every client squashed to kevin (docs/homelab.md).
  services.nfs.server = {
    enable = true;
    exports = let
      opts = concatMapStringsSep " " (n: "${n}(rw,all_squash,anonuid=${toString config.users.users.kevin.uid},anongid=100,no_subtree_check)") mirrorIps;
    in ''
      /srv/moneymachine/mirror ${opts}
    '';
  };
  systemd.tmpfiles.rules = [ "d /srv/moneymachine/mirror 0755 kevin users -" ];
  networking.firewall.extraInputRules = ''
    iifname "${interface-name}" ip saddr { ${homelabIpSet} } tcp dport 2049 accept
    iifname "tailscale0" ip saddr { ${homelabTailscaleIpSet} } tcp dport 2049 accept
  '';
  # OpenSSH replaces Tailscale SSH here so AcceptEnv works; additive with ~/.ssh/authorized_keys.
  users.users.kevin.linger = true;
  users.users.kevin.openssh.authorizedKeys.keys = [
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMAWdzS1zSXlvHQBt+Op0BymXrP84mSY07Xbop3sy3u kevin@nixos-laptop"
  ];
  services.tailscale.extraSetFlags = [ "--accept-routes" "--ssh=false" ];
  networking.networkmanager.settings.main.no-auto-default = interface-name;
  networking.networkmanager.ensureProfiles.profiles.homelab = {
    connection = {
      id = "homelab";
      type = "ethernet";
      interface-name = "enp4s0";
    };
    ipv4 = {
      method = "auto";
      route-metric = 700; # Prefer Wi-Fi for internet access.
      # Before Tailscale, accept only a /24 or more specific route from main (docs/homelab.md).
      routing-rule1 = "priority 5200 to 192.168.8.0/24 suppress_prefixlength 23 table 254";
    };
    ipv6.method = "auto";
  };

  environment.systemPackages = [ pkgs.ctx ];
}
