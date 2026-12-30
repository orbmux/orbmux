-- Keep the selected address local to this instance of the view.
orb.ui.dashboard("details", function()
  local buf = orb.buf.get_or_create("details", { editable = false })
  local host, id

  ---@param thread OrbThread
  local function preview(thread)
    host, id = thread.execution_host, thread.thread_id
  end
  orb.export("preview", preview)

  ---@param canvas OrbLiveCanvas
  ---@param threads OrbPickerThread[]
  local function draw(canvas, threads)
    for _, thread in ipairs(threads) do
      if thread.execution_host == host and thread.thread_id == id then
        canvas:text(1, 1, "Preview  " .. thread.thread_name, "Title")
        canvas:text(2, 1, "Address  " .. host .. "/" .. id)
        canvas:text(3, 1, "Agent    " .. (thread.provider or "unknown"))
        local state = thread.online and (thread.pending_request or thread.status) or "offline"
        canvas:text(4, 1, "State    " .. state)
        return
      end
    end
    canvas:text(1, 1, "Select a visible thread", "Comment")
  end
  return buf, { threads = true, regions = draw }
end)
