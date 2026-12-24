-- First step. Leave the reader and composer at their defaults.
local plug = require("plug")
plug.setup({ { dir = "dashboard.orbmux", name = "inbox" } })
plug.dashboard({ plugin = "inbox", view = "home" })
