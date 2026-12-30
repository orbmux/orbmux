-- One local preference. A missing or deleted key defaults to showing details.
orb.view.define("preferences", function()
  local buf = orb.buf.get_or_create("preferences", { editable = false })
  local details, meta = orb.storage.get("details")
  local notice

  local function changed(value, snapshot)
    details, meta = value, snapshot
  end
  local stop, reason = orb.storage.watch("details", changed)
  if not stop then notice = reason end

  local function save(reset)
    if not meta.fresh then
      notice = "Refresh before editing"
      return
    end
    local result
    if reset then
      result = orb.storage.delete("details", meta.revision)
    else
      result = orb.storage.set("details", details == false, meta.revision)
    end
    if result.status == "conflict" then
      notice = "Changed elsewhere. Review before retrying."
    elseif result.status == "rejected" then
      notice = result.error or "Could not save details"
    else
      notice = nil
    end
    -- Read the actual winner, including another client's concurrent edit.
    changed(orb.storage.get("details"))
  end

  local function map(key, desc, fn)
    orb.keymap.set(key, function()
      fn()
      return "details"
    end, { buffer = buf, desc = desc })
  end
  map("t", "Toggle details", function() save(false) end)
  map("d", "Restore default", function() save(true) end)
  map("r", "Refresh", function()
    notice = nil
    changed(orb.storage.get("details"))
  end)
  map("s", "Stop watching", function()
    if stop then stop() end
    stop = nil
  end)

  ---@param canvas OrbRegionCanvas
  local function draw(canvas)
    canvas:region("details", 1, 1, canvas.width, 1)
    local state = details == false and "off" or "on"
    local label = meta.error and "Details unavailable" or "Press r to refresh details"
    if meta.fresh then
      label = "Details " .. state .. " · " .. meta.status .. " · r" .. meta.revision
    end
    canvas:text(1, 1, label, "Title")
    canvas:text(2, 1, "t toggle   d default   r refresh")
    canvas:text(3, 1, stop and "s stop watching" or "Watch stopped")
    if details ~= false and meta.fresh then
      canvas:text(4, 1, "Missing or deleted settings use the default.")
    end
    if notice or meta.error then canvas:text(5, 1, notice or meta.error) end
  end
  return buf, { regions = draw }
end)

orb.command("Preferences", function()
  orb.view.show("preferences")
end, { desc = "Choose whether to show details" })
