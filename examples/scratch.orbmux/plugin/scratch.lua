-- A scratchpad shared by views of this plugin in the current client.
orb.command("Scratch", function()
  local notes = orb.buf.get_or_create("notes", { editable = true })

  orb.keymap.set("t", function(cursor)
    local prefix = cursor.line:sub(1, 4)
    if prefix == "[ ] " then
      return "[x] " .. cursor.line:sub(5)
    elseif prefix == "[x] " then
      return "[ ] " .. cursor.line:sub(5)
    end
    return "[ ] " .. cursor.line
  end, { buffer = notes, desc = "Toggle task" })

  orb.view.open(notes)
end, { desc = "Open my notes" })
