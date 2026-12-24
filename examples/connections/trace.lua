-- Test with the event fixture in docs/plugins.md.
local title = "No selection"
orb.on("ThreadSelected", function(event)
  orb.emit("trace.lua:Seen", { window = event.window, id = event.thread.thread_id })
end)
orb.on("trace.lua:Seen", function(event)
  title = event.data.window .. " picked " .. event.data.id
end)
orb.command("Trace", function()
  orb.ui.threads({ title = title, filter = function() return true end })
end)
