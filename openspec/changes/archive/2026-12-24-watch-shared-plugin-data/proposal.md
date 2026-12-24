# ORB-77 · Synchronize connected clients

Start after ORB-76. Max effort **Yes** (`ultra`).

## Why

A board edited on one client should update another client promptly without disturbing its selection or depending on drawing-time network calls.

## What Changes

- Implement shared `get`, `set`, `delete` and cancellable `watch` on the authorized daemon.
- Deliver an initial snapshot and ordered updates without a gap between them.
- Bind subscriptions to their exact scope, view and owner generation.

## Capabilities

### New Capabilities

- `shared-plugin-storage` — Change a card on one machine and see the other board redraw in place.

### Modified Capabilities

None.

## Impact

Extend `src/server/public_protocol.rs` and `src/events.rs` with scoped storage requests and notifications. Use client worker delivery and existing view invalidation without exposing plugin payloads in general thread events.

[Design](design.md) · [Requirements](specs/shared-plugin-storage/spec.md) · [Tasks](tasks.md)
