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
    ".lmstudio/extensions/plugins/local/magnitude" = {
      source = pkgs.lmstudio-magnitude;
      recursive = true;
    };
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
  };

  programs.home-manager.enable = true;
  home.stateVersion = "25.05";
}
