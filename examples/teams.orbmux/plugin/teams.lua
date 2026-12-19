-- The same proposal can be reused by a command and a prefix mapping.
local function preview()
  orb.team.preview({
    developer = { work = "Fix the retry bug and add a regression test." },
    reviewer = { work = "Check that retrying the same request creates only one thread." },
  })
end

orb.command("Teams", preview, { desc = "Preview the retry fix and review" })
orb.keymap.set("<prefix>T", "<cmd>Teams<cr>", { desc = "Preview the pair" })
