# ORB-60 · Ship the Lua dashboard

## Context

Start with the bundled Lua dashboard, switch only that role to a personal plugin and recover from a broken configuration.

## Decisions

- Ship a versioned, inspectable Lua source with the binary and expose it in offline help. Use the same restricted runtime, views, user placement and action checks as an installed plugin. No runtime download or private dashboard calls.
- Default each available role independently. Resolve the chosen identity before starting any provider. A replaced or explicitly disabled role never mounts. Reject invalid reloads atomically and invalidate callbacks from retired providers.
- Verify the current dashboard behavior including session restore, digits, prefix bindings, workspace and host panels, pairing, archive, next waiting, commands and configurable layout. Draw private operator fields through public host-rendered slots.
- Keep `--clean` independent of Lua. For an unavailable selected root show host diagnostics, reload and a path to recovery. With a custom root active, skip the built-in presenter entirely.

[Architecture and constraints](../../../../docs/superpowers/specs/2026-12-21-replaceable-interfaces-design.md)
