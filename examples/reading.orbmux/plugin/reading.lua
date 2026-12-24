-- Use the reader alone, or open it in a window with a selection preview.
---@param view OrbReaderView
local function read(view)
  local mode = view.following and "Live" or "History"
  local readable = 0
  for _, entry in ipairs(view.entries) do
    if view.text(entry.id) then readable = readable + 1 end
  end
  local label = mode .. " " .. view.address .. " · readable " .. readable
  return { { text = label }, "transcript", "status" }
end

orb.ui.reader("live", read)

orb.ui.dashboard("preview", function()
  local buffer = orb.buf.get_or_create("preview", { editable = false })
  local address

  ---@param thread OrbThread
  local function show(thread)
    address = thread.execution_host .. "/" .. thread.thread_id
  end
  orb.export("show", show)

  ---@param canvas OrbLiveCanvas
  ---@param threads OrbPickerThread[]
  local function draw(canvas, threads)
    for _, thread in ipairs(threads) do
      if thread.online and thread.execution_host .. "/" .. thread.thread_id == address then
        canvas:text(1, 1, "Preview  " .. address, "Title")
        canvas:text(2, 1, thread.pending_request or thread.status, "Accent")
        return
      end
    end
    canvas:text(1, 1, "Select an online thread", "Comment")
  end
  return buffer, { threads = true, regions = draw }
end)
