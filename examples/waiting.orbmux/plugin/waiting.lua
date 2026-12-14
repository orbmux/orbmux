-- plugin/waiting.lua
orb.command("Waiting", function()
  orb.ui.threads({
    title = "Waiting for you",
    filter = function(thread)
      return thread.status == "waiting_for_you"
    end,
  })
end, { desc = "Show threads waiting for input" })
