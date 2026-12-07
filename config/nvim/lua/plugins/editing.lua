return {
  {
    "copilot.lua",
    cmd = "Copilot",
    event = "InsertEnter",
    after = function()
      require("copilot").setup({
        filetypes = {
          markdown = true,
          ["."] = true,
        },
        suggestion = {
          enabled = true,
          auto_trigger = true,
          keymap = {
            accept = false,
            accept_word = "<C-l>",
            next = "<M-]>",
            prev = "<M-[>",
            dismiss = "<C-]>",
          },
        },
        panel = { enabled = false },
      })
    end,
  },
  {
    "nvim-autopairs",
    event = "InsertEnter",
    after = function()
      require("nvim-autopairs").setup({
        check_ts = true,
        ts_config = {
          lua = { "string" },
          javascript = { "template_string" },
        },
        disable_filetype = { "TelescopePrompt" },
        fast_wrap = {
          map = "<M-e>",
          chars = { "{", "[", "(", '"', "'" },
          pattern = [=[[%'%"%>%]%)%}%,]]=],
          offset = 0,
          end_key = "$",
          keys = "qwertyuiopzxcvbnmasdfghjkl",
          check_comma = true,
          highlight = "PmenuSel",
          highlight_grey = "LineNr",
        },
      })
    end,
  },
  {
    "conform.nvim",
    cmd = "ConformInfo",
    keys = {
      {
        "<leader>cf",
        function()
          require("conform").format({ async = true, lsp_format = "fallback" })
        end,
        mode = { "n", "v" },
        desc = "Format buffer",
      },
    },
    after = function()
      require("conform").setup({
        formatters_by_ft = {
          bash = { "shfmt" },
          c = { "clang-format" },
          cpp = { "clang-format" },
          css = { "prettier" },
          html = { "prettier" },
          javascript = { "prettier" },
          json = { "prettier" },
          lua = { "stylua" },
          markdown = { "prettier" },
          nix = { "nixfmt" },
          python = { "ruff_format" },
          sh = { "shfmt" },
          typescript = { "prettier" },
          yaml = { "prettier" },
        },
        default_format_opts = { lsp_format = "fallback" },
      })
      vim.o.formatexpr = "v:lua.require'conform'.formatexpr()"
    end,
  },
  {
    "multicursor.nvim",
    keys = {
      {
        "<M-Up>",
        function()
          require("multicursor-nvim").lineAddCursor(-1)
        end,
        mode = { "n", "x" },
        desc = "Add cursor above",
      },
      {
        "<M-Down>",
        function()
          require("multicursor-nvim").lineAddCursor(1)
        end,
        mode = { "n", "x" },
        desc = "Add cursor below",
      },
      {
        "<M-S-Up>",
        function()
          require("multicursor-nvim").lineSkipCursor(-1)
        end,
        mode = { "n", "x" },
        desc = "Skip cursor above",
      },
      {
        "<M-S-Down>",
        function()
          require("multicursor-nvim").lineSkipCursor(1)
        end,
        mode = { "n", "x" },
        desc = "Skip cursor below",
      },
      {
        "<M-n>",
        function()
          require("multicursor-nvim").matchAddCursor(1)
        end,
        mode = { "n", "x" },
        desc = "Add cursor at next match",
      },
      {
        "<M-N>",
        function()
          require("multicursor-nvim").matchAddCursor(-1)
        end,
        mode = { "n", "x" },
        desc = "Add cursor at previous match",
      },
      {
        "<M-s>",
        function()
          require("multicursor-nvim").matchSkipCursor(1)
        end,
        mode = { "n", "x" },
        desc = "Skip next match",
      },
      {
        "<M-S>",
        function()
          require("multicursor-nvim").matchSkipCursor(-1)
        end,
        mode = { "n", "x" },
        desc = "Skip previous match",
      },
      {
        "<C-q>",
        function()
          require("multicursor-nvim").toggleCursor()
        end,
        mode = { "n", "x" },
        desc = "Toggle multicursor",
      },
      {
        "<C-LeftMouse>",
        function()
          require("multicursor-nvim").handleMouse()
        end,
        mode = "n",
        desc = "Toggle cursor at mouse",
      },
    },
    after = function()
      local mc = require("multicursor-nvim")
      mc.setup()

      mc.addKeymapLayer(function(layerSet)
        layerSet({ "n", "x" }, "<Left>", mc.prevCursor)
        layerSet({ "n", "x" }, "<Right>", mc.nextCursor)
        layerSet({ "n", "x" }, "<leader>x", mc.deleteCursor)
        layerSet("n", "<Esc>", function()
          if not mc.cursorsEnabled() then
            mc.enableCursors()
          else
            mc.clearCursors()
          end
        end)
      end)

      vim.keymap.set("n", "<C-LeftDrag>", mc.handleMouseDrag)
      vim.keymap.set("n", "<C-LeftRelease>", mc.handleMouseRelease)
    end,
  },
}
