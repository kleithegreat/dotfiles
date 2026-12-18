{ pkgs, ... }:

{
  home.packages = [ pkgs.pi-coding-agent ];

  # Pi loads only the extension from extensions/; a package's skills and prompts need their own dirs.
  home.file = {
    ".pi/agent/extensions/subagent".source = pkgs.pi-subagents;
    ".pi/agent/skills" = {
      source = "${pkgs.pi-subagents}/skills";
      recursive = true;
    };
    ".pi/agent/prompts" = {
      source = "${pkgs.pi-subagents}/prompts";
      recursive = true;
    };
  };
}
