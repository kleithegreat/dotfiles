require("nvim-treesitter-textobjects").setup({
  select = { lookahead = true },
  move = { set_jumps = true },
})

local select_maps = {
  af = { "@function.outer", "Around function" },
  ["if"] = { "@function.inner", "Inside function" },
  ac = { "@class.outer", "Around class" },
  ic = { "@class.inner", "Inside class" },
}

for lhs, spec in pairs(select_maps) do
  vim.keymap.set({ "x", "o" }, lhs, function()
    require("nvim-treesitter-textobjects.select").select_textobject(spec[1], "textobjects")
  end, { desc = spec[2] })
end

local move_maps = {
  ["]m"] = { "goto_next_start", "@function.outer", "Next function start" },
  ["[m"] = { "goto_previous_start", "@function.outer", "Previous function start" },
  ["]]"] = { "goto_next_start", "@class.outer", "Next class start" },
  ["[["] = { "goto_previous_start", "@class.outer", "Previous class start" },
}

for lhs, spec in pairs(move_maps) do
  vim.keymap.set({ "n", "x", "o" }, lhs, function()
    require("nvim-treesitter-textobjects.move")[spec[1]](spec[2], "textobjects")
  end, { desc = spec[3] })
end
