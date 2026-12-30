-- Save folds per view. Orbmux tracks the selection in each window.
local columns = {
  { id = "plan", title = "Plan", card = "Choose scope" },
  { id = "build", title = "Build", card = "Write tests" },
  { id = "review", title = "Review", card = "Read patch" },
}
local restored, by_view = {}, {}

orb.lifecycle({
  on_save = function()
    -- Each board contributes at most four values to the 256-value budget.
    local count = 0
    for _ in pairs(by_view) do
      count = count + 1
      if count > 60 then return nil end
    end
    return { version = 1, collapsed = by_view }
  end,
  on_restore = function(old)
    assert(old.version == 1)
    restored = old.collapsed
  end,
})

---@param canvas OrbRegionCanvas
local function draw(canvas, collapsed)
  canvas:text(1, 1, "Columns v1    h/l move    x toggle", "Title")
  for i, column in ipairs(columns) do
    local left = 1 + (i - 1) * 16
    local selected = canvas:region(column.id, 3, left, 14, 1)
    local prefix = selected and "> " or "  "
    local folded = collapsed[column.id]
    canvas:text(3, left, prefix .. column.title .. (folded and " [+]" or " [-]"))
    if not folded then canvas:text(4, left + 2, column.card) end
  end
end

local function move(delta)
  ---@param view OrbRegionContext
  return function(view)
    if not view.selected then return columns[1].id end
    for i, column in ipairs(columns) do
      if column.id == view.selected then
        local target = columns[i + delta]
        return target and target.id
      end
    end
  end
end

orb.view.define("columns", function()
  local key = orb.view.id()
  local collapsed = by_view[key] or restored[key] or {}
  by_view[key] = collapsed
  local buf = orb.buf.get_or_create("columns", {
    editable = false, text = "Run :Columns to reopen the board.",
  })
  orb.keymap.set("h", move(-1), { buffer = buf, desc = "previous column" })
  orb.keymap.set("l", move(1), { buffer = buf, desc = "next column" })
  orb.keymap.set("x", function(view)
    local id = view.selected
    if id then collapsed[id] = not collapsed[id] end
    return id
  end, { buffer = buf, desc = "toggle column" })
  return buf, { regions = function(canvas) draw(canvas, collapsed) end }
end)

orb.command("Columns", function()
  orb.view.show("columns")
end, { desc = "Open the collapsible board" })
