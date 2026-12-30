-- Kanban groups live threads. Moving the cursor never changes a thread's status.
local headings = { "Waiting", "Working", "Review", "Other" }
local labels = { waiting_for_you = "waiting", ready_for_review = "review", turn_finished = "finished" }
local limit = 60 -- Keep the board readable. Filter before taking this slice.

---@param thread OrbPickerThread
local function group(thread)
  if not thread.online then return 4 end
  if thread.status == "waiting_for_you" then return 1 end
  if thread.status == "working" then return 2 end
  if thread.status == "ready_for_review" then return 3 end
  return 4
end

---@param thread OrbPickerThread
local function address(thread)
  return thread.execution_host .. "/" .. thread.thread_id
end

local function state(thread)
  if not thread.online then return "offline" end
  return thread.pending_request or labels[thread.status] or thread.status
end

---@param thread OrbPickerThread
local function matches(thread, query)
  if query == "" then return true end
  for _, value in ipairs({
    thread.thread_name, thread.workspace_name, thread.session_name,
    thread.provider or "", address(thread), state(thread),
    thread.last_user_message or "", thread.last_agent_message or "",
  }) do
    local text = value:lower()
    for i = 1, #text - #query + 1 do
      if text:sub(i, i + #query - 1) == query then return true end
    end
  end
  return false
end

-- Lua has no terminal width function. Budget at most two cells per non-ASCII
-- code point and leave the final grapheme rendering to Orbmux.
local function fit(text, width)
  if #text <= width then return text end
  if width < 2 then return "…" end
  local cells, cut = 0, 0
  for i = 1, #text do
    local byte = text:byte(i)
    if byte < 128 or byte >= 192 then
      cells = cells + (byte < 128 and 1 or 2)
      if cells > width then return text:sub(1, cut) .. "…" end
    end
    if cells < width then cut = i end
  end
  return text
end

-- Keep both halves of a long address visible, even in a four-lane layout.
local function compact(thread, width)
  local host, id = thread.execution_host, thread.thread_id
  local available = math.max(4, width - 1)
  local left = math.max(available - #id, math.floor(available / 2))
  left = math.min(#host, left)
  return fit(host, left) .. "/" .. fit(id, available - left)
end

---@param canvas OrbLiveCanvas
---@param threads OrbPickerThread[]
---@param query string
local function draw(canvas, threads, query)
  local groups = { {}, {}, {}, {} }
  local count = 0
  query = query:lower()
  for index, thread in ipairs(threads) do
    if matches(thread, query) then
      count = count + 1
      if count <= limit then
        table.insert(groups[group(thread)], index) -- Keep the original snapshot index.
      end
    end
  end

  local total = count > limit and (limit .. " of " .. count) or tostring(count)
  canvas:text(1, 1, "Kanban  " .. total .. "    / filter   Enter open   q close", "Title")
  canvas:text(2, 1, "h/l lanes   j/k cards", "Comment")
  if count == 0 then
    canvas:text(4, 1, query == "" and "No threads" or "No matches", "Comment")
    return
  end

  local wide = canvas.width >= 100
  local stride = math.floor((canvas.width + 2) / #headings)
  local width = wide and stride - 2 or canvas.width
  local row = 4
  for lane, cards in ipairs(groups) do
    local col = wide and (lane - 1) * stride + 1 or 1
    if wide then row = 4 end
    if wide or #cards > 0 then
      canvas:text(row, col, headings[lane] .. "  " .. #cards, "Accent")
      row = row + 1
    end

    for _, index in ipairs(cards) do
      local thread = threads[index]
      local selected = canvas:thread(index, row, col, width, 2)
      local title = (selected and "> " or "  ") .. thread.thread_name
      local prefix = "  " .. state(thread) .. "  "
      local detail = prefix .. compact(thread, width - #prefix)
      -- Bound even a very wide terminal by the canvas's 64 KiB text limit.
      canvas:text(row, col, fit(title, math.min(width, 256)), selected and "Title" or "Normal")
      canvas:text(row + 1, col, width >= #prefix + 5 and detail or fit(detail, width), thread.online and "Comment" or "Warning")
      row = row + 2
    end
    if #cards > 0 then row = row + 1 end
  end
end

local function move(across, down)
  -- Use this view's displayed cards, even when two panes share the buffer.
  ---@param view OrbRegionContext
  return function(view)
    local groups = { {}, {}, {}, {} }
    local active, position
    for _, item in ipairs(view.regions) do
      local lane = group(view.threads[item.thread])
      local cards = groups[lane]
      table.insert(cards, item.id)
      if item.id == view.selected then active, position = lane, #cards end
    end
    if not active then return view.regions[1] and view.regions[1].id end
    if across == 0 then return groups[active][position + down] end

    local lane = active + across
    while groups[lane] do
      local target = groups[lane]
      if #target > 0 then return target[math.min(position, #target)] end
      lane = lane + across
    end
  end
end

orb.view.define("board", function()
  local buf = orb.buf.get_or_create("kanban", {
    editable = false, text = "Kanban detached. Run :Kanban to reopen the board.",
  })
  orb.keymap.set("j", move(0, 1), { buffer = buf, desc = "next card" })
  orb.keymap.set("k", move(0, -1), { buffer = buf, desc = "previous card" })
  orb.keymap.set("h", move(-1, 0), { buffer = buf, desc = "previous lane" })
  orb.keymap.set("l", move(1, 0), { buffer = buf, desc = "next lane" })
  return buf, { regions = draw, threads = true, filter = true }
end)

orb.command("Kanban", function()
  orb.view.show("board")
end, { desc = "Browse live threads by status" })
