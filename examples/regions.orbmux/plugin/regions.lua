-- A small read-only list. Each open view keeps its own selection.
orb.command("Steps", function()
  local buf = orb.buf.get_or_create("steps", { editable = false, text = "Plan\nImplement\nReview" })

  local function move(delta)
    ---@param view OrbRegionContext
    return function(view)
      for i, item in ipairs(view.regions) do
        if item.id == view.selected then
          local next_item = view.regions[i + delta]
          return next_item and next_item.id
        end
      end
      if view.regions[1] then return view.regions[1].id end
    end
  end

  orb.keymap.set("j", move(1), { buffer = buf, desc = "next" })
  orb.keymap.set("k", move(-1), { buffer = buf, desc = "previous" })

  ---@param canvas OrbRegionCanvas
  local function draw(canvas)
    canvas:text(1, 1, "Steps", "Title")
    local function step(row, id, label)
      local selected = canvas:region(id, row, 1, canvas.width, 1)
      canvas:text(row, 1, (selected and "> " or "  ") .. label)
    end
    step(2, "plan", "Plan")
    step(3, "code", "Implement")
    step(4, "review", "Review")
  end

  orb.view.open(buf, { regions = draw })
end)
