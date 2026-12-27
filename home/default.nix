{ pkgs, lib, ... }:

let
  heliumExtensionFiles =
    [
      "nngceckbapebfimnlniiiahkandclblb"
      "nkbihfbeogaeaoehlefnkodbefgpgknn"
      "bfnaelmomeimhlpmgjnjophhpkkoljpa"
      "fcoeoabgfenejglbffodgkkbkcdhcgfn"
    ]
    |> map (id: {
      name = ".config/net.imput.helium/External Extensions/${id}.json";
      value.text = builtins.toJSON {
        external_update_url = "https://clients2.google.com/service/update2/crx?prodversion=${pkgs.helium.chromiumVersion}";
      };
    })
    |> builtins.listToAttrs;
in
{
  imports = [
    ./desktopctl.nix
    ./shell.nix
    ./gtk.nix
    ./neovim.nix
    ./packages.nix
    ./xdg.nix
  ];

  xdg = {
    enable = true;
    userDirs = {
      enable = true;
      setSessionVariables = true;
      createDirectories = true;
    };
  };

  home.file = heliumExtensionFiles // {
    # Claude Code registers this host only for browsers it knows, which excludes Helium.
    ".config/net.imput.helium/NativeMessagingHosts/com.anthropic.claude_code_browser_extension.json".text =
      builtins.toJSON {
        name = "com.anthropic.claude_code_browser_extension";
        description = "Claude Code Browser Extension Native Host";
        path = pkgs.writeShellScript "claude-chrome-native-host" /* bash */ ''
          exec ${lib.getExe pkgs.claude-code} --chrome-native-host
        '';
        type = "stdio";
        allowed_origins = [ "chrome-extension://fcoeoabgfenejglbffodgkkbkcdhcgfn/" ];
      };

    # Merged read-only below ~/.vibe/config.toml so Vibe's own writes keep working.
    ".vibe/config.d/ram-altman.toml".text = /* toml */ ''
      active_model = "nemochonk"
      enable_telemetry = false
      enable_update_checks = false

      [session_logging]
      # ram-altman runs --parallel 1 --no-cache-idle-slots; background title calls evict the KV cache.
      generate_titles = false

      [[providers]]
      name = "ram"
      api_base = "http://127.0.0.1:18080/v1"
      api_style = "openai"
      backend = "generic"

      [[models]]
      name = "nemochonk"
      provider = "ram"
      alias = "nemochonk"
      display_name = "NemoChonk (64K)"
      temperature = 1.0
      top_p = 1.0
      thinking = "high"
      supports_images = false
      max_context_length = 65536

      [[models]]
      name = "nemochonk"
      provider = "ram"
      alias = "nemochonk-long"
      display_name = "NemoChonk (205K)"
      temperature = 1.0
      top_p = 1.0
      thinking = "high"
      supports_images = false
      max_context_length = 204800
    '';
  };

  programs.home-manager.enable = true;
  home.stateVersion = "25.05";
}
