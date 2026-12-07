return {
  {
    "nvim-tree.lua",
    cmd = {
      "NvimTreeToggle",
      "NvimTreeFocus",
      "NvimTreeFindFile",
      "NvimTreeFindFileToggle",
    },
    keys = {
      { "<leader>e", "<cmd>NvimTreeToggle<cr>", desc = "Toggle file tree" },
    },
    after = function()
      require("nvim-tree").setup({
        update_focused_file = { enable = true },
        view = {
          width = 36,
          preserve_window_proportions = true,
        },
        git = { ignore = false },
      })
    end,
  },
  {
    "telescope.nvim",
    cmd = "Telescope",
    keys = {
      { "<leader>ff", "<cmd>Telescope find_files<cr>", desc = "Find files" },
      { "<leader>fg", "<cmd>Telescope live_grep<cr>", desc = "Live grep" },
      { "<leader>fb", "<cmd>Telescope buffers<cr>", desc = "Find buffers" },
    },
    before = function()
      vim.cmd.packadd("telescope-fzf-native.nvim")
    end,
    after = function()
      local telescope = require("telescope")
      local actions = require("telescope.actions")
      local action_state = require("telescope.actions.state")

      telescope.setup({
        defaults = {
          mappings = {
            i = {
              ["<CR>"] = function(prompt_bufnr)
                local selection = action_state.get_selected_entry()
                if not selection then
                  return
                end
                local filename = selection.path or selection.value
                if type(filename) == "string" and filename:match("%.pdf$") then
                  actions.close(prompt_bufnr)
                  vim.fn.jobstart({ "zathura", filename }, { detach = true })
                else
                  actions.file_edit(prompt_bufnr)
                end
              end,
            },
          },
        },
      })

      pcall(telescope.load_extension, "fzf")
    end,
  },
  {
    "toggleterm.nvim",
    cmd = "ToggleTerm",
    keys = {
      {
        "<leader>t",
        function()
          local dir = vim.fn.expand("%:p:h")
          if dir ~= "" and vim.fn.isdirectory(dir) == 1 then
            vim.cmd.lcd(vim.fn.fnameescape(dir))
          end
          vim.cmd("ToggleTerm direction=float")
        end,
        desc = "Toggle terminal",
      },
    },
    after = function()
      require("toggleterm").setup({
        direction = "float",
        float_opts = {
          border = "curved",
          winblend = 3,
        },
        auto_cwd = true,
        start_in_insert = true,
      })
    end,
  },
}
