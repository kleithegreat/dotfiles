{ config, pkgs, ... }:

{
  programs.spicetify = {
    enable = true;
    # desktopctl's `spotify` target writes the colours ([[theming]]); fixup runs after spicetify bakes its own.
    spotifyPackage = pkgs.spotify.overrideAttrs {
      postFixup = ''
        ln --symbolic --force ${config.xdg.configHome}/spotify/colors.css $out/share/spotify/Apps/xpui/colors.css
      '';
    };
  };

  # Settings stay with desktopctl's `zed` target ([[theming]]); only the wrapper's PATH is set here.
  programs.zed-editor = {
    enable = true;
    # Zed downloads most language servers itself; its nix extension only searches PATH.
    extraPackages = [ pkgs.nixd ];
  };

  home.packages = with pkgs; [
    eza
    opencode
    autolith
    optimized.fd
    optimized.ripgrep
    optimized.desktopctl
    optimized.p7zip
    (texlive.withPackages (ps: with ps; [
      scheme-small
      latexmk
      tikz-cd
      titlesec
      tocloft
      enumitem
      mdframed
      needspace
      zref
      algorithm2e
      # algorithm2e loads these; its tlpdb entry never declares them
      ifoddpage
      relsize
      algorithms
      bbold
      bbold-type1
      cleveref
      eepic
      libertine
      paralist
      stmaryrd
      wrapfig
      acmart
      # acmart loads these; its tlpdb entry never declares them
      comment
      draftwatermark
      environ
      hyperxmp
      ifmtarg
      inconsolata # zi4
      ncctools # manyfoot
      newtx # newtxmath
      preprint # balance
      totpages
      xstring
    ]))
    optimized.lsp-plugins
    optimized.easyeffects
    optimized.quickshell
    snappy-switcher
    dd-cli
    linux-devmgmt
    vicinae
    jq
    tree
    ncdu
    htop
    strace
    bc
    less
    file
    unzip
    zip
    unrar
    psmisc
    rsync
    usbutils
    lm_sensors
    nvtop
    nmap
    dnsutils
    traceroute
    inetutils
    iw
    netcat-openbsd
    mission-center
    neovide
    optimized.alacritty
    ghostty
    tmux
    discord
    obsidian
    slack
    obs-studio
    zathura
    libreoffice
    vscode
    comfyui
    (helium.override {
      commandLineArgs = [
        # The AirDrop context-menu entry ([[airdrop]]).
        "--load-extension=${../desktopctl/browser}"
        "--disk-cache-size=536870912"
        # Caps VRAM for page tiles; 512 measured the same as no cap.
        "--force-gpu-mem-available-mb=256"
        # Hardware VA-API video decode (HEVC .mov on Intel iHD and NVIDIA via nvidia-vaapi-driver).
        "--enable-features=AcceleratedVideoDecodeLinuxGL,AcceleratedVideoDecodeLinuxZeroCopyGL,VaapiOnNvidiaGPUs,VaapiIgnoreDriverChecks"
      ];
    })
    imv
    nautilus
    glib # gsettings and gdk-pixbuf: Nautilus thumbnails fail without them
    gdk-pixbuf
    gedit
    haruna
    ffmpeg
    zoom-us
    (tor-browser.overrideAttrs {
      postInstall = /* bash */ ''
        printf '%s\n' 'ExcludeNodes {us}' 'StrictNodes 1' >> "$out/share/tor-browser/TorBrowser/Tor/torrc-defaults"
      '';
    })
    fstl
    anki
    prismlauncher
    qbittorrent
    telegram-desktop
    pavucontrol
    bambu-studio
    pandoc
    hyprpolkitagent
    hyprsunset
    awww
    lutgen
    brightnessctl
    ddcutil
    grim
    slurp
    wl-clipboard
    playerctl
    rose-pine-cursor
    rose-pine-hyprcursor
    bibata-cursors
    apple-cursor
    python3
    nodejs
    qt6.qtdeclarative
    uv
    gh
    libsecret
    man-pages
    man-pages-posix
    claude-code
    codex
    antigravity-cli
    mistral-vibe
    vibe-desktop
    t3code
  ] ++ (with kdePackages; [
    dolphin
    ark
    kate
    gwenview
    kimageformats
    filelight
    kdeconnect-kde
    kcharselect
    isoimagewriter
    kompare
    krdc
  ]);
}
