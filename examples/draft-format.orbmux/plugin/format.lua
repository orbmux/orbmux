-- In the composer, press Ctrl+O and run Plug draft format.lua read edit.
orb.command("FormatDraft", function()
  local draft = assert(orb.draft.current())
  local start, finish = draft:selection()
  assert(start and type(finish) == "number", "Read permission required")

  -- Lua's # counts UTF-8 bytes, just like draft offsets.
  local text
  if start == finish then
    text = assert(draft:read())
    start, finish = 0, #text
  else
    text = assert(draft:read(start, finish))
  end
  assert(draft:replace(start, finish, string.upper(text)))
end, { desc = "Uppercase ASCII letters in the selection or whole draft" })
