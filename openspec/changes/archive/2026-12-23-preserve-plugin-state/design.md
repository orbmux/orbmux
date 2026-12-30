# ORB-66 · Carry state through reload

## Context

Restore collapsed columns in two windows and recover from a broken hook. Board authors need to keep collapsed columns and other Lua state while Orbmux preserves each open document and private reply.

## Decisions

- Register optional `orb.lifecycle` callbacks per loaded instance. Call load on first activation and transfer only explicit bounded, versioned data from save to restore on an eligible replacement.
- Stage in dependency order and tear down retired code once in reverse order. Suppress durable writes, focus changes and agent actions during staging. A cleanup error cannot undo a successful commit.
- Keep two views independent and preserve host-owned state by identity. Refuse transfers from private contexts. A rejected snapshot or failed restore keeps the earlier eligible code and usable host view.

## Verification

Add lifecycle order tests for cold start, success, failure and disablement. Assert no duplicate teardown or duplicate callbacks. Test stale selection, revoked access, invalid data and hook timeouts. Confirm no private marker in snapshots, diagnostics or pending jobs.

[Milestone design](../../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../../docs/tasks/plugin-development.md)
