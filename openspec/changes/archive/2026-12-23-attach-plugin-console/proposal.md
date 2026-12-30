# ORB-72 · Debug a live plugin

Start after ORB-71. Max effort **Yes** (`ultra`).

## Why

A scratch expression cannot explain why a particular live board has stale state. Authors need a deliberate way to inspect their own running code.

## What Changes

- Let a plugin opt in with `orb.dev.expose` and attach explicitly with `:Lua NAME`.
- Allow inspection and mutation of exposed tables and calls to exposed functions under normal limits.
- Invalidate the attachment on a private read, revocation, reload or stop.

## Capabilities

### New Capabilities

- `plugin-debugging` — Inspect an exposed table and call a live function on the intended instance.

### Modified Capabilities

None.

## Impact

Extend `src/plugins/runtime/instances.rs`, `src/plugins/runtime/api.rs`, `src/plugins/runtime/payload.rs` and the client console. Maintain instance, permission and generation checks across reload.

[Design](design.md) · [Requirements](specs/plugin-debugging/spec.md) · [Tasks](tasks.md)
