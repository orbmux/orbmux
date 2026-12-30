local heading = "{{command}}"

local function draw(canvas, threads)
  canvas:text(1, 1, heading, "Title")
  if #threads == 0 then canvas:text(2, 1, "No threads", "Comment") end
  for index, thread in ipairs(threads) do
    if index > 255 then break end -- Reserve one draw call for the heading.
    local row = index + 1
    local selected = canvas:thread(index, row, 1, canvas.width, 1)
    canvas:text(row, 1, (selected and "> " or "  ") .. thread.thread_name)
  end
end

local function move(delta)
  return function(view)
    local rows = view.regions
    for i, row in ipairs(rows) do
      if row.id == view.selected then
        local target = rows[i + delta]
        return target and target.id
      end
    end
    return rows[1] and rows[1].id
  end
end

return function()
  local buf = orb.buf.get_or_create("board", { editable = false })
  orb.keymap.set("j", move(1), { buffer = buf, desc = "Next thread" })
  orb.keymap.set("k", move(-1), { buffer = buf, desc = "Previous thread" })
  return buf, { regions = draw, threads = true }
end
