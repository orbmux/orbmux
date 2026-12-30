-- Orbmux dashboard v1. Copy with: orbmux plug source dashboard
-- Each window gets its own buffer. The host fills the slots with live rows,
-- so titles, activity and pending questions stay out of the Lua runtime.
local function panels(mode, archived)
  local keys = { j = "next", k = "previous", n = "new" }
  if mode == "sessions" then
    keys.Tab = "archives"
    keys.Esc = "back"
    return {
      title = archived and "Archived sessions" or "Active sessions",
      empty = archived and "No archived sessions" or "No active sessions",
      keys = keys,
      hints = {
        "@archive", "@delete", "@open",
        archived and "Tab active" or "Tab archived", "@new", "Esc all threads", "@switch",
      },
    }
  end

  keys.A = "archives"
  keys.p = "pairs"
  local hints = { "@open", "@archive", archived and "A active" or "A archived", "@switch" }
  if mode == "members" then
    keys.Esc = "back"
    hints[#hints + 1] = "Esc sessions"
  else
    keys.s = "sessions"
    keys.Tab = "panels"
    hints[#hints + 1] = "s sessions"
  end
  hints[#hints + 1] = "@new"
  if mode ~= "members" then hints[#hints + 1] = "@tab" end
  hints[#hints + 1] = "@pairs"
  hints[#hints + 1] = "? keys"
  return {
    keys = keys, hints = hints,
    title = archived and "Archived threads" or nil,
    empty = archived and "No archived threads" or "No active sessions",
    empty_session = "No threads",
    activity = true, model = true,
  }
end

orb.ui.dashboard("dashboard", function()
  return orb.buf.get_or_create("dashboard", { editable = false }), { panels = panels }
end)
