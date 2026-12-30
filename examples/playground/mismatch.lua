-- An intentional assertion failure for the troubleshooting example.
return {
  { action = "agent.start", target = "devbox/main", expect = { status = "waiting_for_you" } },
}
