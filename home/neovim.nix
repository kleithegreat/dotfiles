{ pkgs, ... }:

let
  opt = plugin: {
    inherit plugin;
    optional = true;
  };
in
{
  programs.neovim = {
    enable = true;
    defaultEditor = true;
    withPython3 = false;
    withRuby = false;
    # The repo owns ~/.config/nvim/init.lua; this moves home-manager's own lines onto --cmd.
    sideloadInitLua = true;
    plugins =
      with pkgs.vimPlugins;
      [
        auto-save-nvim
        blink-cmp
        bufferline-nvim
        dashboard-nvim
        dropbar-nvim
        gitsigns-nvim
        indent-blankline-nvim
        lualine-nvim
        lz-n
        nvim-lspconfig
        # Omit p.latex so VimTeX retains TeX syntax highlighting.
        (nvim-treesitter.withPlugins (p: [
          p.bash
          p.c
          p.cpp
          p.css
          p.fish
          p.haskell
          p.html
          p.hyprlang
          p.java
          p.javascript
          p.json
          p.lua
          p.make
          p.markdown
          p.markdown_inline
          p.nix
          p.python
          p.qmljs
          p.regex
          p.rust
          p.sql
          p.toml
          p.typescript
          p.vim
          p.vimdoc
          p.yaml
          pkgs.tree-sitter-bend2
        ]))
        nvim-treesitter-textobjects
        nvim-web-devicons
        plenary-nvim
        vimtex
        which-key-nvim
      ]
      ++ (map opt [
        conform-nvim
        copilot-lua
        leetcode-nvim
        markdown-preview-nvim
        multicursor-nvim
        nui-nvim
        nvim-autopairs
        nvim-tree-lua
        telescope-fzf-native-nvim
        telescope-nvim
        toggleterm-nvim
      ]);
    extraPackages = with pkgs; [
      bend2-lsp
      clang-tools
      (ltex-ls-plus.override { jre_headless = jdk25; })
      lua-language-server
      nixd
      nixfmt
      prettier
      pyright
      ruff
      shfmt
      stylua
      texlab
    ];
  };
}
