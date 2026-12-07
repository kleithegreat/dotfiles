vim.g.vimtex_quickfix_enabled = 0
vim.g.vimtex_quickfix_mode = 0
vim.g.vimtex_quickfix_open_on_warning = 0
vim.g.vimtex_compiler_silent = 1
vim.g.vimtex_view_forward_search_on_start = 1
vim.g.vimtex_view_method = "zathura"
vim.g.vimtex_compiler_method = "latexmk"
vim.g.vimtex_compiler_latexmk = {
  out_dir = "build",
  callback = 1,
  continuous = 1,
  executable = "latexmk",
  hooks = {},
  options = {
    "-verbose",
    "-file-line-error",
    "-synctex=1",
    "-interaction=nonstopmode",
    "-shell-escape",
  },
}
vim.g.vimtex_compiler_latexmk_engines = {
  ["_"] = "-pdf",
  pdflatex = "-pdf",
  xelatex = "-xelatex",
  lualatex = "-lualatex",
}
vim.g.vimtex_complete_enabled = 1
vim.g.vimtex_imaps_enabled = 0
