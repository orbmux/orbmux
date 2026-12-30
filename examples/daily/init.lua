local plug = require("plug")
plug.setup({ { import = "plugins" } })
plug.dashboard({ plugin = "home", view = "home" })
plug.attach({ script = "daily-attach.lua" })
plug.style({
  dashboard = {
    highlights = {
      Title = "fg=cyan,bold", Accent = "fg=brightblue,bold",
      Warning = "fg=yellow", Success = "fg=green", Visual = "reverse",
    },
    statusline = { ":Commands   Waiting ", { count = "waiting_for_you" },
                   "  Review ", { count = "ready_for_review" } },
  },
  reader = { highlights = { Title = "fg=cyan,bold" } },
  composer = { highlights = { Accent = "fg=cyan" } },
})
