local plug = require("plug")

plug.layout({
  focus = "threads",
  columns = {
    { name = "threads", plugin = "dashboard.lua", view = "home", size = 32 },
    { rows = {
      { name = "conversation", plugin = "preview.lua", view = "details" },
      { name = "session", plugin = "session.lua", view = "activity", size = 9 },
    } },
  },
  keys = {
    ["<prefix>H"] = "focus threads",
    ["<prefix>L"] = "focus conversation",
  },
})

plug.connect({ script = "links.lua", reader = "conversation" })
