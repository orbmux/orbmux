# ORB-56 · Program attachment

## Context

Use `OrbAttached` to open a dashboard when work is waiting and otherwise resume the exact view after `prefix a`.

## Decisions

- Select at most one decision handler in user config. Use a personal runtime script for the callback. Keep `init.lua` declarative and limit the result to one validated presentation choice. A background plugin cannot override the choice.
- Establish the current terminal settings, last session, eligible resume point and visible snapshot before dispatch. Include reason, resume availability and visible online waiting count. With no reliable snapshot, signal unavailable data and prefer resume.
- Before painting, validate the chosen layout and attach generation. When opening a dashboard, preserve the suspended tab, focus, scroll and draft for a user resume action. A missing, failed or late decision falls back safely and diagnostics omit arguments.

## Implementation

Select one personal script with `plug.attach({ script = "attach.lua" })`. The client supplies `reason`, `can_resume` and `waiting`. The 100 ms decision budget includes queue time. The callback may return `"resume"`, `"dashboard"` or `{ layout = "inbox" }` for a layout declared in `plug.attach`. An unavailable snapshot gives `waiting = nil` and forces the default.

Check all requested factories and the document limit before switching tabs. Reuse an existing dashboard for the same workspace and suspended tab when it still displays the chosen home. Keep the return path through renames. `:Tab resume` can restore the local editor after a disconnect. Ordinary tab switches still require a fresh snapshot.

[Architecture and constraints](../../../../docs/superpowers/specs/2026-12-21-replaceable-interfaces-design.md)
