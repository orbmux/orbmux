require("plug").layout({
  focus = "threads",
  columns = {
    { name = "threads", plugin = "dashboard.lua", view = "home", size = 32 },
    { rows = {
      { name = "notes", plugin = "workspace.lua", view = "notes" },
      { name = "activity", plugin = "workspace.lua", view = "counts", size = 10 },
    } },
  },
  keys = {
    ["<prefix>H"] = "focus threads",
    ["<prefix>L"] = "focus notes",
    ["<prefix>J"] = "focus activity",
    ["<prefix>>"] = "resize width +4",
    ["<prefix><"] = "resize width -4",
  },
})
