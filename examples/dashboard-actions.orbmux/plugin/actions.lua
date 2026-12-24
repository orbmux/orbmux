-- Select this dashboard in init.lua with
-- require("plug").dashboard({ plugin = "actions.lua", view = "sessions" })

orb.command("NewWorkspace", function()
  orb.dashboard.request("workspace.create")
end)

orb.command("RenameWorkspace", function()
  local data = orb.dashboard.snapshot()
  for _, workspace in ipairs(data.workspaces) do
    if workspace.name ~= "" and workspace.name == data.workspace then
      orb.dashboard.request("workspace.rename", workspace)
      return
    end
  end
end)

local function move(step)
  ---@param view OrbRegionContext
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

orb.ui.dashboard("sessions", function()
  local buf = orb.buf.get_or_create("sessions", { editable = false })
  local mode, host_name = "active", nil

  -- A region ID must fit in 128 bytes. Intern the full address, including
  -- the kind because a session and a thread can share the same address.
  local ids, serial = {}, 0
  local function id(kind, address)
    local key = kind .. ":" .. address
    if not ids[key] then
      serial = serial + 1
      ids[key] = tostring(serial)
    end
    return ids[key]
  end

  -- Keep only the host name across callbacks. A request needs a fresh row.
  local function host(data)
    for _, row in ipairs(data.hosts) do
      if row.online and (host_name == nil or host_name == row.host) then
        return row
      end
    end
  end

  ---@param canvas OrbRegionCanvas
  local function draw(canvas)
    local data = orb.dashboard.snapshot(mode)
    local workspace = data.workspace == "" and "Unassigned" or data.workspace
    local heading = mode == "active" and "Active" or "Archived"
    local chosen = host(data)
    if chosen then host_name = chosen.host end
    canvas:text(1, 1, heading .. " · " .. (workspace or "All sessions"), "Title")
    canvas:text(2, 1, "j/k move   o open   s session   n compose   w workspaces   A archives")
    canvas:text(3, 1, "h host  " .. (chosen and chosen.host or "offline") ..
      "   Current  " .. (data.selected_session or "-"), "Comment")
    local y = 5
    for _, session in ipairs(data.sessions) do
      if y > 104 then break end
      local address = session.session_host .. "/" .. session.session_id
      local selected = canvas:region(id("session", address), y, 1, canvas.width, 1)
      local name = session.session_name
      if #name > 256 then name = session.session_id end
      local label = (selected and "> " or "  ") .. "Session  " .. name .. "  " .. address
      canvas:text(y, 1, label .. (session.online and "" or "  offline"))
      y = y + 1
    end
    for _, thread in ipairs(data.threads) do
      if y > 104 then break end
      local address = thread.execution_host .. "/" .. thread.thread_id
      local selected = canvas:region(id("thread", address), y, 1, canvas.width, 1)
      local label = (selected and "> " or "  ") .. "Thread   " .. address .. "  "
      if not thread.online then label = label .. "offline  " end
      canvas:text(y, 1, label)
      -- This prefix is ASCII, so its byte length equals its width in cells.
      if canvas.width > #label then
        canvas:title(thread, y, #label + 1, canvas.width - #label)
      end
      y = y + 1
    end
    if y == 5 then canvas:text(y, 1, "No rows", "Comment") end
    if #data.sessions + #data.threads > 100 then
      canvas:text(y, 1, "Showing 100 rows. Press w to narrow the workspace.", "Comment")
    end
  end

  local function map(key, desc, callback)
    orb.keymap.set(key, callback, { buffer = buf, desc = desc })
  end
  map("j", "next", move(1))
  map("k", "previous", move(-1))
  map("A", "archives", function()
    mode = mode == "active" and "archived" or "active"
  end)
  map("s", "new session", function() orb.dashboard.request("session.create") end)
  map("w", "workspaces", function() orb.dashboard.request("workspace.browse") end)
  map("h", "next host", function()
    local online = {}
    local index = 0
    for _, row in ipairs(orb.dashboard.snapshot().hosts) do
      if row.online then
        online[#online + 1] = row.host
        if row.host == host_name then index = #online end
      end
    end
    if #online > 0 then host_name = online[index % #online + 1] end
  end)

  -- Resolve the selection again on every key, never by its screen position.
  local function action(key, desc, session_op, thread_op)
    map(key, desc, function(view)
      local data = orb.dashboard.snapshot(mode)
      if session_op then
        for _, row in ipairs(data.sessions) do
          if view.selected == id("session", row.session_host .. "/" .. row.session_id) then
            if session_op == "thread.create" then
              local chosen = host(data)
              if chosen then orb.dashboard.request("thread.create", row, chosen) end
            else
              orb.dashboard.request(session_op, row)
            end
            return
          end
        end
      end
      if thread_op then
        for _, row in ipairs(data.threads) do
          if view.selected == id("thread", row.execution_host .. "/" .. row.thread_id) then
            orb.dashboard.request(thread_op, row)
            return
          end
        end
      end
    end)
  end
  action("o", "open", "session.select", "thread.open")
  action("n", "compose", "thread.create")
  action("e", "rename", "session.rename", "thread.rename")
  action("m", "membership", "session.membership")
  action("p", "pair", nil, "thread.pair")
  action("d", "delete", "session.delete")
  action("a", "archive", "session.archive", "thread.archive")
  action("r", "restore", "session.restore", "thread.restore")
  return buf, { regions = draw }
end)
