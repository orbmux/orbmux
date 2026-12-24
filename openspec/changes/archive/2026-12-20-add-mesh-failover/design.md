# ORB-48 · Failover and deduplication

## Context

The destination can accept work before the caller loses its connection. Only the execution orb can confirm acceptance. A cached thread summary cannot resolve a lost reply.

## Decisions

- A caller supplies one non-nil UUID for a logical compose or submit operation. The CLI and each forwarding orb check `data.prompt_operation_ids` before sending a request with an ID. Older callers retain the original request and receipt shapes.
- Catalog v11 stores a fingerprint binding the ID to the action, exact UTF-8 input, thread, owning session and execution orb UUID when configured. Relays persist the binding before forwarding and keep prompt text out of those records. The path and next-hop credential can change.
- The execution orb checks current authorization and target validity on every attempt. It commits the binding and prompt action in one checkpoint. A matching repeat returns the original acceptance receipt even after restart or completion. It cannot recreate an edited draft or enqueue another turn.
- The first orb receiving the client's request may try one other online first hop after transport loss or a retryable `route_unavailable` response. Each attempt has a two-second network budget at that orb. A slow error body after a conflict does not permit a retry. Recheck grants, visibility, session and destination identity. Preserve the ID and request. Denials, stale path conditions, conflicts, unsupported peers and invalid responses stop the request. Intermediate relays and the CLI never initiate a second attempt.
- Resume events from a retained cursor on the same serving daemon. A path change alone creates no thread event. Existing expiry rules still apply.

## Storage and upgrades

The first startup replays the v10 journal and upgrades the catalog to v11. Older binaries reject v11, protecting the records from being lost on a subsequent save. Back up the stopped orb before upgrading. Keep the records for the lifetime of the catalog so even a late retry is recognized. Storage grows with the number of unique IDs. An older backup lacks any records created after it was taken.

## Verification

Drop the relay reply after the target starts a turn. Recover through a second relay, count one turn and resume events. Verify concurrent repeats, restart, permission changes, conflicting input, malformed responses and a caller using the old wire format.
