## MODIFIED Requirements

### Requirement: Authenticated protocol discovery

The daemon SHALL serve `GET /api/v1/capabilities`, `GET /api/v1/threads`, `GET /api/v1/conversation`, `POST /api/v1/compose`, `POST /api/v1/submit` and `GET /api/v1/events` on its existing listener. Before handling queries or resources the daemon SHALL accept only a local operator or active integration bearer credential. Discovery SHALL list only implemented, granted operations. Only mesh orbs SHALL return `data.orb` or advertise `routes.read`.

#### Scenario: Discover implemented operations

- **WHEN** an authenticated operator requests `GET /api/v1/capabilities` without mesh configuration
- **THEN** the daemon returns HTTP 200 with JSON version 1 and a `data.operations` array containing `capabilities.read`, `threads.list`, `conversations.read`, `prompts.compose`, `prompts.submit` and `events.subscribe`
- **AND** the daemon advertises no future operations or credentials

#### Scenario: Reject other credentials

- **WHEN** a v1 operation receives a missing or invalid bearer credential, including a reviewer, peer or parent link token with forwarding headers
- **THEN** it returns HTTP 401 with code `unauthorized` and no resource data
- **AND** no host discovery or forwarding occurs on behalf of the request

#### Scenario: Discovery only

- **WHEN** a caller with only `capabilities.read` asks for capabilities
- **THEN** the only advertised operation is `capabilities.read`
- **AND** its thread list request returns HTTP 403 with code `forbidden` and no resource data

#### Scenario: Identify a mesh orb

- **WHEN** a caller with discovery and route access requests capabilities from a mesh orb
- **THEN** the response includes `data.orb.host`, `data.orb.id` and the operation `routes.read`
- **AND** a caller with discovery alone can verify the same identity without receiving route access

### Requirement: Read without changing sessions

The thread list SHALL use the local catalog, validated host cache and any validated mesh snapshot maintained by the daemon. No public GET request SHALL initiate remote polls, write the host cache, reconcile membership or mutate durable sessions. Independent background polling and existing operator actions SHALL retain their current behavior.

#### Scenario: An execution host reports a missing session

- **WHEN** a cached thread references a session the local owner has yet to register and an empty imported session awaits reconciliation
- **THEN** a thread list includes the active thread with its reported session address
- **AND** the request neither registers the missing session nor archives the imported one

#### Scenario: Cold start

- **WHEN** a configured descendant has no validated cache entry at request time
- **THEN** the request completes using the known rows without waiting for that descendant
- **AND** a later request includes its eligible threads after a successful background poll

### Requirement: Addressed thread summaries

The daemon SHALL list active threads from the local orb, configured descendants and authorized mesh destinations in `data.threads`, ordered by full thread address. It SHALL exclude archived threads and threads in known archived sessions. The initial release SHALL return exactly seven fields per row.

#### Scenario: Read a thread summary

- **WHEN** an operator requests the thread list
- **THEN** each row includes all seven fields, including those with null values

| Field | Type | Meaning |
| --- | --- | --- |
| `thread` | string | Execution address in `host/id` form |
| `session` | string | Owning session address in `host/id` form |
| `thread_name` | string | Public name or neutral label |
| `status` | string | Initially `parked`, `working`, `waiting_for_you`, `turn_finished`, `failed`, `interrupted`, `ready_for_review` or `done` |
| `provider` | string or null | Provider when known |
| `pending_request` | string or null | `approval`, `question` or null |
| `online` | boolean | Last observed connectivity of the execution host |

#### Scenario: Distinguish the execution host from the session owner

- **WHEN** `laptop/review` and `devbox/review` belong to `buildbox/feature` and devbox is two hops away
- **THEN** each full thread address appears once, in address order, with the same owning session
- **AND** the response contains no route-specific identity

#### Scenario: Report an offline thread

- **WHEN** background discovery marks a previously observed operator branch unavailable after a timeout, invalid panel, or error response including a relay's own HTTP 409
- **THEN** the serving orb returns HTTP 200 with the last validated active rows for that branch marked `online` false and the other known rows intact
- **AND** a subsequent successful poll restores the reported connectivity without duplicating a thread

#### Scenario: No active threads

- **WHEN** all known threads are archived or their owning sessions are archived
- **THEN** the response is HTTP 200 with an empty `data.threads` array

#### Scenario: Ambiguous ownership

- **WHEN** two operator branches claim the same execution host, a mesh identity conflicts with an operator branch or a mesh host and UUID do not uniquely identify each other
- **THEN** the server returns HTTP 409 with code `ambiguous_host` and no partial list

#### Scenario: Local snapshot failure

- **WHEN** the serving orb encounters another internal error assembling the list
- **THEN** it returns HTTP 500 with code `internal_error` and no partial list or underlying diagnostic

#### Scenario: Multiple paths to one orb

- **WHEN** two mesh paths identify the same execution host and UUID
- **THEN** the public list and corresponding event snapshot each show the selected path's authorized threads once with their original thread and session addresses
- **AND** neither result includes route details or rows visible only through another path

### Requirement: Explicit integration operations

Grants SHALL retain issued operations. Presets SHALL grant `capabilities.read` and `threads.list`, plus `events.subscribe` for observers and readers, `conversations.read` for readers and `prompts.compose` and `prompts.submit` for editors. No preset grants approval rights. Custom grants SHALL require at least one supported operation and include discovery. Only the operator and explicit custom grants SHALL have `routes.read`.

#### Scenario: Refuse implicit privilege

- **WHEN** a caller presents an integration credential to a private operator, approval or reviewer route
- **THEN** access is denied and no action is taken

#### Scenario: Reject unsupported permissions

- **WHEN** the operator requests an unknown permission, malformed scope or nonexistent workspace
- **THEN** the command fails without issuing a credential

#### Scenario: An existing grant survives an upgrade

- **WHEN** a previously issued editor token has only discovery and thread listing
- **THEN** discovery still advertises only those two operations and prompt requests return HTTP 403

#### Scenario: Preserve existing observers

- **WHEN** a previously issued observer has only discovery and thread listing
- **THEN** discovery does not advertise events and an attempted subscription receives HTTP 403

#### Scenario: Separate discovery and route permissions

- **WHEN** an observer or reader requests `GET /api/v1/routes` or `GET /api/v1/mesh` on a mesh orb
- **THEN** the daemon returns HTTP 403 with code `forbidden` and no topology or thread data

### Requirement: Universal command line client

The CLI SHALL support `capabilities`, `routes [--host HOST]`, `threads list`, `conversation`, `compose --stdin` and `submit --stdin` on v1. It SHALL use the local orb by default and accept either paired loopback address and grant file options or an explicit `--profile FILE` without needing operator configuration. It SHALL check capabilities before sending content and SHALL NOT fall back to operator routes or credentials.

#### Scenario: Find waiting threads

- **WHEN** a script runs `threads list --status waiting_for_you --format json` with a scoped grant
- **THEN** it receives a single v1 JSON response on stdout containing just the matching rows in address order, with exit 0 and empty stderr

#### Scenario: Distinguishable failures

- **WHEN** usage or input, authentication, permission, target, conflict, transport, or protocol and server errors occur respectively
- **THEN** the CLI exits with 2, 3, 4, 5, 6, 7 or 8, leaves stdout empty and diagnoses the failure on stderr without printing secrets or prompt bodies

#### Scenario: Inspect one destination

- **WHEN** a script runs `orbmux routes --host dev`
- **THEN** the CLI filters the authorized v1 routes locally and emits an empty array if no destination matches

#### Scenario: Select a direct orb

- **WHEN** the caller supplies a profile with host, UUID, loopback address and grant file
- **THEN** the CLI verifies the host and UUID in capabilities and sends `x-orbmux-expected-id` on every request
- **AND** targeted commands require an explicit thread on that host and leave the local mesh unchanged

#### Scenario: Detect a different orb

- **WHEN** the identity in capabilities differs from the direct profile
- **THEN** the CLI exits with 6 without sending content, contacting another orb or using operator credentials

### Requirement: Scoped thread operations

The daemon SHALL require the respective operation and match the current execution thread, session owner, execution host or workspace against the grant on each request. Conversation and prompt operations SHALL serve only active threads executing locally or reachable through a validated mesh route. It SHALL reject malformed input without reflecting it.

#### Scenario: Conversation history

- **WHEN** a caller with `conversations.read` requests `GET /api/v1/conversation?thread=HOST/ID` in scope
- **THEN** the response identifies the thread and lists verified user messages, completed assistant text and submitted results by turn in chronological order
- **AND** it excludes drafts, queued work, provider commands, tool events, requests and private state

#### Scenario: Target unavailable

- **WHEN** the caller has the operation but the target is missing, outside scope, known only through the operator tree, archived or in an archived session
- **THEN** the daemon returns HTTP 404 with `thread_unavailable` without forwarding or mutating any thread

### Requirement: Public event visibility

The daemon SHALL capture changes to safe public summaries at successful local commits and validated operator or mesh observations. Each change SHALL identify the execution thread, kind and stable event ID. The daemon SHALL apply current grants and workspace membership to live and replayed records. Unsubmitted drafts, automatic titles, request text, conversation content and internal routing details SHALL remain private.

#### Scenario: Notification and result updates

- **WHEN** a thread starts work, requests an approval, submits a result or changes observed connectivity
- **THEN** the stream carries the corresponding authorized changes and the public row, including the request kind when applicable
- **AND** a thread leaving the active list emits a removal without a row

#### Scenario: One checkpoint changes multiple lifecycle markers

- **WHEN** a worker submits a result and finishes its turn in one committed update
- **THEN** the subscriber receives `result.submitted` followed by `turn.finished` with distinct IDs and continuation cursors and the same final row

#### Scenario: Workspace edit

- **WHEN** a saved workspace drops a session before a subscriber replays its changes
- **THEN** the subscriber receives no changes for that session and continues receiving changes for other authorized sessions

#### Scenario: Revoke a subscription

- **WHEN** the operator revokes the grant while the connection is idle
- **THEN** the server sends a terminal `unauthorized` error and closes the stream
- **AND** reconnecting with that grant and any cursor fails with HTTP 401

#### Scenario: Change routes without changing a thread

- **WHEN** another mesh path becomes the selected route to the same destination and all public row fields are unchanged
- **THEN** the route inspection reflects the new path and the public thread event cursor stays unchanged

## ADDED Requirements

### Requirement: Explicit mesh trust

An orb MAY opt in with a stable non-nil UUID in `mesh.id` and up to 32 directed `mesh.links`. Each link SHALL pin a unique peer host, non-nil UUID, fixed loopback address and integration grant file. Discovery SHALL use only configured connections.

#### Scenario: Reject conflicting links

- **WHEN** a link duplicates a host, UUID or listener, references the local orb, overlaps a direct operator child or uses a non-loopback address or zero port
- **THEN** the daemon rejects the configuration without connecting to a neighbor

#### Scenario: Rotate a grant

- **WHEN** the operator replaces a link grant file referenced by a relative path
- **THEN** the next link request reads the replacement relative to the configuration directory
- **AND** neither advertised addresses nor private operator credentials can substitute for a configured link

### Requirement: Scoped mesh discovery

A mesh daemon SHALL require `routes.read` for `GET /api/v1/routes` and both `routes.read` and `threads.list` for `GET /api/v1/mesh`. It SHALL expose only authorized destinations and exclude socket addresses, grant files, credentials, private paths and prompt content.

#### Scenario: Exchange public summaries

- **WHEN** a permitted neighbor requests the current advertisement
- **THEN** it receives the source host and UUID, selected online paths of host and UUID pairs and only the authorized public rows for each path
- **AND** the request initiates no downstream discovery

#### Scenario: Ignore a loop or excessive path

- **WHEN** an advertised path would repeat an orb or exceed eight hops after adding the receiver
- **THEN** the receiver excludes that path from routing and further advertisements

#### Scenario: Inspect alternative paths

- **WHEN** an authorized client requests routes while a destination is reachable through several neighbors
- **THEN** `data.routes` contains one entry for the destination with `host`, `id`, `online`, `selected` and `paths`
- **AND** each candidate reports its host sequence and connectivity, with the shortest online path selected and ties resolved by host names in lexicographic order

#### Scenario: Lose connectivity

- **WHEN** a transport failure affects the only validated path to a destination
- **THEN** its selected path becomes null and its last known rows report `online` false until five seconds after the last success
- **AND** the daemon removes the expired path and rows unless a successful observation refreshes them

#### Scenario: Lose authorization

- **WHEN** a neighbor rejects the link grant, reports a different identity or returns an invalid advertisement
- **THEN** the daemon withdraws that link's observations immediately without the transport failure grace period

### Requirement: Authorized operation relay

The daemon SHALL route only public conversation, compose and submit requests along the selected online path. Each hop SHALL check the requested operation and scope, expected identity, remaining path and owning session. Each relay SHALL use its configured next-hop grant with `routes.read`, `threads.list` and the requested operation. It SHALL NOT forward the original bearer credential or retry the request on another path.

#### Scenario: Compose through a relay

- **WHEN** an authorized caller composes a prompt for an idle thread two hops away
- **THEN** only the execution orb saves the exact draft and the caller receives the usual public receipt
- **AND** the thread and session retain their original ownership

#### Scenario: A hop denies the operation

- **WHEN** the selected relay or destination denies compose permission but another path would allow it
- **THEN** the caller receives HTTP 403 with `forbidden` and no draft is written

#### Scenario: Reject changed routing state

- **WHEN** a hop observes a different path, destination identity or owning session from the one authorized
- **THEN** the request fails without acting on the changed target or forwarding through a different relay

#### Scenario: A route stops responding

- **WHEN** the selected route becomes unreachable during an operation
- **THEN** the daemon reports HTTP 503 with `route_unavailable` and the CLI exits with 7
- **AND** neither daemon nor CLI automatically retries, queues the request or switches to direct access
