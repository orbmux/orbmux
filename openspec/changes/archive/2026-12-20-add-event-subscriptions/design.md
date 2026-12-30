# ORB-46 · Event subscriptions

## Context

The public list already identifies a thread by its execution address and a session by its owner. A dashboard polling that list can miss a short turn or approval. Subscribers need a precise boundary between their starting view and later changes.

## Decisions

- Capture local changes synchronously after a successful catalog or thread checkpoint. Capture descendant rows when the daemon commits its validated host cache. The existing background poll determines remote freshness. Subscriptions initiate no remote requests.
- Maintain one ordered history per serving daemon. Its lock protects the current public projection, the cursor and the last 1,024 changes. A snapshot copies authorized rows and its cursor together. A wakeup only tells a reader to check history. Slow consumers never hold a producer lock during network I/O.
- Record only changes to public rows and lifecycle markers. A result submission can change the result identity while leaving the public status unchanged. Never retain prompts, draft-derived titles, request bodies, tool output, text deltas or results in the history. Authorized readers can fetch the conversation separately.
- Assign opaque random cursors and stable event IDs independent of a client's connection or relay path. A cursor resumes exclusively after its position. Eviction, restart or losing an unambiguous view invalidates old positions. Report the gap and let the client request a snapshot. Persistent replay and cross-orb forwarding are outside this increment.
- Validate `events.subscribe` at connection time, again on each delivery including replay, and periodically while idle. Resolve saved workspace membership on delivery. A cursor conveys no rights. Changes to workspace membership alone produce no thread event. Clients replacing their local membership view should request another snapshot.
- Use NDJSON with blank heartbeat lines. Send a v1 HTTP error before starting the stream, or one terminal v1 error line after headers. The CLI prints only successful JSON records, flushes each, and exits distinctly for a gap. It never silently reconnects or selects a new starting point.

## Verification

Run the HTTP and CLI suites against temporary orbs and streaming fixtures. Cover a burst between snapshot and first read, replay after disconnect, an expired cursor, revocation on an idle connection, current workspace membership, safe titles, result changes and observed host connectivity. Exercise the documented shell workflow and run the full locked suite.
