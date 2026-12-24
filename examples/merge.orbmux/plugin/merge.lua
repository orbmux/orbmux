-- :Plug storage merge.lua counters PROFILE   (workspace)
-- :Plug storage merge.lua totals PROFILE     (daemon)
-- Start with s. Edit the left counter offline and the right on a peer.
-- Compare automatic replay with "orbmux plug storage-queue review".

-- This function runs in isolation. Keep all its logic inside the function.
local function merge(c)
  if c.key ~= "merged" and c.key ~= "manual" then return nil end
  if c.local_deleted or c.remote_deleted then return nil end
  for _, name in ipairs({ "base", "local_value", "remote_value" }) do
    local pair = c[name]
    if type(pair) ~= "table" then return nil end
    for k in pairs(pair) do
      if k ~= "left" and k ~= "right" then return nil end
    end
    if type(pair.left) ~= "number" or type(pair.right) ~= "number" then return nil end
  end

  local result = {}
  for _, field in ipairs({ "left", "right" }) do
    local base, ours, theirs = c.base[field], c.local_value[field], c.remote_value[field]
    if ours == base then
      result[field] = theirs
    elseif theirs == base then
      result[field] = ours
    else
      -- Even equal increments could represent two separate events.
      return nil
    end
  end
  return result
end

local function define(name, db, configure)
  orb.view.define(name, function()
    configure()
    local buf = orb.buf.get_or_create(name, { editable = false })
    local rows = { { key = "merged" }, { key = "manual" } }
    local notice
    for _, row in ipairs(rows) do
      assert(db.watch(row.key, function(value, meta)
        row.value, row.meta = value, meta
      end))
    end

    local function edit(row, field)
      local value, meta = row.value, row.meta
      if not meta or meta.blocked or not (meta.fresh or meta.offline) then return end
      if not field then
        if meta.status ~= "missing" then return end
        value = { left = 0, right = 0 }
      elseif type(value) == "table" and type(value[field]) == "number" then
        value[field] = value[field] + 1
      else
        return
      end
      local result = db.set(row.key, value, meta.revision)
      row.value, row.meta = db.get(row.key)
      if result.status == "conflict" then
        notice = "Changed elsewhere. Review before retrying."
      elseif result.error then
        notice = result.error
      end
    end

    local function map(key, desc, field)
      orb.keymap.set(key, function()
        notice = nil
        for _, row in ipairs(rows) do edit(row, field) end
      end, { buffer = buf, desc = desc })
    end
    map("s", "Seed missing counters")
    map("l", "Increment left", "left")
    map("r", "Increment right", "right")

    return buf, { regions = function(c)
      for i, row in ipairs(rows) do
        local value, meta = row.value, row.meta
        local text = "loading"
        if meta then
          text = meta.status
          if type(value) == "table" then
            text = tostring(value.left) .. "/" .. tostring(value.right)
          end
          text = text .. " r" .. meta.revision
          if meta.blocked then
            text = text .. " blocked"
          elseif meta.pending > 0 then
            text = text .. " pending " .. meta.pending
          end
        end
        c:region(row.key, i, 1, c.width, 1)
        c:text(i, 1, row.key .. " " .. text)
      end
      c:text(4, 1, "s seed   l left   r right")
      if notice then c:text(5, 1, notice) end
    end }
  end)
end

define("counters", orb.storage.workspace, function()
  assert(orb.storage.workspace.on_conflict(merge))
  assert(orb.storage.workspace.conflict_policy("manual", "manual"))
end)

define("totals", orb.storage.daemon, function()
  assert(orb.storage.daemon.on_conflict(merge))
  assert(orb.storage.daemon.conflict_policy("manual", "manual"))
end)
