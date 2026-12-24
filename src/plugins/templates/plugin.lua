local board = require("{{module}}")

orb.view.define("board", board)
orb.command("{{command}}", function()
  orb.view.show("board")
end, { desc = "Browse live threads" })
