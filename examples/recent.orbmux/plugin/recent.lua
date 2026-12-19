-- Remember a thread address without keeping a copy of the whole summary.
if orb.api_version ~= 1 then return end

local host, id
orb.on("ThreadEnter", function(thread)
  host, id = thread.execution_host, thread.thread_id
end)

orb.command("Recent", function()
  orb.ui.threads({
    title = "Last thread opened",
    filter = function(thread)
      return thread.execution_host == host and thread.thread_id == id
    end,
  })
end, { desc = "Show the last thread opened in this client" })
