local state = { count = 0 }

local function bump(delta)
  state.count = state.count + delta
  return state.count
end

local function render()
  return "Counter " .. state.count
end

orb.dev.expose({ state = state, bump = bump, render = render })

---@param canvas OrbRegionCanvas
local function draw(canvas)
  canvas:text(1, 1, render(), "Title")
  canvas:region("add", 2, 1, canvas.width, 1)
  canvas:text(2, 1, "j add one")
end

orb.view.define("counter", function()
  local buf = orb.buf.get_or_create("counter", { editable = false })
  orb.keymap.set("j", function()
    bump(1)
    return "add"
  end, { buffer = buf, desc = "Add one" })
  return buf, { regions = draw }
end)

orb.command("Counter", function()
  orb.view.show("counter")
end, { desc = "Open the counter for live debugging" })
