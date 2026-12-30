# ORB-93 · Find a thread from the project dashboard

## Context

A notification can identify a thread by address while the operator remembers its subject or the agent. Both routes should reach the same reader.

## Decisions

1. Honor the pane workspace. In All sessions use the selected session's workspace as the initial local filter when present. Label that filter and surface the count of other visible waiting requests. Toggle it with one local key. Use `workspace.browse` to leave a host scope.
2. Render empty sessions and distinguish waiting, review, other active work and offline hosts. Re-read `orb.dashboard.snapshot()` before requesting actions. Bind selection to session owner and ID or execution host and thread ID.
3. Search across the pane's authorized active rows with `orb.ui.thread_picker`. Label scope. Rank exact and prefix matches before weaker subsequences with stable ties. Keep the original callback indices. Treat optional tails as transient input and never persist them.

## Verification

Use identical titles and IDs on two hosts, a session with no threads, two projects, Unicode names and a row hidden during selection. Use distinct marker strings for public data, optional excerpts and a parked prompt.

[Milestone design](../../../../docs/superpowers/specs/2026-12-28-daily-workspace-design.md) · [Task index](../../../../docs/tasks/daily-workspace.md)
