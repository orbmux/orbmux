-- Daily is an ordinary dashboard. The host owns forms, private titles and input.
local function thread_key(t)
  return t.execution_host .. "/" .. t.thread_id
end

local function owner(row)
  return row.session_host .. "/" .. row.session_id
end

-- Named reloads preserve region IDs across fresh views. Keep the full
-- session ID and shorten only the host when the pair exceeds 128 bytes.
local function session_region(row)
  local host, id = row.session_host, row.session_id
  if #host + 1 + #id > 128 then
    local a, b = 0, 0
    for i = 1, #host do
      local byte = host:byte(i)
      a = (a * 257 + byte) % 2147483647
      b = (b * 263 + byte) % 2147483629
    end
    -- '@' cannot appear in a host. Reserve 16 hex digits and the colon.
    host = host:sub(1, 128 - #id - 18) .. string.format("@%08x%08x", a, b)
  end
  return host .. ":" .. id
end

local function project(name)
  if name == "" then return "Unassigned" end
  return name or "All sessions"
end

local function move(step)
  return function(view)
    for i, item in ipairs(view.regions) do
      if item.id == view.selected then
        local next_item = view.regions[i + step]
        return next_item and next_item.id
      end
    end
    return view.regions[1] and view.regions[1].id
  end
end

-- Each thread costs three drawing calls, each session one. Leave room for
-- headings and empty states within the 256-call budget even at 50 columns.
local size = 50
local function pages(rows)
  return math.ceil(#rows / size)
end

local function bounds(rows, page)
  local start = math.max(0, math.min(page, pages(rows)) - 1) * size
  return start + 1, math.min(start + size, #rows)
end

local function label(name, limit)
  -- Keep the frame within its text budget without splitting UTF-8 characters.
  limit = limit or 126
  if #name <= limit then return name end
  local cut = limit
  while name:byte(cut) >= 128 and name:byte(cut) < 192 do cut = cut - 1 end
  return name:sub(1, cut - 1) .. "…"
end

local function session_path(row, active)
  local name = label(row.session_name)
  if active == nil then return label(project(row.workspace_name)) .. "/" .. name end
  return name
end

-- Keep the project, agent and host visible together. Compact labels never
-- become region IDs or action arguments. :Find exposes the full address.
local function detail(row, active, width)
  local execution = row.execution_host or row.session_host
  local id = row.thread_id or row.session_id
  local full = session_path(row, active)
  if row.provider then full = full .. "  " .. label(row.provider) end
  full = full .. "  " .. execution .. "/" .. id
  if #full <= width then return full end

  local host = label(execution, width >= 58 and 18 or width >= 48 and 11 or 8)
  local tail = host .. "/" .. label(id, 9)
  if row.provider then tail = label(row.provider, 8) .. "  " .. tail end
  -- Byte counts overestimate the width of the ellipsis by two cells.
  local budget = math.max(15, width - #tail - 2)
  local path = label(row.session_name, budget)
  if active == nil then
    local left = math.floor((budget - 1) / 2)
    path = label(project(row.workspace_name), left) .. "/" .. label(row.session_name, budget - left - 1)
  end
  return path .. "  " .. tail
end

local function priority(thread)
  if not thread.online then return 4 end
  if thread.status == "waiting_for_you" then return 1 end
  if thread.status == "ready_for_review" then return 2 end
  return 3
end

local status = { waiting_for_you = "waiting", ready_for_review = "review", turn_finished = "finished" }
local colors = { "Warning", "Success", "Normal", "Comment" }

orb.ui.dashboard("home", function()
  local buf = orb.buf.get_or_create("daily", { editable = false })
  local all, page = false, 1
  local ids = {}

  local function selected_project(data)
    if data.selected_session then
      for _, row in ipairs(data.sessions) do
        if owner(row) == data.selected_session then return row.workspace_name end
      end
    end
  end

  local function scope(data)
    if data.workspace ~= nil then return data.workspace end
    if not all then return selected_project(data) end
  end

  local function draw(canvas, live)
    local data = orb.dashboard.snapshot()
    local active = scope(data)
    local indices, counts, sessions, threads = {}, {}, {}, {}
    local groups = { {}, {}, {}, {} }
    local elsewhere = 0
    -- Bind Enter to the original live index, even when dashboard rows have
    -- a different order. Only the snapshot can supply rows for private titles.
    for i, t in ipairs(live) do indices[thread_key(t)] = i end
    for _, t in ipairs(data.threads) do
      if active == nil or t.workspace_name == active then
        if indices[thread_key(t)] then
          table.insert(groups[priority(t)], t)
          counts[owner(t)] = (counts[owner(t)] or 0) + 1
        end
      elseif data.workspace == nil and priority(t) == 1 then
        elsewhere = elsewhere + 1
      end
    end
    for _, group in ipairs(groups) do
      for _, t in ipairs(group) do table.insert(threads, t) end
    end
    -- Disable both rows on a collision, including across pages and filters.
    local next_ids, used = {}, {}
    for _, s in ipairs(data.sessions) do
      local key, id = owner(s), session_region(s)
      if used[id] then
        next_ids[used[id]] = nil
      else
        next_ids[key], used[id] = id, key
      end
      if active == nil or s.workspace_name == active then table.insert(sessions, s) end
    end

    local total = math.max(1, pages(threads), pages(sessions))
    page = math.min(total, page)
    local wide = canvas.width >= 96
    local summary = #groups[1] .. " waiting  ·  " .. #groups[2] .. " review"
    if elsewhere > 0 then summary = summary .. "  ·  " .. elsewhere .. " waiting elsewhere" end
    canvas:text(1, 1, "Daily · " .. label(project(active)), "Title")
    canvas:text(2, 1, summary, (#groups[1] + elsewhere > 0) and "Warning" or "Comment")
    local chooser = data.workspace ~= nil or selected_project(data) == nil
    local toggle = chooser and "scope" or (active ~= nil and "all" or "project")
    local motion = "Defaults  j/k move  o open  n compose  J sessions"
    local actions = "s session  w switch  W workspace  g " .. toggle
    canvas:text(3, 1, wide and (motion .. "  " .. actions) or motion, "Comment")
    if not wide then canvas:text(4, 1, actions, "Comment") end
    local y = wide and 5 or 6
    if total > 1 then
      canvas:text(y, 1, "Page " .. page .. "/" .. total .. "   [ previous  ] next", "Accent")
      y = y + 1
    end

    canvas:text(y, 1, "Threads  " .. #threads, "Accent")
    y = y + 1
    if #threads == 0 then
      canvas:text(y, 1, #sessions == 0 and "  Create a session first" or "  Select a session (J), then compose (n)", "Comment")
      y = y + 1
    end
    local first, last = bounds(threads, page)
    for i = first, last do
      local t = threads[i]
      local key = thread_key(t)
      local selected = canvas:thread(indices[key], y, 1, canvas.width, wide and 1 or 2)
      local state = t.online and (t.pending_request or status[t.status] or t.status) or "offline"
      canvas:text(y, 1, (selected and "> " or "  ") .. state, colors[priority(t)])
      local edge = wide and math.floor(canvas.width / 2) or canvas.width
      if edge > 15 then canvas:title(t, y, 15, edge - 15) end
      if wide then
        canvas:text(y, edge + 1, detail(t, active, canvas.width - edge), "Comment")
        y = y + 1
      else
        canvas:text(y + 1, 3, detail(t, active, canvas.width - 2), "Comment")
        y = y + 2
      end
    end

    y = y + 1
    canvas:text(y, 1, "Sessions  " .. #sessions, "Accent")
    if #sessions == 0 then canvas:text(y + 1, 1, "  No sessions. Press s to create one.", "Comment") end
    first, last = bounds(sessions, page)
    for i = first, last do
      local s = sessions[i]
      local key = owner(s)
      local id = next_ids[key]
      y = y + 1
      local selected = id and canvas:region(id, y, 1, canvas.width, 1)
      local state = counts[key] or "empty"
      if not s.online then state = "offline" end
      if s.deletion_pending then state = "deleting" end
      if not id then state = "ambiguous" end
      local marker = (selected and "> " or "  ") .. (key == data.selected_session and "* " or "  ")
      local prefix = marker .. "[" .. state .. "]  "
      canvas:text(y, 1, prefix .. detail(s, active, canvas.width - #prefix))
    end
    ids = next_ids
  end

  local function map(key, desc, callback)
    orb.keymap.set(key, callback, { buffer = buf, desc = desc })
  end
  map("j", "next row", move(1))
  map("k", "previous row", move(-1))
  map("J", "first session on this page", function(view)
    for _, item in ipairs(view.regions) do
      if not item.thread then return item.id end
    end
  end)
  map("[", "previous page", function() page = math.max(1, page - 1) end)
  map("]", "next page", function() page = page + 1 end)
  map("w", "choose workspace", function() orb.dashboard.request("workspace.browse") end)
  map("W", "new workspace", function() orb.dashboard.request("workspace.create") end)
  map("s", "new session", function() orb.dashboard.request("session.create") end)
  map("g", "toggle project or choose scope", function()
    local data = orb.dashboard.snapshot()
    if data.workspace ~= nil or selected_project(data) == nil then
      orb.dashboard.request("workspace.browse")
    else
      all, page = not all, 1
    end
  end)

  -- Every action resolves the selected address against this callback's rows.
  local function action(key, desc, session_op, thread_op)
    map(key, desc, function(view)
      if not view.selected then return end
      local data, parent = orb.dashboard.snapshot(), nil
      local active = scope(data)
      for _, t in ipairs(data.threads) do
        if thread_key(t) == view.selected and (active == nil or t.workspace_name == active) then
          if thread_op then
            if t.online then orb.dashboard.request(thread_op, t) end
            return
          end
          if session_op == "thread.create" then parent = owner(t) end
          break
        end
      end
      for _, s in ipairs(data.sessions) do
        local address = owner(s)
        if (ids[address] == view.selected or address == parent) and
            (active == nil or s.workspace_name == active) then
          if session_op == "session.membership" and s.workspace_name ~= "" then return end
          if s.online and not s.deletion_pending then orb.dashboard.request(session_op, s) end
          return
        end
      end
    end)
  end
  action("o", "open thread or select session", "session.select", "thread.open")
  action("n", "compose in session", "thread.create")
  action("e", "rename", "session.rename", "thread.rename")
  action("m", "assign unassigned session", "session.membership")
  return buf, { regions = draw, threads = true }
end)
