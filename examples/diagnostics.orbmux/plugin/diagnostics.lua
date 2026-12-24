-- Only public, fixed labels go into this client's :Messages history.
local stages = { "Plan", "Build" }

local function move(delta)
  ---@param view OrbRegionContext
  return function(view)
    for i, stage in ipairs(stages) do
      if stage == view.selected then
        local target = stages[i + delta]
        if target then
          orb.log.debug("Selected " .. target)
        else
          orb.log.warn("No more rows")
        end
        return target
      end
    end
    return stages[1]
  end
end

---@param canvas OrbRegionCanvas
local function draw(canvas)
  canvas:text(1, 1, "Trace    j/k move    x log an error", "Title")
  for i, stage in ipairs(stages) do
    local selected = canvas:region(stage, i + 1, 1, canvas.width, 1)
    canvas:text(i + 1, 1, (selected and "> " or "  ") .. stage)
  end
end

orb.view.define("trace", function()
  local buf = orb.buf.get_or_create("trace", { editable = false })
  orb.keymap.set("j", move(1), { buffer = buf, desc = "Next stage" })
  orb.keymap.set("k", move(-1), { buffer = buf, desc = "Previous stage" })
  orb.keymap.set("x", function()
    orb.log.error("Sample error")
  end, { buffer = buf, desc = "Log a sample error" })
  return buf, { regions = draw }
end)

orb.command("Trace", function()
  orb.log.info("Board opened")
  orb.view.show("trace")
end, { desc = "Trace a local mapping in :Messages" })
