# ORB-77 · Synchronize connected clients

## Context

Change a card on one machine and see the other board redraw in place. A board edited on one client should update another client promptly without disturbing its selection or depending on drawing-time network calls.

## Decisions

- Implement shared `get`, `set`, `delete` and cancellable `watch` on the authorized daemon. Apply atomic expected-revision checks per key and return revisioned values or deletions. Keep snapshots available during asynchronous refresh with explicit loading or stale metadata.
- Deliver an initial snapshot and ordered updates without a gap between them. Coalesce bursts to the newest value, suppress duplicates and resnapshot after gaps. Bound recursion, queued events and slow subscribers.
- Bind subscriptions to their exact scope, view and owner generation. Recheck permissions before delivery and detach on cancellation, close, replacement or revocation. A storage notification may redraw the view but cannot move focus or trigger a protected action.

## Implementation

- The [watch endpoint](../../../../src/server/public_protocol/plugin_data.rs) reads up to eight distinct keys from one namespace snapshot. Each [cursor](../../../../docs/public-protocol.md#watch-shared-keys) carries the last complete revision or requests an initial snapshot. A concurrent write either appears in that snapshot or advances the next poll. Deleting a record retains the revision. The daemon holds no queue for a slow or disconnected subscriber.
- The [direct client](../../../../src/plugins/runtime/storage/direct.rs) requires the authenticated `plugin_watch` capability and checks identity and permission before and after the request. This design keeps keys and values out of the general thread event journal, so `src/events.rs` needs no changes.
- The [view worker](../../../../src/plugins/runtime/storage/view.rs) schedules refreshes about every 200 ms, even during keyboard input. The first watch starts immediately after a factory or mapping returns. Rendering reads the [cache](../../../../src/plugins/runtime/storage/shared/cache.rs). A gap keeps the previous value marked stale until the next complete snapshot. A delayed or duplicate reply cannot lower the revision. The worker keeps one pending layout and preserves any pending key or resize acknowledgement when replacing it.
- A [subscription](../../../../src/plugins/runtime/storage/shared/watch.rs) belongs to one isolated view and its source generation. The worker batches keys, keeps an independent last delivery per callback, and rotates callback order after a slow turn. Each callback runs outside mapping and dashboard invocations. Errors and timeouts retire that subscription. A callback can cancel itself or another watch. Closing the pane, replacing the source or losing access invalidates the worker and its pending output.

## Verification

The [two-client terminal test](../../../../tests/plugin_storage_views.rs) opens the [published board](../../../../examples/shared.orbmux/plugin/cards.lua) using separate local profiles and a private granting daemon. It races the first write with subscription and checks that remote deletion restores a row above the selected card without changing its ID, filter, underlying thread or private draft. A second test follows a shared daemon calendar.

[Lifecycle tests](../../../../tests/plugin_storage_views/lifecycle.rs) cover cancellation, recursive calls, a protected dashboard request, a slow callback, eight concurrent watches, the initial selection after loading and a revoked hidden tab. [Cache tests](../../../../src/plugins/runtime/storage/shared/tests.rs) inject skipped, duplicate and delayed updates. [Direct client tests](../../../../src/plugins/runtime/storage/direct/tests.rs) revoke access mid-request and reject malformed batches. [Daemon tests](../../../../src/server/public_protocol/plugin_data/tests.rs) verify that watches and writes leave the thread event journal untouched.

[Milestone design](../../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../../docs/tasks/plugin-development.md)
