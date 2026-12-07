return {
  {
    "markdown-preview.nvim",
    ft = "markdown",
    cmd = {
      "MarkdownPreview",
      "MarkdownPreviewStop",
      "MarkdownPreviewToggle",
    },
    keys = {
      { "<leader>mp", "<cmd>MarkdownPreview<cr>", desc = "Start markdown preview" },
      { "<leader>ms", "<cmd>MarkdownPreviewStop<cr>", desc = "Stop markdown preview" },
    },
    before = function()
      vim.g.mkdp_auto_start = 0
      vim.g.mkdp_auto_close = 1
      vim.g.mkdp_refresh_slow = 0
      vim.g.mkdp_command_for_global = 0
      vim.g.mkdp_open_to_the_world = 0
      vim.g.mkdp_browser = ""
      vim.g.mkdp_echo_preview_url = 1
    end,
  },
  {
    "leetcode.nvim",
    cmd = "Leet",
    before = function()
      vim.cmd.packadd("nui.nvim")
      require("lz.n").trigger_load("telescope.nvim")
    end,
    after = function()
      require("leetcode").setup({
        lang = "cpp",
        logging = true,
        console = {
          open_on_runcode = true,
          size = {
            width = "90%",
            height = "75%",
          },
        },
        description = {
          position = "left",
          width = "40%",
          show_stats = true,
        },
      })
    end,
  },
}
