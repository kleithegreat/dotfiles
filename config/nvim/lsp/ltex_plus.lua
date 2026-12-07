return {
  filetypes = { "markdown", "tex", "plaintex" },
  settings = {
    ltex = {
      language = "en-US",
      checkFrequency = "save",
      enabled = { "latex", "markdown", "tex" },
      disabledRules = {
        ["en-US"] = { "GRAMMAR", "STYLE", "TYPOGRAPHY" },
      },
    },
  },
}
