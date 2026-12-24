-- Add this call to init.lua when using the bundled dashboard.
require("plug").style({
  dashboard = {
    highlights = { Title = "fg=cyan,bold", StatusLine = "fg=black,bg=cyan" },
    statusline = { "Waiting ", { count = "waiting_for_you" }, "  ", { formatter = true } },
    keys = { b = "n", n = false },
  },
})
