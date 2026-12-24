-- The same plugin can offer several independent views.
orb.ui.dashboard("notes", function()
  return orb.buf.get_or_create("notes", { editable = true })
end)

---@param canvas OrbCanvas
---@param counts OrbStatusCounts
local function draw(canvas, counts)
  canvas:buffer(1, 1, canvas.width, 1)
  canvas:text(2, 1, string.format("%3d  Waiting for you", counts.waiting_for_you), "Title")
  canvas:text(3, 1, string.format("%3d  Working", counts.working))
  canvas:text(4, 1, string.format("%3d  Ready for review", counts.ready_for_review))
  canvas:text(5, 1, string.format("%3d  Failed", counts.failed))
  canvas:text(6, 1, string.format("%3d  Parked", counts.parked), "Comment")
end

orb.ui.dashboard("counts", function()
  local buf = orb.buf.get_or_create("activity", { editable = false, text = "Online threads" })
  return buf, { render = draw }
end)
