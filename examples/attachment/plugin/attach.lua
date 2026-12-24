---@param event OrbAttached
---@return OrbAttachChoice
local function choose(event)
  if (event.waiting or 0) > 0 then
    return "dashboard"
  end
  return "resume"
end

orb.on("OrbAttached", choose)
