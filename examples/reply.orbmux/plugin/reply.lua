-- The host owns the draft and the actions behind the hints.
---@param view OrbComposerView
---@return OrbComposerLayout
local function compose(view)
  local hints = view.width < 60 and { control = "external" } or "controls"
  return { rows = { { text = "Draft · " .. view.kind }, "editor", hints } }
end

orb.ui.composer("draft", compose)
