-- Older clients can still open :Counts.
if orb.ui.statusline then
  orb.ui.statusline(function(counts, width)
    local working, waiting = counts.working, counts.waiting_for_you
    if width < 24 then return "W" .. working .. " ?" .. waiting end
    return working .. " working · " .. waiting .. " waiting"
  end)
end

orb.command("Counts", function()
  orb.ui.thread_picker({
    title = "Online threads",
    prompt = "Name > ",
    items = function(threads, query)
      local working, waiting = 0, 0
      local rows = {}
      for i, t in ipairs(threads) do
        if t.online then
          if t.status == "working" then working = working + 1 end
          if t.status == "waiting_for_you" then waiting = waiting + 1 end
          if t.thread_name:sub(1, #query) == query then
            rows[#rows + 1] = { index = i, label = t.thread_name }
          end
        end
      end
      local totals = working .. " working  " .. waiting .. " waiting"
      for _, row in ipairs(rows) do
        local t = threads[row.index]
        row.preview = { totals, t.execution_host .. "/" .. t.thread_id }
      end
      return rows
    end,
  })
end, { desc = "Show working and waiting counts for online threads" })
