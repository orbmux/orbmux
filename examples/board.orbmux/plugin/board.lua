-- One read-only title, with live counts drawn by Orbmux.
local title = "Agent board"

---@param canvas OrbCanvas
---@param counts OrbStatusCounts
local function render(canvas, counts)
  local w, h = canvas.width, canvas.height
  canvas:buffer(1, 1, #title + 1, 1)

  -- Pair rows on wide screens or when a short split needs the space.
  local paired = w >= 80 or (h < 9 and w >= 44)
  local width = paired and math.floor(w / 2) or w
  local total = 0

  ---@param style OrbHighlight
  local function status(index, label, count, style)
    total = total + count
    local row, col = index + 2, 1
    if paired then
      row = math.floor(index / 2) + 2
      col = 1 + (index % 2) * width
    end
    if row > h then return end

    local color = count == 0 and "Comment" or style
    local text = string.format("%-11s %d", label, count)
    if width < 18 then text = count .. " " .. label end
    canvas:text(row, col, text, color)

    -- Keep the exact number visible even when the bar reaches its limit.
    local cells = math.min(count, width - 19, 16)
    if cells > 0 then
      canvas:text(row, col + 17, string.rep("━", cells), color)
    end
  end

  status(0, "Waiting", counts.waiting_for_you, "Warning")
  status(1, "Working", counts.working, "Accent")
  status(2, "Review", counts.ready_for_review, "Title")
  status(3, "Finished", counts.turn_finished, "Normal")
  status(4, "Failed", counts.failed, "Error")
  status(5, "Done", counts.done, "Success")
  status(6, "Interrupted", counts.interrupted, "Warning")
  status(7, "Parked", counts.parked, "Normal")

  -- The title and total are ASCII, so their byte lengths match cell widths.
  local online = total .. " online"
  if #title + 1 + #online <= w then
    canvas:text(1, #title + 2, online, "Title")
  end
end

orb.command("AgentBoard", function()
  local board = orb.buf.get_or_create("board", {
    text = title,
    editable = false,
  })
  orb.view.open(board, { render = render })
end, { desc = "Show online threads by status" })
