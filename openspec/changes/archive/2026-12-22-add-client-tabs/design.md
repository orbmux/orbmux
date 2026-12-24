# ORB-54 · Switch tabs

## Context

Keep two layouts, view instances and selections independent. Close one without stopping its agents.

## Decisions

- Scope mounted factories and local keys to their tab and window. Keep client-wide v1 registrations and shared named plugin documents working. Active-tab panes contribute the visible union for v1 status tracking. Establish baselines for newly visible rows.
- Keep hidden views in memory, suspend their painting and refresh their scoped data before accepting input on return. Discard out-of-date replies by client, tab, window and generation.
- Close only the requested tab. Select an adjacent surviving tab. Keep the final tab open and offer the existing exit or handoff action. Do not write layouts to disk.

[Architecture and constraints](../../../../docs/superpowers/specs/2026-12-21-replaceable-interfaces-design.md)
