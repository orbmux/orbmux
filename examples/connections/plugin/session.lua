-- Show the activity of the owning session in this window's workspace.
orb.ui.dashboard("activity", function()
  local buf = orb.buf.get_or_create("session", { editable = false })
  local session
  orb.export("show", function(value) session = value end)

  ---@param canvas OrbLiveCanvas
  ---@param threads OrbPickerThread[]
  local function draw(canvas, threads)
    if not session then
      canvas:text(1, 1, "Select a session", "Comment")
      return
    end
    local total, waiting, working = 0, 0, 0
    for _, thread in ipairs(threads) do
      if thread.session_host == session.host and thread.session_id == session.id then
        total = total + 1
        if thread.online and thread.status == "waiting_for_you" then waiting = waiting + 1 end
        if thread.online and thread.status == "working" then working = working + 1 end
      end
    end
    canvas:text(1, 1, "Session  " .. session.host .. "/" .. session.id, "Title")
    canvas:text(2, 1, total .. (total == 1 and " visible thread" or " visible threads"))
    canvas:text(3, 1, waiting .. " waiting for you")
    canvas:text(4, 1, working .. " working")
  end
  return buf, { threads = true, regions = draw }
end)
