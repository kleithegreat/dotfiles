local theme = require("desktopctl_theme").load()
if not theme then
  return require("lualine.themes.auto")
end

local c = theme.colors

local function mode_style(bg)
  return {
    a = { fg = c.bg, bg = bg, gui = "bold" },
    b = { fg = c.fg, bg = c.bg2 },
    c = { fg = c.fg2, bg = c.bg1 },
  }
end

return {
  normal = mode_style(c.accent),
  insert = mode_style(c.green),
  visual = mode_style(c.purple),
  replace = mode_style(c.red),
  command = mode_style(c.yellow),
  inactive = {
    a = { fg = c.fg4, bg = c.bg_dim },
    b = { fg = c.fg4, bg = c.bg_dim },
    c = { fg = c.fg4, bg = c.bg_dim },
  },
}
