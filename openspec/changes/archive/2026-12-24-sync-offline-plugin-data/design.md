# ORB-78 · Queue offline data edits

## Context

Edit offline, restart and reconnect without losing or duplicating a write. A disconnect after a daemon commit can look identical to a failed send. Offline edits need a recoverable record and an unambiguous way to establish what arrived.

## Decisions

- Admit offline edits only for an authorized cached destination with valid local permissions. Persist the original base and revision, ordered values or deletions, source, namespace, destination, epoch and unique operation IDs before reporting pending. Reject quota overflow without evicting edits.
- Reauthenticate and reconcile uncertain receipts before comparing revisions. Bind each receipt to the exact operation, payload and authority. Deduplicate after restart, preserve per-key order and stop for review if receipt evidence expires. Freeze a conflicting sequence and continue unrelated keys.
- Show stale, pending and blocked state with the last confirmed revision. Hide cached data and block delivery on expiry, revocation or identity loss. Require explicit review to release or discard blocked edits even after reapproval. Keep local preferences independent and prohibit agent actions.

## Implementation

- [The client queue](../../../../src/plugins/runtime/storage/offline.rs) keeps a confirmed record and an ordered sequence per key. A cached absence is distinct from a key the client has never seen. Each local change checks the displayed base revision and the identity of the last pending edit. The private snapshot contains the grant binding, file fingerprints, base, ordered edits and operation IDs. A [directory lock and atomic replacement](../../../../src/plugins/runtime/storage/offline/disk.rs) protect publication across processes. Delivery uses a separate lock so the queue stays readable during network I/O.
- [The direct client](../../../../src/plugins/runtime/storage/direct.rs) distinguishes network loss from an HTTP denial, malformed reply, local access failure or identity change. Hyper exposes the incomplete HTTP response needed to classify a dropped reply. Only transport loss permits previously authorized cached reads. Offline edits require a live local write review and a previously observed key.
- [The daemon](../../../../src/server/public_protocol/plugin_data.rs) advertises receipt support to plugin grants. The client persists the first send time before sending each head. The [receipt ledger](../../../../src/plugins/runtime/storage/backend/receipts.rs) checks the original operation before considering the current revision. A single atomic publication stores data and its receipt. A replay after a newer write returns the original revision without changing the newer value. Unexpired receipts survive ordinary writes and daemon restart. Older daemons cannot read an upgraded namespace.
- [View synchronization](../../../../src/plugins/runtime/storage/shared/sync.rs) runs on the isolated worker. Each pass authenticates, reconciles pending heads independently and checks watched keys without replacing a pending base. Local changes redraw the same board at the last confirmed revision. A conflict freezes every remaining edit for that key. The host shows pending and blocked counts, and the [board](../../../../examples/shared.orbmux/plugin/cards.lua) also shows each key’s revision.
- [Operator controls](../../../../src/plugins/runtime/storage/offline/cli.rs) identify a sequence by its last operation ID. Listing omits keys and values. Discard requires the exact sequence and preserves the confirmed snapshot for a still-authorized view. Release requires live read/write access to the original source and destination. An attempted edit cannot move to another grant epoch. Neither action runs a plugin. Resolving competing versions remains ORB-79.

## Verification

[Terminal tests](../../../../tests/plugin_storage_views/offline.rs) use a private storage daemon and independent client profiles. After two offline toggles and a deletion, the client is killed and restarted while disconnected. Reconnection yields exactly two new revisions for the toggled key and one for the deletion. The test checks the actual values and excludes grant tokens, conversation text and an unsent draft from the queue.

A loopback fixture withholds a committed reply before a client crash. The authority restarts, an independent writer advances the key and the original client repeats the same attempt, obtaining its receipt and then the newer revision. Other cases verify independent delivery during a conflict, replacement identities, revoked access, [explicit discard and release](../../../../docs/plugins.md#review-blocked-edits) and retaining write downgrades even after declining the review.

[Queue tests](../../../../src/plugins/runtime/storage/offline/tests.rs) check acknowledgement boundaries, quotas, expiry, file modes, corruption and concurrent local edits. [Server tests](../../../../tests/plugin_storage_access.rs) cover concurrent duplicates and mismatched requests. The [lost receipt walkthrough](../../../../docs/public-protocol.md#recover-a-lost-plugin-receipt) was also exercised against a private daemon.

[Milestone design](../../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../../docs/tasks/plugin-development.md)
