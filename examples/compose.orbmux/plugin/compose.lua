orb.command("Draft", orb.thread.compose, {
  desc = "Write a new prompt in this session",
})

orb.keymap.set("<prefix>N", "<cmd>Draft<cr>", {
  desc = "Open the thread composer",
})
