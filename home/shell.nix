{ config, osConfig, pkgs, lib, host, ... }:

let
  inherit (lib.strings) concatStringsSep escapeShellArg optionalString;

  rebuildFlags =
    optionalString pkgs.optimize.enabled
      "--option system-features ${osConfig.nix.settings.system-features |> concatStringsSep " " |> escapeShellArg} "
    + "--flake ~/repos/dotfiles#${host.name}";
in

{
  programs.zsh = {
    enable = true;
    package = pkgs.zsh-share-only;
    dotDir = "${config.xdg.configHome}/zsh";

    history = {
      path = "${config.xdg.stateHome}/zsh/history";
      size = 100000;
      save = 100000;
      ignoreAllDups = true;
      ignoreSpace = true;
      append = true;
      extended = true;
      share = true;
    };

    autocd = true;
    enableCompletion = true;
    completionInit = /* bash */ ''
      autoload -Uz compinit
      mkdir --parents "$XDG_CACHE_HOME/zsh"
      # -C trusts an existing dump: delete it if a new completion goes missing.
      compinit -C -d "$XDG_CACHE_HOME/zsh/zcompdump"
    '';
    autosuggestion = {
      enable = true;
      strategy = [ "history" "completion" ];
    };
    syntaxHighlighting.enable = true;

    envExtra = /* bash */ ''
      if [[ -n "$SSH_CONNECTION" ]]; then
          _desktopctl_bridge_sock="''${XDG_CACHE_HOME:-$HOME/.cache}/desktopctl-bridge.sock"
          if [[ -S "$_desktopctl_bridge_sock" ]]; then
              export DESKTOPCTL_BRIDGE_SOCK="$_desktopctl_bridge_sock"
              _desktopctl_shim_dir="${pkgs.optimized.desktopctl}/libexec/desktopctl/ssh-shims"
              [[ ":$PATH:" == *":$_desktopctl_shim_dir:"* ]] || export PATH="$_desktopctl_shim_dir:$PATH"
              export BROWSER="${lib.getExe pkgs.optimized.desktopctl} bridge open"
              if [[ -n "$XDG_RUNTIME_DIR" && -S "$XDG_RUNTIME_DIR/desktopctl-bridge" ]]; then
                  export WAYLAND_DISPLAY="desktopctl-bridge"
                  export XDG_SESSION_TYPE="wayland"
              fi
              unset _desktopctl_shim_dir
          fi
          unset _desktopctl_bridge_sock
      fi
    '';

    shellAliases = {
      ls = ''eza --color=always --long --git --no-filesize --icons=always --no-time --no-user --no-permissions'';
      la = ''eza --color=always --long --git --icons=always --all'';
      lt = ''eza --color=always --tree --level=2 --icons=always'';
      ".." = "cd ..";
      "..." = "cd ../..";
      rm = "rm --interactive";
      mv = "mv --interactive";
      cp = "cp --interactive";
      cat = "bat --paging=never --style=plain";
      catn = "/run/current-system/sw/bin/cat";
      grep = "grep --color=auto";
    };

    initContent = /* bash */ ''
      setopt INTERACTIVE_COMMENTS
      setopt NO_BEEP
      setopt GLOB_DOTS
      setopt HIST_REDUCE_BLANKS

      bindkey -e

      zstyle ':completion:*' menu select
      zstyle ':completion:*' matcher-list 'm:{a-z}={A-Z}'
      zstyle ':completion:*' list-colors "''${(s.:.)LS_COLORS}"
      zstyle ':completion:*' special-dirs true
      zstyle ':completion:*' group-name '''
      zstyle ':completion:*:descriptions' format '%B%d%b'

      [[ -f "$ZDOTDIR/theme-colors" ]] && source "$ZDOTDIR/theme-colors"
      if [[ -n "$SSH_CONNECTION" ]]; then
          # Skip Neovim's pre-init DSR background probe, which times out (E1568) over SSH RTT.
          export NVIM_NOTTYFAST=1
          if [[ -n "$DESKTOPCTL_SCHEME" ]]; then
              eval "$(${lib.getExe pkgs.optimized.desktopctl} theme env "$DESKTOPCTL_SCHEME" 2>/dev/null)"
          fi
          if [[ -n "$DESKTOPCTL_BRIDGE_SOCK" ]]; then
              autoload -Uz add-zsh-hook
              _desktopctl_bridge_cwd() {
                  (${lib.getExe pkgs.optimized.desktopctl} bridge cwd "$PWD" >/dev/null 2>&1 &!)
              }
              add-zsh-hook chpwd _desktopctl_bridge_cwd
              _desktopctl_bridge_cwd
          fi
      fi
      ZSH_AUTOSUGGEST_BUFFER_MAX_SIZE=20

      source ${pkgs.zsh-history-substring-search}/share/zsh-history-substring-search/zsh-history-substring-search.zsh
      bindkey '^[[A' history-substring-search-up
      bindkey '^[[B' history-substring-search-down

      bindkey '^[[H'  beginning-of-line
      bindkey '^[[F'  end-of-line
      bindkey '^[[3~' delete-char
      bindkey '^H'    backward-kill-word

      # Ctrl+Right accepts one path segment, fish-style.
      _forward_word_path() {
          local WORDCHARS="''${WORDCHARS:s#/#}"
          zle forward-word
      }
      zle -N _forward_word_path
      bindkey '^[[1;5C' _forward_word_path

      dps() {
          podman ps --all --format "table {{.Names}}\t{{.Image}}\t{{.Status}}\t{{.Ports}}" | awk '
              NR==1 { printf "\033[1;34m%s\033[0m\n", $0; next }
              /Up/                       { c="\033[32m" }
              /Exited/                   { c="\033[31m" }
              /Created|Paused|Restarting/ { c="\033[33m" }
              { printf "%s%s\033[0m\n", c, $0; c="" }
          '
      }

      mkcd() {
          mkdir --parents "$1" && cd "$1"
      }

      rsh() {
          local host="$1" session="''${2:-main}"
          if [[ -z "$host" ]]; then
              echo "usage: rsh <host> [session]" >&2
              return 2
          fi
          local rc=255
          while (( rc == 255 )); do
              ssh -t "$host" "tmux new-session -A -s ''${(q)session}"
              rc=$?
              (( rc == 255 )) && { sleep 2 || return 130; }
          done
          return $rc
      }

      fwd() {
          local host="$1" remote_port="$2" local_port="''${3:-$2}"
          if [[ -z "$host" || -z "$remote_port" ]]; then
              echo "usage: fwd <host> <remote-port> [local-port]" >&2
              return 2
          fi
          ssh -O forward -L "''${local_port}:127.0.0.1:''${remote_port}" "$host"
      }

      unfwd() {
          local host="$1" remote_port="$2" local_port="''${3:-$2}"
          if [[ -z "$host" || -z "$remote_port" ]]; then
              echo "usage: unfwd <host> <remote-port> [local-port]" >&2
              return 2
          fi
          ssh -O cancel -L "''${local_port}:127.0.0.1:''${remote_port}" "$host"
      }

      # Mutes Hyprland's config watcher during activation (docs/nix.md); $watcher is non-empty only then.
      nrs() {
          local action=switch
          case "$1" in
              switch|boot|test|build|dry-build|dry-activate) action=$1; shift ;;
          esac

          local config="''${XDG_CONFIG_HOME:-$HOME/.config}" watcher shell_before hypr_before desktopctl_before
          shell_before=$(find -L "$config/quickshell" -type f -print0 2>/dev/null | sort --zero-terminated | xargs --null --no-run-if-empty sha256sum | sha256sum)
          hypr_before=$(cat "$config"/hypr/*.lua 2>/dev/null | sha256sum)
          desktopctl_before=$(readlink --canonicalize "$(command -v desktopctl)" 2>/dev/null)
          if [[ $action == switch || $action == test ]]; then
              # Reported as `bool:`, not `int:`; the wrong prefix leaves it empty.
              watcher=$(hyprctl getoption misc:disable_autoreload 2>/dev/null | awk '/^bool:/ { print $2 }')
          fi

          if [[ -n $watcher ]]; then
              hyprctl eval 'hl.config({ misc = { disable_autoreload = true } })' >/dev/null
              trap "hyprctl eval 'hl.config({ misc = { disable_autoreload = $watcher } })' >/dev/null 2>&1" EXIT INT TERM
          fi

          if [[ $action == switch || $action == boot ]]; then
              # desktopctl's dev-only cargo cache, which Cargo never prunes.
              rm --recursive --force ~/repos/dotfiles/desktopctl/target
          fi

          sudo nixos-rebuild "$action" ${rebuildFlags} "$@"
          local rc=$?

          if [[ -n $watcher ]]; then
              trap - EXIT INT TERM
              hyprctl eval "hl.config({ misc = { disable_autoreload = $watcher } })" >/dev/null
              if (( rc == 0 )); then
                  hyprctl dispatch 'hl.dsp.exec_cmd("vicinae server --replace")' >/dev/null
                  # Autoreload was off while the files changed, so it never saw them.
                  if [[ $(cat "$config"/hypr/*.lua 2>/dev/null | sha256sum) != "$hypr_before" ]]; then
                      hyprctl reload >/dev/null
                  fi
                  if [[ $(find -L "$config/quickshell" -type f -print0 2>/dev/null | sort --zero-terminated | xargs --null --no-run-if-empty sha256sum | sha256sum) != "$shell_before" ]]; then
                      hyprctl dispatch 'hl.dsp.exec_cmd("pkill quickshell || true; sleep 0.3; desktopctl launch-quickshell")' >/dev/null
                  fi
              fi
          fi

          if (( rc == 0 )) && [[ $action == switch || $action == test ]]; then
              if [[ $(readlink --canonicalize "$(command -v desktopctl)" 2>/dev/null) != "$desktopctl_before" ]]; then
                  for _svc in desktopctl.service desktopctl-bridge-wayland.service; do
                      systemctl --user is-active --quiet "$_svc" && systemctl --user restart "$_svc"
                  done
              fi
          fi

          return $rc
      }

      export MANPAGER="sh -c 'col --no-backspaces --spaces | bat --language=man --plain'"
      export MANROFFOPT="-c"

      [[ -f "$XDG_STATE_HOME/zsh/secrets.zsh" ]] && source "$XDG_STATE_HOME/zsh/secrets.zsh"

      [[ -f "$ZDOTDIR/local.zsh" ]] && source "$ZDOTDIR/local.zsh"
    '';
  };

  home.sessionVariables = {
    BROWSER = "helium";
    PAGER = "less";

    GOPATH = "${config.xdg.dataHome}/go";

    PYTHON_HISTORY = "${config.xdg.stateHome}/python/history";
    NODE_REPL_HISTORY = "${config.xdg.stateHome}/node/history";
    PSQL_HISTORY = "${config.xdg.stateHome}/psql/history";
    MYSQL_HISTFILE = "${config.xdg.stateHome}/mariadb/history";
    LESSHISTFILE = "${config.xdg.stateHome}/less/history";
  };

  home.sessionPath = [
    "$HOME/.local/bin"
    "$HOME/.cargo/bin"
  ];

  programs.starship.enable = true;

  programs.zoxide = {
    enable = true;
    options = [ "--cmd" "cd" ];
  };

  programs.direnv = {
    enable = true;
    nix-direnv.enable = true;
    config.global.hide_env_diff = true;
  };

  programs.fzf = {
    enable = true;
    defaultCommand = "fd --type f --hidden --follow --exclude .git";
    fileWidget.command = "fd --type f --hidden --follow --exclude .git";
    changeDirWidget.command = "fd --type d --hidden --follow --exclude .git";
    defaultOptions = [ "--height=40%" "--layout=reverse" "--border" ];
  };

  programs.bat.enable = true;

  programs.fastfetch = {
    enable = true;
    settings = {
      display.separator = "  ";
      modules = [
        "os"
        "host"
        "kernel"
        "uptime"
        "packages"
        "shell"
        "wm"
        "terminal"
        "cpu"
        "gpu"
        "memory"
        "disk"
      ];
    };
  };

  programs.git = {
    enable = true;
    package = pkgs.gitFull;
    settings = {
      user.name = "Kevin";
      user.email = "kevvinlei89@gmail.com";
      init.defaultBranch = "main";
      pull.rebase = true;
      push.autoSetupRemote = true;
      credential.helper = lib.getExe' pkgs.gitFull "git-credential-libsecret";
    };
  };
}
