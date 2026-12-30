-- Copy with "orbmux plug source composer". The host owns the editor,
-- the draft and the actions behind the controls.
orb.ui.composer("composer", function(view)
  return { rows = { "editor", "controls" } }
end)
