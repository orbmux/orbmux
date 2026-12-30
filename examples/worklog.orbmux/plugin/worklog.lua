-- A shared notebook with a live count of agents in this pane's workspace.
---@param c OrbCanvas
---@param counts OrbStatusCounts
local function render(c, counts)
  local w, h = c.width, c.height
  if h == 1 then
    c:buffer(1, 1, w, h)
    return
  end

  c:text(1, 1, "Worklog", "Title")
  local working = counts.working .. " working"
  local waiting = counts.waiting_for_you .. " waiting"
  local style = counts.waiting_for_you > 0 and "Warning" or "Comment"
  if w >= 72 and h >= 4 then
    c:buffer(2, 1, w - 18, h - 1)
    c:text(1, w - 15, "Agents", "Accent")
    c:text(2, w - 15, working)
    c:text(3, w - 15, waiting, style)
  else
    c:buffer(2, 1, w, h - 1)
    c:text(1, 11, working, "Comment")
    c:text(1, 12 + #working, waiting, style)
  end
end

orb.command("Worklog", function()
  local notes = orb.buf.get_or_create("worklog")
  orb.keymap.set("!", function(cursor)
    if cursor.line:sub(1, 2) == "! " then
      return cursor.line:sub(3)
    end
    return "! " .. cursor.line
  end, { buffer = notes, desc = "Flag line" })
  orb.view.open(notes, { render = render })
end, { desc = "Write notes beside live agent counts" })
