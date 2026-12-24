local plug = require("plug")
plug.setup({
  { dir = "dashboard.orbmux", name = "inbox" },
  { dir = "reading.orbmux", name = "reading" },
  { dir = "reply.orbmux", name = "reply" },
})

plug.layout({
  focus = "threads",
  rows = {
    { name = "threads", plugin = "inbox", view = "home", size = 9 },
    { name = "book", plugin = "reading", view = "preview" },
  },
  keys = {
    ["<prefix>K"] = "focus threads",
    ["<prefix>J"] = "focus book",
  },
})
plug.reader({ plugin = "reading", view = "live" })
plug.composer({ plugin = "reply", view = "draft" })
plug.connect({ script = "route.lua", reader = "book" })
plug.attach({ script = "route.lua" })
