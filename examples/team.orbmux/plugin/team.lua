orb.command("Team", function()
  orb.team.preview({
    developer = {
      work = "Fix the retry bug and add a regression test.",
    },
    reviewer = {
      -- host = "buildbox",
      -- provider = "pi",
      work = "Check that retrying the same request creates only one thread.",
    },
  })
end, { desc = "Preview a developer and reviewer pair" })
