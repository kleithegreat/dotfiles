vim.lsp.enable({ "bend", "clangd", "ltex_plus", "lua_ls", "nixd", "pyright", "texlab" })

vim.api.nvim_create_autocmd("LspAttach", {
  group = vim.api.nvim_create_augroup("lsp", {}),
  callback = function(args)
    local client = assert(vim.lsp.get_client_by_id(args.data.client_id))
    if client:supports_method("textDocument/definition", args.buf) then
      vim.keymap.set("n", "gd", vim.lsp.buf.definition, { buffer = args.buf, desc = "Go to definition" })
    end
    if client:supports_method("textDocument/declaration", args.buf) then
      vim.keymap.set("n", "gD", vim.lsp.buf.declaration, { buffer = args.buf, desc = "Go to declaration" })
    end
  end,
})

require("blink.cmp").setup({
  keymap = {
    preset = "default",
    ["<CR>"] = { "accept", "fallback" },
    ["<Tab>"] = {
      function()
        local ok, suggestion = pcall(require, "copilot.suggestion")
        if ok and suggestion.is_visible() then
          suggestion.accept()
          return true
        end
      end,
      "snippet_forward",
      "fallback",
    },
  },
  completion = { documentation = { auto_show = true } },
  signature = { enabled = true },
})
