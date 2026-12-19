-- Add this to ~/.config/orbmux/init.lua alongside any existing plug.setup call.
-- These names match personal scripts in ~/.config/orbmux/plugin/.
require("plug").place({
  ["scratch.lua"] = "popup",
  ["board.lua"] = "vsplit",
  ["worklog.lua"] = "vsplit",
})
