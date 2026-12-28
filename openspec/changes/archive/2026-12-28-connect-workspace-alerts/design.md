# ORB-95 · Return to waiting work after a Wayland alert

## Context

An operator writing code wants an alert even when the dashboard is closed. An alert should leave the editor focused until the operator chooses to switch.

## Decisions

1. Supply the documented watcher alongside the release with its tested source revision. Require explicit startup and a local, scoped events.subscribe grant. Explain address visibility on lock screens, dry run and revocation. Never grant shell access to Lua.
2. Send one alert when a thread first appears online and waiting. Deduplicate reconnects while it stays waiting. Send only the address and fixed wording. Do not select a project, change terminal focus, start an agent or approve a request.
3. Co-locate the `plug.attach` policy and its script. Select the dashboard for waiting work in the focused workspace and resume otherwise. Leave explicit targets, clean clients, editor return and user policies intact. Surface work from other projects only inside the authorized scope.

## Verification

Use a fake notification sink and repeat an event through a reconnect. In a private tmux server with a remapped prefix, return to waiting work and resume a suspended reply. Repeat the terminal flow with the watcher absent.

[Milestone design](../../../../docs/superpowers/specs/2026-12-28-daily-workspace-design.md) · [Task index](../../../../docs/tasks/daily-workspace.md)
