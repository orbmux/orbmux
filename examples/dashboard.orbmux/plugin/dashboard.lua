-- A dashboard is a named view. The user's init.lua decides which one to show.
local function matches(text, query)
  if query == "" then return true end
  text = text:lower()
  for i = 1, #text - #query + 1 do
    if text:sub(i, i + #query - 1) == query then return true end
  end
  return false
end

---@param canvas OrbLiveCanvas
---@param threads OrbPickerThread[]
---@param query string
local function draw(canvas, threads, query)
  canvas:text(1, 1, "Threads    j/k move    / filter    Enter open", "Title")
  query = query:lower()
  local row = 2
  for index, thread in ipairs(threads) do
    local address = thread.execution_host .. "/" .. thread.thread_id
    local state = thread.online and (thread.pending_request or thread.status) or "offline"
    local title = thread.thread_name
    if matches(title, query) or matches(address, query) or matches(state, query) then
      -- Bound the drawing budget without splitting a UTF-8 title.
      if row > 101 then
        canvas:text(row, 1, "Showing 100 matches. Press / to narrow.", "Comment")
        return
      end
      if #title > 256 then title = thread.thread_id end
      local selected = canvas:thread(index, row, 1, canvas.width, 1)
      local marker = selected and "> " or "  "
      canvas:text(row, 1, marker .. state .. "  " .. title .. "  " .. address)
      row = row + 1
    end
  end
  if row == 2 then canvas:text(row, 1, "No matching threads", "Comment") end
end

local function move(step)
  ---@param view OrbRegionContext
  return function(view)
    for i, item in ipairs(view.regions) do
      if item.id == view.selected then
        local target = view.regions[i + step]
        return target and target.id
      end
    end
    return view.regions[1] and view.regions[1].id
  end
end

orb.ui.dashboard("home", function()
  local buf = orb.buf.get_or_create("threads", { editable = false })
  orb.keymap.set("j", move(1), { buffer = buf, desc = "next" })
  orb.keymap.set("k", move(-1), { buffer = buf, desc = "previous" })
  return buf, { regions = draw, threads = true, filter = true }
end)
