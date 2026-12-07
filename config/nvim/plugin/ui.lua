require("gitsigns").setup({
  signs = {
    add = { text = "│" },
    change = { text = "│" },
    delete = { text = "_" },
    topdelete = { text = "‾" },
    changedelete = { text = "~" },
    untracked = { text = "┆" },
  },
  current_line_blame = true,
  current_line_blame_opts = { delay = 300 },
  on_attach = function(bufnr)
    local gs = package.loaded.gitsigns
    local function nav(lhs, dir, desc)
      vim.keymap.set("n", lhs, function()
        if vim.wo.diff then
          return lhs
        end
        vim.schedule(function()
          gs.nav_hunk(dir)
        end)
        return "<Ignore>"
      end, { expr = true, buffer = bufnr, desc = desc })
    end
    nav("]c", "next", "Next git hunk")
    nav("[c", "prev", "Previous git hunk")
  end,
})

require("bufferline").setup({
  options = {
    diagnostics = "nvim_lsp",
    separator_style = "slant",
    offsets = {
      {
        filetype = "NvimTree",
        text = "Files",
        text_align = "left",
        separator = true,
      },
    },
  },
})

require("lualine").setup({
  options = {
    theme = "auto",
    component_separators = { left = "", right = "" },
    section_separators = { left = "", right = "" },
  },
  sections = {
    lualine_a = { "mode" },
    lualine_b = { "branch", "diff", "diagnostics" },
    lualine_c = { "filename" },
    lualine_x = { "encoding", "fileformat", "filetype" },
    lualine_y = { "progress" },
    lualine_z = { "location" },
  },
  inactive_sections = {
    lualine_a = {},
    lualine_b = {},
    lualine_c = { "filename" },
    lualine_x = { "location" },
    lualine_y = {},
    lualine_z = {},
  },
})

require("dropbar").setup({})
vim.keymap.set("n", "<leader>;", function()
  require("dropbar.api").pick()
end, { desc = "Pick breadcrumb" })

require("ibl").setup({
  indent = { char = "│", tab_char = "│" },
  scope = { enabled = true },
  exclude = {
    filetypes = { "dashboard", "help", "NvimTree", "TelescopePrompt", "toggleterm" },
  },
})

require("dashboard").setup({
  theme = "hyper",
  disable_move = false,
  shortcut_type = "letter",
  shuffle_letter = false,
  change_to_vcs_root = false,
  config = {
    header = { "L", "M", "A", "O" },
    week_header = { enable = true },
    shortcut = {},
    packages = { enable = false },
    footer = {},
  },
  hide = { statusline = true },
})

local wk = require("which-key")
wk.setup({ preset = "modern" })
wk.add({
  { "<leader>b", group = "Buffers" },
  { "<leader>c", group = "Code" },
  { "<leader>f", group = "Find" },
  { "<leader>m", group = "Markdown" },
  { "<leader>s", group = "Split" },
})

local excluded_autosave_ft = {
  dashboard = true,
  NvimTree = true,
  TelescopePrompt = true,
  toggleterm = true,
  gitcommit = true,
}

require("auto-save").setup({
  enabled = true,
  trigger_events = {
    immediate_save = { "BufLeave", "FocusLost" },
    defer_save = { "InsertLeave", "TextChanged" },
    cancel_deferred_save = { "InsertEnter" },
  },
  debounce_delay = 500,
  write_all_buffers = false,
  condition = function(buf)
    local bo = vim.bo[buf]
    return bo.buftype == ""
      and bo.modifiable
      and not bo.readonly
      and vim.api.nvim_buf_get_name(buf) ~= ""
      and not excluded_autosave_ft[bo.filetype]
  end,
})
