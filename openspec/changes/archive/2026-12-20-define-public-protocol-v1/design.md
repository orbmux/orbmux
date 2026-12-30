# ORB-43 · A read-only public API

## Context

The [protocol design](../../../../docs/superpowers/specs/2026-12-20-public-protocol-design.md) separates the public contract from the terminal UI and internal state. Existing [operator endpoints](../../../../src/server.rs) expose richer data, including private names. The [Lua projection](../../../../src/ui/client/plug.rs) already applies the relevant title and request rules. A daemon API must work when no client is attached.

## Goals / Non-Goals

Prove that a small client can discover supported operations, find a waiting thread and distinguish two hosts with the same local thread ID. Publish examples and test them against running private daemons. Preserve current CLI output, local-only defaults, the host tree, Ctrl+G, Lua and reviewer behavior.

This change does not add integration tokens, public writes, a second listener, event streaming, mesh routing, new CLI commands or a client dependency. External tools should wait for scoped grants in ORB-44. The current operator token also authorizes privileged operations outside this API.

## Decisions

### Routes and response shape

Mount a separate router under `/api/v1` on the existing server. Authenticate locally with the operator bearer check before reading the catalog or host cache. Keep these routes outside the host forwarding middleware, which also accepts parent credentials. Clients must opt into this major explicitly. Never fall back to an operator endpoint after a failure.

Both successful GETs return HTTP 200 and `application/json`. Neither accepts query parameters in ORB-43. The initial `GET /api/v1/capabilities` response lists the two operations available to the operator.

```json
{"version":1,"data":{"operations":["capabilities.read","threads.list"]}}
```

The `GET /api/v1/threads` response can include a remote thread whose session is owned elsewhere.

```json
{
  "version": 1,
  "data": {
    "threads": [
      {
        "thread": "devbox/review",
        "session": "buildbox/feature",
        "thread_name": "OAuth callback",
        "status": "waiting_for_you",
        "provider": "codex",
        "pending_request": "approval",
        "online": true
      }
    ]
  }
}
```

All seven keys are required. Addresses and names are strings. Use the existing [address grammar](../../../../src/config.rs). The configured host identifier is independent of route and display label. A session address identifies its owner. A thread address identifies its execution host. Preserve both across later mesh work.

The eight initial [status strings](../../../../docs/lua/orb.lua) are `parked`, `working`, `waiting_for_you`, `turn_finished`, `failed`, `interrupted`, `ready_for_review`, `done`. Provider is a string or null. Pending request is `question`, `approval` or null. Online is a boolean for execution host connectivity. A cached offline status is historical. Consumers must handle unknown status strings without treating them as actionable.

### Public projection

Add a small wire model in the server layer. Resolve names against the row's own executing panel and full address, then sort by thread address. Use the local catalog's public name map for local rows. Do not copy the operator's title ordering. Never serialize a whole internal summary and delete fields afterward.

Follow the [active list rules](../../../../src/ui/client/refresh.rs) across all sessions independently of pane selection. Omit an archived thread or a row whose owning session is known to be archived. Keep an otherwise active row when its owner has yet to publish the session. ORB-46 defines the separate snapshot and event continuation boundary.

### Read consistency and relay failures

Read the current local catalog and a copy of the validated branches maintained by [background host polling](../../../../src/hosts.rs). Leave the network and cache writes to that poller. Snapshot the branches, release their lock, then read the local catalog. Ordinary panel collection calls [session reconciliation](../../../../src/sessions/archive.rs) even with zero refresh time. Give v1 a read path that skips both refresh and reconciliation. A public GET must never adopt a missing session or archive an imported one. Existing discovery and operator behavior stays intact.

The first response may omit a descendant until the next background poll. `online` is the latest observation, which can lag a disconnect. A timeout, malformed panel or non-success response from a relay, including a conflict detected below it, follows today's poller behavior. The failed branch keeps its last validated rows marked offline, or contributes none if unseen. Do not propagate a relay's HTTP body or infer a more specific cause from this cache.

Reserve `ambiguous_host` for conflicting identities visible in the serving orb's own assembled snapshot, including cached branches. It cannot safely choose whose rows to publish. A failure to assemble the local snapshot yields `internal_error`. Neither failure returns partial data.

### Errors and compatibility

Use this JSON form for errors handled by the two GET endpoints.

```json
{"version":1,"error":{"code":"unauthorized","message":"Authentication required"}}
```

| HTTP status | Stable code | Cause |
| --- | --- | --- |
| 400 | `invalid_request` | Unsupported query parameter |
| 401 | `unauthorized` | Missing or invalid operator token |
| 409 | `ambiguous_host` | Duplicate host identity visible in the serving orb's snapshot |
| 500 | `internal_error` | Other local snapshot failure |

Use safe messages independent of underlying diagnostic strings. Regular HTTP 404 and 405 responses for unknown paths, majors and unsupported methods are outside the two GET envelopes. Clients branch on HTTP status, version and code. Check compatibility with a small independent test consumer that tolerates additional fields and operations. A breaking change to required types or semantics needs another major.

## Risks / Trade-offs

- A borrowed operator token would grant too much authority. Document ORB-43 as operator-only and test rejection of other credential classes. ORB-44 owns per-integration access.
- Host cache contents can outlive a remote rename. Require exact public evidence from the same panel and return a neutral label when it is missing or stale.
- A single unpaginated list matches today's CLI and limits the initial contract. Measure response size before proposing pagination. Keep optional extensions additive.

## Rollout

Add endpoints alongside current routes. No data migration is needed. An older daemon can respond with HTTP 404. Treat that as unsupported. Removing the new router leaves existing commands and stored state intact.
