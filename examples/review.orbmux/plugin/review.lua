orb.command("NextReview", function()
  orb.thread.next({ status = "ready_for_review" })
end, { desc = "Open the next submitted result" })

orb.keymap.set("<prefix>R", "<cmd>NextReview<cr>", {
  desc = "Next review",
})
