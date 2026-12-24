# ORB-66 · Carry state through reload

Start after ORB-65. Max effort **Yes** (`ultra`).

## Why

Board authors need to keep collapsed columns and other Lua state while Orbmux preserves each open document and private reply.

## What Changes

- Register optional `orb.lifecycle` callbacks per loaded instance.
- Stage in dependency order and tear down retired code once in reverse order.
- Keep two views independent and preserve host-owned state by identity.

## Capabilities

### New Capabilities

- `plugin-lifecycle` — Restore collapsed columns in two windows and recover from a broken hook.

### Modified Capabilities

None.

## Impact

Add lifecycle registration to `src/plugins/runtime/api.rs` and coordinate staging with `src/plugins/runtime.rs`, `payload.rs` and the client’s view rebinding.

[Design](design.md) · [Requirements](specs/plugin-lifecycle/spec.md) · [Tasks](tasks.md)
