-- Only this personal script needs to know what the windows are called.
---@param event OrbThreadSelected
local function follow(event)
  if event.window ~= "threads" then return end
  local thread = event.thread
  orb.call("conversation", "preview", thread)
  orb.call("session", "show", { host = thread.session_host, id = thread.session_id })
end

orb.on("ThreadSelected", follow)
