-- Put shared distributions before your personal plugin declarations.
require("plug").setup({
  -- { distribution = "team/orbmux" },
  { import = "plugins" },
})
