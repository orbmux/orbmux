# ORB-58 · Grant draft access

Start after ORB-55, ORB-57. Max effort **Yes** (`ultra`).

## Why

A formatter needs to read and replace a selected range. A theme or layout should be able to display the host editor without receiving its contents.

## What Changes

- Add separately reviewed read, edit and submit permissions for a loaded plugin instance and named scope.
- Expose range and selection operations, atomic edits, revocation and stale-handle errors. Preserve the default denial for ordinary Lua buffers.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `plugin-buffers` — Opt-in, target-scoped access to private draft buffers.

## Impact

Extend client-side grants, the native editor bridge and diagnostics. Installer approval, reader access, excerpt grants and public integration credentials confer no draft access.

[Design](design.md) · [Requirements](specs/plugin-buffers/spec.md) · [Tasks](tasks.md)
