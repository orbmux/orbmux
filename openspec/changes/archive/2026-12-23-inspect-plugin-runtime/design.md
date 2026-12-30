# ORB-70 · Inspect views and logs

## Context

Trace a key to its source and filter messages without exposing private data. An author debugging a board needs to see which mapping won, where it came from and why a callback failed without printing sensitive arguments.

## Decisions

- Show the focused window and effective registrations in `:Inspect`. Include tab, owner, buffer, dimensions, mappings, handlers, grant names and available source locations. Resolve the winning mapping using the same precedence as input dispatch.
- Open verified locations only on an explicit editor jump. Recheck the approved root and generation, pass file and line as data and explain unavailable locations without changing focus. Keep Ctrl+G independent.
- Filter bounded client-local `:Messages` by owner, severity and source. Combine reload results, callback failures and `orb.log.debug/info/warn/error`. Emit only safe host metadata after private reads. Keep arguments, hidden titles, credentials and console input out of diagnostics.

## Verification

Add two views with colliding mappings and a recording editor. Check the winning source before and after reload. Exercise a retargeted file, malformed line, private read and log flood. Check editor invocations and scan output for private markers.

[Milestone design](../../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../../docs/tasks/plugin-development.md)
