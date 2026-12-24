-- Only this personal script needs the window names from init.lua.
---@param event OrbThreadSelected
local function follow(event)
  if event.window == "threads" then
    orb.call("book", "show", event.thread)
  end
end

---@param event OrbAttached
---@return OrbAttachChoice
local function choose(event)
  if (event.waiting or 0) > 0 then return "dashboard" end
  return "resume"
end

orb.on("ThreadSelected", follow)
orb.on("OrbAttached", choose)
