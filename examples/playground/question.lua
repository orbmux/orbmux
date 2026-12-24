-- Both hosts have a main thread. Only devbox receives these events.
---@type OrbPlayStep[]
local steps = {
  { action = "agent.start", target = "devbox/main", expect = { status = "working" } },
  { after_ms = 500, action = "agent.question", target = "devbox/main",
    expect = { status = "waiting_for_you", pending = "question" } },
  { after_ms = 500, action = "host.disconnect", target = "devbox/main",
    expect = { online = false, pending = "question" } },
  { after_ms = 500, action = "host.reconnect", target = "devbox/main",
    expect = { online = true, status = "waiting_for_you" } },
  { after_ms = 500, action = "agent.finish", target = "devbox/main",
    expect = { status = "turn_finished", pending = "none" } },
}
return steps
