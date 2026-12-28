-- Only a user-initiated attachment can choose a view. Keep the editor in focus.
orb.on("OrbAttached", function(event)
  if (event.waiting or 0) > 0 then return "dashboard" end
  return "resume"
end)
