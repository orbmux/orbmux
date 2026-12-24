# ORB-76 · Authorize shared storage

## Context

Grant a plugin access to one workspace or daemon and revoke it independently. A workspace name alone cannot identify the destination of a queued plugin change. Operators need to control which plugin may read or change which data on a particular daemon.

## Decisions

- Offer explicit `orb.storage.workspace` and `orb.storage.daemon` bindings to one directly configured authority. Resolve stable daemon and workspace identities before opening a handle. A combined workspace view requires an explicit destination. Existing workspace membership survives migration.
- Require independent review of source, namespace, scope and permissions. Permit read-only or read/write access. Write requires read for the same scope. The daemon checks authenticated operations and grant epochs on each request. Require owner approval to bind separate local checkouts to a common namespace.
- Isolate shared Lua state by scope and grant epoch. Retire affected instances, views, snapshots and callbacks on read loss. Block mutation immediately on write loss. Deny cross-scope exports, debug access and redirects by focus, name reuse or mesh discovery.

## Implementation

- [Workspace storage](../../../../src/workspaces.rs) assigns an ID on the first storage grant for a named workspace. That entry changes from an array of sessions to an object with `id` and `sessions`. Other entries keep their existing form. Ordinary membership edits preserve the ID. Authorization validates the current name and ID on every request.
- [Plugin grants](../../../../src/integrations/plugin_data.rs) bind one source ID, authority, namespace, scope, epoch and expiry. The authority records namespace owners separately from active credentials. A different installation requires explicit `--share`. A write downgrade retains the read grant. Reissuing a grant starts a new epoch.
- The [public API](../../../../docs/public-protocol.md#authorize-shared-plugin-storage) negotiates support before data access. The [server](../../../../src/server/public_protocol/plugin_data.rs) verifies an exact binding, rechecks permission before publication and checks again before returning results. Its authorization probes for subscriptions and conflict resolution do not start those workflows.
- The [client](../../../../src/plugins/runtime/storage/direct.rs) accepts only a direct profile. The [storage view](../../../../src/plugins/runtime/storage/view.rs) starts a separate worker and Lua instance with the reviewed source bytes, a private cancellation flag and bounded channels. Live source approval and profile identity checks surround each network request. The worker checks idle grants about every 200 ms. The host clears a view that loses read access, expires or misses its authorization checks for two seconds.
- The [shared example](../../../../examples/shared.orbmux/plugin/cards.lua) uses selectable regions in a read-only buffer. Factories and local mappings can read shared keys. Only mappings can request writes. The renderer uses the cached snapshot. Automatic shared watches and reconnect synchronization remain ORB-77.

## Verification

The [authority tests](../../../../tests/plugin_storage_access.rs) cover migration, restart, duplicate names on separate daemons, a real mesh neighbor, permission loss during a request, grant expiration, explicit namespace sharing and workspace replacement. The [transport tests](../../../../src/plugins/runtime/storage/direct.rs) simulate unsupported peers, changed identities and revocation between discovery, submission and delivery.

The [terminal tests](../../../../tests/plugin_storage_views.rs) open separate profiles and independent tabs. They check that a hidden revoked view cannot recover its retained value or affect a valid view. They also cover debugger and reload isolation, write downgrade, local read-only review, closing a view, local checkout replacement and both scope types in the published example.

[Milestone design](../../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../../docs/tasks/plugin-development.md)
