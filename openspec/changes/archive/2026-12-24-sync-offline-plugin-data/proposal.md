# ORB-78 · Queue offline data edits

Start after ORB-77. Max effort **Yes** (`ultra`).

## Why

A disconnect after a daemon commit can look identical to a failed send. Offline edits need a recoverable record and an unambiguous way to establish what arrived.

## What Changes

- Admit offline edits only for an authorized cached destination with valid local permissions.
- Reauthenticate and reconcile uncertain receipts before comparing revisions.
- Show stale, pending and blocked state with the last confirmed revision.

## Capabilities

### New Capabilities

- `plugin-offline-sync` — Edit offline, restart and reconnect without losing or duplicating a write.

### Modified Capabilities

None.

## Impact

Build a durable plugin-data queue separate from the prompt records in `src/offline.rs`. Add storage receipts to the public protocol and host-owned pending status and recovery controls.

[Design](design.md) · [Requirements](specs/plugin-offline-sync/spec.md) · [Tasks](tasks.md)
