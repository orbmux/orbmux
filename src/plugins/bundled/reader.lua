-- Orbmux draws the live regions and keeps decision keys and the composer.
-- Copy this file with "orbmux plug source reader" and select it with plug.reader.
orb.ui.reader("reader", function(view)
  local rows = { "header" }
  if view.height >= 17 then
    rows[#rows + 1] = "divider"
  end
  rows[#rows + 1] = "transcript"
  if not view.review then
    rows[#rows + 1] = "status"
  end
  return rows
end)
