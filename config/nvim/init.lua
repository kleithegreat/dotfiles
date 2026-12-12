vim.g.mapleader = " "
vim.g.maplocalleader = " "

vim.g.loaded_netrw = 1
vim.g.loaded_netrwPlugin = 1

local opt = vim.opt
opt.number = true
opt.relativenumber = true
opt.signcolumn = "yes"
opt.showmode = false
opt.termguicolors = true
opt.wrap = false
opt.linebreak = true
opt.breakindent = true
opt.scrolloff = 4
opt.splitbelow = true
opt.splitright = true
opt.winborder = "rounded"
opt.shiftwidth = 4
opt.tabstop = 4
opt.expandtab = true
opt.smartindent = true
opt.autoindent = true
opt.ignorecase = true
opt.smartcase = true
opt.clipboard = "unnamedplus"
if vim.env.SSH_TTY and not vim.env.DESKTOPCTL_BRIDGE_SOCK then
  vim.g.clipboard = "osc52"
end
opt.undofile = true
opt.confirm = true
opt.updatetime = 250
opt.timeoutlen = 300
opt.spell = false
opt.spelllang = "en_us"

vim.g.tex_flavor = "latex"
vim.filetype.add({
  extension = { bend = "bend" },
  pattern = { [".*/hypr/.*%.conf"] = "hyprlang" },
})

vim.cmd.colorscheme("desktopctl")
if vim.g.neovide then
  pcall(require, "neovide-theme")
end

vim.diagnostic.config({ severity_sort = true, virtual_text = true })

local function map(mode, lhs, rhs, desc, extra)
  vim.keymap.set(mode, lhs, rhs, vim.tbl_extend("force", { silent = true, desc = desc }, extra or {}))
end

map("n", "<Tab>", "<cmd>bnext<cr>", "Next buffer")
map("n", "<S-Tab>", "<cmd>bprevious<cr>", "Previous buffer")
map("n", "<leader>bd", "<cmd>bdelete<cr>", "Delete buffer")
map("n", "<leader>b", "<cmd>buffers<cr>:buffer ", "Switch buffer", { silent = false })

map("n", "<leader>sv", "<cmd>vsplit<cr>", "Vertical split")
map("n", "<leader>sh", "<cmd>split<cr>", "Horizontal split")

map("n", "<C-Up>", "<cmd>resize +2<cr>", "Increase window height")
map("n", "<C-Down>", "<cmd>resize -2<cr>", "Decrease window height")
map("n", "<C-Left>", "<cmd>vertical resize -2<cr>", "Decrease window width")
map("n", "<C-Right>", "<cmd>vertical resize +2<cr>", "Increase window width")

map("t", "<Esc>", [[<C-\><C-n>]], "Exit terminal mode")

local group = vim.api.nvim_create_augroup("init", {})
local tex_filetypes = { tex = true, plaintex = true, latex = true }

vim.api.nvim_create_autocmd("FileType", {
  group = group,
  desc = "Start treesitter where a parser exists",
  callback = function(args)
    if tex_filetypes[args.match] then
      return
    end
    local lang = vim.treesitter.language.get_lang(args.match)
    if lang and vim.treesitter.language.add(lang) then
      vim.treesitter.start(args.buf, lang)
      vim.bo[args.buf].indentexpr = "v:lua.require'nvim-treesitter'.indentexpr()"
    end
  end,
})

vim.api.nvim_create_autocmd("TextYankPost", {
  group = group,
  desc = "Flash yanked text",
  callback = function()
    vim.hl.on_yank()
  end,
})

require("lz.n").load("plugins")
