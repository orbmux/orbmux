-- Kanban groups live threads. Moving the cursor never changes a thread's status.
local headings = { "Waiting", "Working", "Review", "Other" }
local labels = { waiting_for_you = "waiting", ready_for_review = "review", turn_finished = "finished" }
local limit = 60 -- Leave room for headings and clipping in the canvas budget.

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

---@param thread OrbPickerThread
local function matches(thread, query)
  if query == "" then return true end
  for _, value in ipairs({
    thread.thread_name, thread.workspace_name, thread.session_name,
    thread.provider or "", address(thread),
    thread.last_user_message or "", thread.last_agent_message or "",
  }) do
    local text = value:lower()
    for i = 1, #text - #query + 1 do
      if text:sub(i, i + #query - 1) == query then return true end
    end
  end
  return false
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
  canvas:text(1, 1, "Kanban  " .. total .. "    h/l groups  j/k cards", "Title")
  if count == 0 then
    canvas:text(3, 1, "No matches", "Comment")
    return
  end

  local wide = canvas.width >= 100
  local stride = math.floor((canvas.width + 2) / #headings)
  local width = wide and stride - 2 or canvas.width
  local row = 3
  for lane, cards in ipairs(groups) do
    local col = wide and (lane - 1) * stride + 1 or 1
    if wide then row = 3 end
    if wide or #cards > 0 then
      canvas:text(row, col, headings[lane] .. "  " .. #cards, "Accent")
      row = row + 1
    end

    local function line(text, style)
      canvas:text(row, col, text, style)
      -- Cover spill before drawing the next column. Rust clips whole glyphs.
      if wide and #text > width then
        canvas:text(row, col + width, string.rep(" ", #text - width))
      end
      row = row + 1
    end

    for _, index in ipairs(cards) do
      local thread = threads[index]
      local selected = canvas:thread(index, row, col, width, 2)
      local title = thread.thread_name
      -- Bound bytes without slicing a UTF-8 title in the middle of a character.
      if #title > 256 then title = thread.thread_id end
      local state = thread.pending_request or labels[thread.status] or thread.status
      if not thread.online then state = "offline" end
      -- States and addresses are ASCII. Mark a clipped address explicitly.
      local detail = "  " .. state .. "  " .. address(thread)
      if #detail > width then detail = detail:sub(1, width - 1) .. "…" end
      line((selected and "> " or "  ") .. title, selected and "Title" or "Normal")
      line(detail, "Comment")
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
  orb.keymap.set("h", move(-1, 0), { buffer = buf, desc = "previous group" })
  orb.keymap.set("l", move(1, 0), { buffer = buf, desc = "next group" })
  return buf, { regions = draw, threads = true, filter = true }
end)

orb.command("Kanban", function()
  orb.view.show("board")
end, { desc = "Browse live threads by status" })
