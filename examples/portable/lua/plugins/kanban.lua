-- Example sources. Use the repositories and options from your board's author.
return {
  {
    "alice/kanban.orbmux",
    name = "kanban",
    dependencies = { "alice/cards.orbmux" },
    cmd = "Kanban",
    keys = { { "<prefix>K", "<cmd>Kanban<cr>", desc = "Open board" } },
    opts = { title = "My board" },
  },
}
