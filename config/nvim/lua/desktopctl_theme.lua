local M = {}

function M.load()
  local ok, theme
  local override = vim.env.DESKTOPCTL_NVIM_COLORS
  if override and override ~= "" then
    ok, theme = pcall(dofile, override)
  end
  if not ok or type(theme) ~= "table" or type(theme.colors) ~= "table" then
    package.loaded["theme-colors"] = nil
    ok, theme = pcall(require, "theme-colors")
  end
  if not ok or type(theme) ~= "table" or type(theme.colors) ~= "table" then
    return nil
  end
  return theme
end

return M
