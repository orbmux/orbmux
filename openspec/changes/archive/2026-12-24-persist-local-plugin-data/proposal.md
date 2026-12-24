# ORB-75 · Persist local plugin data

Start after ORB-72. Max effort **Yes** (`ultra`).

## Why

Lifecycle snapshots disappear when the client exits. A board needs a private, durable home for plugin preferences shared by the same profile’s clients.

## What Changes

- Bind `orb.storage` to the operator profile and approved source identity.
- Provide bounded `get`, `set`, `delete` and cancellable `watch` operations.
- Serialize single-key commits across clients and acknowledge after durable storage.

## Capabilities

### New Capabilities

- `plugin-storage` — Restart two clients and recover isolated preferences without sharing drafts.

### Modified Capabilities

None.

## Impact

Use `src/plugins/paths.rs` for the data root, separate from `src/plugins/store.rs` locks and trust records. Integrate the Lua API, private-read checks, background worker and fixture backend.

[Design](design.md) · [Requirements](specs/plugin-storage/spec.md) · [Tasks](tasks.md)
