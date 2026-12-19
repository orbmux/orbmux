-- The restricted Lua library omits string.find, even for plain text.
local function contains(text, query)
  text = text:lower()
  for i = 1, #text - #query + 1 do
    if text:sub(i, i + #query - 1) == query then return true end
  end
  return false
end

orb.command("Find", function()
  orb.ui.thread_picker({
    title = "Find threads",
    items = function(threads, query)
      local rows = {}
      query = query:lower()
      for i, t in ipairs(threads) do
        local label = t.thread_name .. " · " .. t.execution_host
        if contains(label, query) then
          rows[#rows + 1] = {
            index = i,
            label = label,
            preview = { t.session_name .. " · " .. t.status, t.execution_host .. "/" .. t.thread_id },
          }
        end
      end
      return rows
    end,
  })
end, { desc = "Find threads by name or host" })
