# ORB-76 · Authorize shared storage

Start after ORB-75. Max effort **Yes** (`ultra`).

## Why

A workspace name alone cannot identify the destination of a queued plugin change. Operators need to control which plugin may read or change which data on a particular daemon.

## What Changes

- Offer explicit `orb.storage.workspace` and `orb.storage.daemon` bindings to one directly configured authority.
- Require independent review of source, namespace, scope and permissions.
- Isolate shared Lua state by scope and grant epoch.

## Capabilities

### New Capabilities

- `plugin-storage-access` — Grant a plugin access to one workspace or daemon and revoke it independently.

### Modified Capabilities

- `public-protocol` — Discover and authorize plugin data operations independently of existing thread grants.

## Impact

Extend `src/workspaces.rs`, `src/integrations.rs`, `src/server/public_protocol.rs` and client grant review. Add capability discovery and scoped operations without widening any existing token or preset.

[Design](design.md) · [Storage access](specs/plugin-storage-access/spec.md) · [Protocol](specs/public-protocol/spec.md) · [Tasks](tasks.md)
