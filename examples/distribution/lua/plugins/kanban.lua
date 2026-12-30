-- Replace both fictional sources with the board and library you trust.
return {
  {
    "team/kanban",
    dependencies = { "bob/base" },
    cmd = "Kanban",
    keys = { { "<prefix>K", "<cmd>Kanban<cr>", desc = "Open Kanban" } },
    opts = { title = "My board" },
  },
}
