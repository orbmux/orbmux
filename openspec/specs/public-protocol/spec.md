# public-protocol Specification

## Purpose

Give independent clients a versioned way to discover available operations and identify active threads without exposing private drafts or depending on the internal operator model.

## Requirements

### Requirement: Authenticated protocol discovery

The daemon SHALL serve `GET /api/v1/capabilities`, `GET /api/v1/threads`, `GET /api/v1/conversation`, `POST /api/v1/compose`, `POST /api/v1/submit` and `GET /api/v1/events` on its existing listener. It SHALL authenticate a local operator or active integration before queries or resource access. Discovery SHALL list only implemented, granted operations. Only mesh orbs SHALL advertise `routes.read` or `queue.manage`. Non-mesh orbs SHALL return `data.orb` only for plugin data grants.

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

#### Scenario: Discover support for operation IDs

- **WHEN** a caller with either `prompts.compose` or `prompts.submit` requests capabilities
- **THEN** the daemon returns `data.prompt_operation_ids` set to true without granting additional operations
- **AND** the field is absent for callers with neither permission

#### Scenario: Discover queue management

- **WHEN** an operator or a caller granted `queue.manage` requests capabilities
- **THEN** the operation appears only on a mesh orb
- **AND** discovery exposes no queued text, owner identity or private credentials

#### Scenario: Identify a direct storage authority

- **WHEN** a caller with a plugin data grant requests capabilities
- **THEN** the daemon returns its storage identity in `data.orb`, the current binding in `data.plugin_data` and supported operations in `data.plugin_operations`
- **AND** `data.operations` lists only the permissions currently available to this grant

### Requirement: Versioned JSON responses

Successful subscriptions SHALL use `application/x-ndjson`. Other supported v1 responses SHALL use `application/json`. Each object SHALL contain integer `version` 1 and exactly one of `data` or `error`. Errors SHALL have a stable string `code` and readable `message` without request values, secrets or internal diagnostics. Required fields SHALL retain their types and meanings. Clients SHALL tolerate extra fields and unknown operations.

#### Scenario: Reject an unsupported filter

- **WHEN** an authenticated caller passes a nonempty query string to discovery or listing
- **THEN** the server returns HTTP 400 with `error.code` equal to `invalid_request`
- **AND** the response omits `data` and the supplied query text

#### Scenario: Reject an unsupported major

- **WHEN** a caller requests `GET /api/v2/threads` on a daemon implementing only v1
- **THEN** the request returns HTTP 404 without resolving to a v1 or legacy operator handler

#### Scenario: Read a newer response

- **WHEN** the reference consumer reads a v1 fixture with an additional object field and an unknown operation
- **THEN** it can still identify `threads.list` and decode the known fields
- **AND** it rejects a response declaring a different major version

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

### Requirement: Public metadata only

A thread title SHALL be returned verbatim only when the execution host's public name record matches the current title for the full thread address. Otherwise the server SHALL use `Thread ` followed by the first eight characters of the thread ID or the full ID if shorter. The API SHALL exclude draft bodies, unverified titles, conversation content, request text, credentials, checkout paths, and host discovery internals from discovery and listing.

#### Scenario: Park a draft and change its status

- **WHEN** a unique line from an unsent prompt becomes a thread's automatic title and the user subsequently edits and sends the prompt
- **THEN** neither the original marker nor the edited text occurs in discovery or listing before or after sending
- **AND** a deliberate public rename appears after refresh

#### Scenario: Resist stale or unrelated name records

- **WHEN** a cached or legacy host lacks a matching title record, or another host advertises a name for the same local ID
- **THEN** the affected row uses its neutral label even after reconnecting until its own host supplies matching evidence

#### Scenario: An agent needs input

- **WHEN** an active thread has a pending approval or question
- **THEN** `pending_request` contains only `approval` or `question`
- **AND** other threads with no request carry JSON null for that field

### Requirement: Existing clients remain compatible

The new API SHALL preserve the existing operator, reviewer, host-link, CLI and Lua interfaces. It SHALL introduce no public mutation operation in ORB-43.

#### Scenario: Keep routes independent

- **WHEN** an operator uses the existing `list`, `hosts` or `--thread HOST/ID status` commands after enabling v1
- **THEN** the commands retain their existing response shapes and visibility
- **AND** an authenticated POST to `/api/v1/threads` returns HTTP 405 without creating a thread

### Requirement: Local integration credentials

The local CLI SHALL grant, list and revoke named credentials with exactly one explicit scope. It SHALL return a fresh bearer secret only on successful grant and persist only its digest with grant metadata. Existing grants SHALL survive daemon restarts. A completed revocation SHALL prevent access on every subsequent request, even after reissuing the same name.

#### Scenario: Manage an integration

- **WHEN** the operator grants a named credential
- **THEN** the result includes name, scope, preset, operations and token
- **AND** listing omits tokens and digests, and a duplicate name fails without changing existing grants

#### Scenario: Revoke a live token

- **WHEN** the operator revokes an integration and the same client requests any v1 operation again
- **THEN** it receives HTTP 401 with code `unauthorized` while other grants keep working
- **AND** granting the name again issues a different token

#### Scenario: Revoke after a checkout moves

- **WHEN** the daemon's configured worker directory disappears
- **THEN** the operator can still list and revoke grants using the local orb configuration

#### Scenario: Invalid registry

- **WHEN** the daemon cannot validate the saved registry for an integration read
- **THEN** it returns HTTP 500 with code `internal_error` and no grant data or underlying diagnostics
- **AND** operator reads continue to work

### Requirement: Explicit integration operations

Grants SHALL retain operations on upgrade. Presets SHALL grant `capabilities.read` and `threads.list`, plus `events.subscribe` for observers and readers, `conversations.read` for readers and `prompts.compose` and `prompts.submit` for editors. No preset grants approval rights. Custom grants SHALL require at least one supported operation and include discovery. Only the operator and explicit custom grants SHALL have `routes.read`, `queue.manage` or `bindings.resolve`.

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

#### Scenario: Separate queue management from prompt submission

- **WHEN** an editor with `prompts.submit` and no explicit `queue.manage` grant requests queue access
- **THEN** the daemon returns HTTP 403 without showing or changing any item
- **AND** a queue manager lacking `prompts.submit` cannot add or release a submission

#### Scenario: Downgrade a plugin data grant

- **WHEN** the operator removes write permission from a plugin data grant
- **THEN** a subsequent mutation or resolution fails while reads with the same grant and epoch remain authorized
- **AND** the grant still cannot access threads, routes or operator functions

### Requirement: Scope public metadata

The daemon SHALL limit each integration list to active rows matching the full execution thread address, owning session address, execution host, named local workspace or entire configured orb selected by the grant. It SHALL preserve the operator's public privacy rules, ordering and offline semantics. The client SHALL NOT broaden its grant with query parameters or routing headers.

#### Scenario: Workspace observer

- **WHEN** a thread executes on a descendant and its owning session belongs to the granted workspace on the issuing orb
- **THEN** the observer sees only matching rows, including cached offline rows
- **AND** changing saved membership changes the next response without restarting the daemon
- **AND** missing membership returns no matches and invalid or ambiguous membership fails with a generic internal error

#### Scenario: Independent addresses

- **WHEN** threads on different hosts share an ID and session
- **THEN** a thread or execution host grant matches only its target, a session grant matches both, and an orb grant includes every active row

### Requirement: Universal command line client

The CLI SHALL support `capabilities`, `routes [--host HOST]`, `threads list`, `conversation`, `compose --stdin`, `submit --stdin`, `queue` and `bindings` on v1. Both prompt commands SHALL accept optional `--operation-id UUID`. The CLI SHALL default to the local orb and accept a paired loopback address and grant file or explicit `--profile FILE` without operator configuration. It SHALL check capabilities before sending content and SHALL NOT fall back to operator routes or credentials.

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
- **AND** conversation, compose and submit require an explicit address or a selected binding resolving to that host and leave the local mesh unchanged

#### Scenario: Detect a different orb

- **WHEN** the identity in capabilities differs from the direct profile
- **THEN** the CLI exits with 6 without sending content, contacting another orb or using operator credentials

#### Scenario: Send one prompt with an ID

- **WHEN** a caller supplies a valid `--operation-id` and the orb advertises support
- **THEN** the CLI sends the ID as `operation_id` with the original input and requires the same ID, thread and expected state in the receipt
- **AND** a missing or mismatched receipt ID causes exit 8 without printing a receipt or retrying

#### Scenario: Refuse unsafe delivery

- **WHEN** the action is granted but `data.prompt_operation_ids` is absent or not true
- **THEN** a compose or submit command with an ID exits 8 before transmitting prompt content
- **AND** a malformed or nil UUID exits 2 before discovery

#### Scenario: Address a remote thread through a queue profile

- **WHEN** a caller uses `queue add --thread dev/main --operation-id UUID --stdin` with a profile pinned to a different originating orb
- **THEN** the CLI checks the origin's identity and permissions before transmitting the exact input to its queue
- **AND** the submission retains `dev/main` as its execution address

#### Scenario: Handle queue failures

- **WHEN** the server reports `queue_rejected`, `queue_unavailable`, `queue_conflict` or `operation_conflict`
- **THEN** the CLI exits with 4 for rejection, 5 for an unavailable item or 6 for either conflict and keeps private text and server diagnostics off both output streams
- **AND** an invalid or mismatched item receipt exits with 8 before printing any data

### Requirement: Scoped thread operations

The daemon SHALL require the respective operation and match the current execution thread, session owner, execution host or workspace against the grant on each request. Conversation and prompt operations SHALL serve only active threads executing locally or reachable through a validated mesh route. It SHALL reject malformed input without reflecting it.

#### Scenario: Conversation history

- **WHEN** a caller with `conversations.read` requests `GET /api/v1/conversation?thread=HOST/ID` in scope
- **THEN** the response identifies the thread and lists verified user messages, completed assistant text and submitted results by turn in chronological order
- **AND** it excludes drafts, queued work, provider commands, tool events, requests and private state

#### Scenario: Target unavailable

- **WHEN** the caller has the operation but the target is missing, outside scope, known only through the operator tree, archived or in an archived session
- **THEN** the daemon returns HTTP 404 with `thread_unavailable` without forwarding or mutating any thread

### Requirement: Independent prompt actions

`POST /api/v1/compose` and `POST /api/v1/submit` SHALL require `prompts.compose` and `prompts.submit` respectively. Both accept `thread`, nonblank UTF-8 `text` up to 16384 bytes and optional `operation_id` (non-nil UUID), `binding` and `project`. The CLI SHALL preserve stdin verbatim. Submission and integration actions require a target or binding. Operator reads and compose MAY use the configured thread. Neither action may answer a request, grant approval or replace a draft.

#### Scenario: Prepare for review

- **WHEN** a permitted client composes a multiline prompt on an idle thread
- **THEN** the operator can review the exact saved draft after restart, no worker starts and the receipt omits the body

#### Scenario: Revoke during upload

- **WHEN** a grant is revoked after the daemon accepts the headers and before it receives the complete body
- **THEN** the daemon returns HTTP 401 without saving a draft or queuing a turn

#### Scenario: Explicit submission

- **WHEN** an authorized client submits new text to an explicit idle target
- **THEN** the daemon queues only that text as user input and returns a receipt identifying the thread

#### Scenario: Protect an existing decision

- **WHEN** a new prompt targets an existing draft, outstanding request, result awaiting review or busy thread
- **THEN** the daemon returns HTTP 409 with `thread_conflict` without modifying existing work or disclosing its contents

#### Scenario: Preserve requests without an ID

- **WHEN** the client omits the ID
- **THEN** the prompt body and receipt retain their existing fields and the daemon never automatically retries the write

#### Scenario: Reject an invalid ID

- **WHEN** the request supplies a null, malformed or nil `operation_id`
- **THEN** the daemon returns HTTP 400 with `invalid_request` without forwarding or changing the thread

### Requirement: Scoped event subscriptions

The daemon SHALL serve `GET /api/v1/events` to callers with `events.subscribe`. It SHALL accept exactly one of `mode=live`, `mode=snapshot` or `after=CURSOR`. Each nonblank response line SHALL be a complete v1 JSON envelope. Each data record SHALL carry an opaque continuation cursor.

#### Scenario: Start live

- **WHEN** the client subscribes in live mode
- **THEN** a ready record marks the starting position and only subsequent authorized changes follow

#### Scenario: Snapshot boundary

- **WHEN** the client requests a snapshot and changes arrive before it reads the first line
- **THEN** the first record contains current authorized active rows in the same format and order as the public list and the matching cursor
- **AND** all subsequent authorized changes follow in commit order without a gap or an explicit gap error terminates the stream

#### Scenario: Resume after disconnect

- **WHEN** a client supplies a retained cursor
- **THEN** the server acknowledges that position, delivers authorized changes strictly after it with their original IDs and cursors, and continues live

#### Scenario: Detect a gap

- **WHEN** an unknown cursor, daemon restart or overflow of the last 1024 changes prevents complete replay
- **THEN** the daemon reports `cursor_expired` with HTTP 410 before streaming or a terminal error line during streaming
- **AND** the daemon never silently advances to a later starting point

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

### Requirement: Scriptable event delivery

The CLI SHALL expose `orbmux events subscribe` with exactly one of `--live`, `--snapshot`, or `--after CURSOR` and JSON Lines output. It SHALL preserve the existing public credential rules and distinguish a gap from a disconnect.

#### Scenario: Consume a stream

- **WHEN** the CLI receives split or combined JSON Lines and blank heartbeats
- **THEN** it flushes each successful record to stdout as a single JSON line and omits heartbeats

#### Scenario: Handle interruption

- **WHEN** the stream ends unexpectedly or the requested cursor has expired
- **THEN** the CLI reports the failure on stderr and exits with 7 for a disconnect or 9 for an expired cursor
- **AND** a terminal authentication failure uses exit 3 without exposing a token or server diagnostic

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

The daemon SHALL relay only public conversation, compose and submit requests, starting with the selected online path. Each hop SHALL check the requested operation and scope, expected identity, remaining path and owning session. Each relay SHALL use its configured next-hop grant with `routes.read`, `threads.list` and the requested operation. It SHALL NOT forward the original bearer credential. Only the first orb MAY retry a prompt carrying an operation ID through another authorized path.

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

- **WHEN** the selected route becomes unreachable during a request without an operation ID
- **THEN** the daemon reports HTTP 503 with `route_unavailable` and the CLI exits with 7
- **AND** neither daemon nor CLI automatically retries, queues the request or switches to direct access

### Requirement: Durable prompt receipts

Each orb SHALL bind a prompt ID to its action, exact text, execution thread, owning session and execution orb identity. A relay SHALL persist the binding before forwarding and SHALL obtain confirmation from the execution orb on every replay. The execution orb SHALL commit acceptance with the action and return the original `thread`, `state` and `operation_id` on matching repeats after checking current access and target validity.

#### Scenario: Reconcile concurrent submissions and restart

- **WHEN** identical submissions with one ID arrive concurrently or after execution orb restart
- **THEN** only one input is queued and every successful response reports the same `queued` receipt even if the worker has finished

#### Scenario: Replay a composition

- **WHEN** the operator has edited or cleared the accepted draft and a permitted client repeats its original compose request
- **THEN** the daemon returns the original `draft` receipt and leaves current work untouched

#### Scenario: Reject ID reuse

- **WHEN** a caller reuses an ID with a different action, text, thread, session or execution orb UUID at an orb that has bound that ID
- **THEN** the daemon returns HTTP 409 with `operation_conflict` and the CLI exits 6 without disclosing either input

#### Scenario: Recheck access

- **WHEN** a previous caller loses permission or the thread becomes unavailable
- **THEN** a repeat fails the current authorization or target checks without returning a saved receipt

#### Scenario: Fail an execution checkpoint

- **WHEN** the execution orb cannot commit the action
- **THEN** it never confirms acceptance or leaves a durable receipt for an uncommitted action

### Requirement: Bounded prompt failover

After a link transport failure or a retryable HTTP 503 `route_unavailable` response, the first orb SHALL try at most one other online first hop for a prompt with an ID. The alternate SHALL expose the same thread, session and execution orb UUID under current grants. The request SHALL retain its original operation ID, action and text. Neither intermediate relays nor the CLI SHALL retry automatically.

#### Scenario: Lose a reply after a turn starts

- **WHEN** the preferred relay loses the reply after a turn starts and a second eligible path is available
- **THEN** the first orb recovers the execution receipt over the alternate path without starting another turn
- **AND** an observer can resume from a retained cursor on the same serving daemon across the route change

#### Scenario: Stop on a definitive failure

- **WHEN** a grant denies access, a route precondition is stale, a conflict is reported, a peer lacks support or its reply is malformed
- **THEN** the request stops without attempting a different route or removing the ID
- **AND** a terminal `route_unavailable` error includes `error.retryable` set to false, which every upstream relay respects

#### Scenario: Exhaust eligible paths

- **WHEN** transport fails and there is no eligible alternate or the alternate also loses connectivity
- **THEN** the caller receives `route_unavailable` without any offline queue, unconfigured direct connection or inferred receipt

### Requirement: Explicit remote queue admission

The originating mesh orb SHALL accept `POST /api/v1/queue` with an explicit remote `thread`, a non-nil UUID `operation_id`, nonblank UTF-8 `text` of at most 16384 bytes and optional `ttl_seconds`. The CLI SHALL expose `queue add --thread HOST/ID --operation-id UUID --stdin [--ttl SECONDS]`. Only an explicit addition SHALL create an entry. Ordinary prompt actions, saved drafts and approval decisions SHALL never enter the queue automatically.

#### Scenario: Add previously observed work while disconnected

- **WHEN** an authorized sender adds work for a previously known remote mesh thread during an outage
- **THEN** the origin saves the original operation ID, text, thread, owning session, execution UUID, owner, policy and absolute deadline before acknowledging the addition
- **AND** a local or unknown target cannot be queued by address alone

#### Scenario: Validate the deadline

- **WHEN** the sender omits the lifetime
- **THEN** the origin uses 86400 seconds
- **AND** an explicit lifetime outside the integer range 1 through 2592000 seconds is rejected without creating work

#### Scenario: Protect an existing operation

- **WHEN** a sender repeats an identical addition with the original ID
- **THEN** there is still one item with the original deadline
- **AND** changing the input, target or requested lifetime returns HTTP 409 with `operation_conflict`
- **AND** an ordinary submission cannot use the reserved ID to bypass the queue

### Requirement: Queue inspection and ownership

Queue access SHALL require `queue.manage` on the origin. An integration SHALL see and manage only items owned by that credential and within its current scope. An operator SHALL be able to inspect all items. Addition and release SHALL also require `prompts.submit`. Only the operator SHALL be able to read retained text through `queue show`.

#### Scenario: List safe metadata

- **WHEN** an authorized caller runs `queue list` or requests `GET /api/v1/queue`
- **THEN** `data.items` contains visible entries with `operation_id`, `thread`, `session`, `destination_id`, `policy`, `state`, `created_at` and `expires_at`
- **AND** neither list nor mutation receipts contain prompt text, owner digests or credentials

#### Scenario: Review an individual submission

- **WHEN** the operator invokes `queue show --operation-id UUID` through `POST /api/v1/queue/show` with `operation_id`
- **THEN** the response returns that item's metadata in `data` with `text` only if retained
- **AND** an integration cannot read even its own queued text through this endpoint
- **AND** a successful review response carries `Cache-Control: no-store`

#### Scenario: Reissue a grant

- **WHEN** an integration grant is revoked and a new credential receives its name and scope
- **THEN** the new credential cannot see or manage the former owner's work
- **AND** a caller with queue permission requesting an unknown or inaccessible item receives HTTP 404 with `queue_unavailable`

### Requirement: Queue policy and release

The daemon SHALL apply `offline.hosts` overrides by execution host before `offline.default`, which defaults to `review`. Only explicitly queued `pending` items under `auto` SHALL be eligible for automatic delivery. Before sending, the daemon SHALL recheck the original sender's grants and scope, policy, cancellation, deadline and a live authorized route matching the recorded destination UUID, thread and session.

#### Scenario: Hold through a restart

- **WHEN** the sender queues work under `review`, the origin restarts and the destination reconnects
- **THEN** the entry stays `held` and the worker remains idle
- **AND** a later change to `auto` cannot promote that held item

#### Scenario: Release after review

- **WHEN** the operator or authorized owner runs `queue release --operation-id UUID` through `POST /api/v1/queue/release` with `operation_id` for eligible work
- **THEN** the origin submits the original input with its original operation ID through the authorized mesh
- **AND** a matching execution receipt marks the entry `delivered` and removes the retained text

#### Scenario: Deliver automatically

- **WHEN** a destination governed by `auto` returns while its pending work is still authorized and unexpired
- **THEN** the origin attempts delivery without requiring release
- **AND** pending work loses eligibility for automatic delivery if the host no longer allows it

#### Scenario: Reject queued work for a host

- **WHEN** a sender tries to queue work for an execution host governed by `reject`
- **THEN** the daemon returns HTTP 403 with `queue_rejected` and creates no entry

#### Scenario: Block an unsafe delivery

- **WHEN** the original sender loses access or a different orb or session claims the saved thread address
- **THEN** neither automatic delivery nor operator release sends work to the changed or unauthorized destination
- **AND** a definitive refusal can leave the entry `blocked` for review

### Requirement: Queue cancellation and recovery

The origin SHALL persist delivery state across restarts. It SHALL distinguish known unsent work from an uncertain outcome. Cancellation or expiration of unsent work SHALL remove its text and prevent subsequent delivery. An uncertain submission SHALL never be cancelled as unsent or retried automatically.

#### Scenario: Cancel before delivery

- **WHEN** an authorized caller runs `queue cancel --operation-id UUID` through `POST /api/v1/queue/cancel` with `operation_id` for an unsent item
- **THEN** the entry becomes `cancelled` and cannot launch a turn on reconnection or restart

#### Scenario: Expire during an outage

- **WHEN** the absolute deadline passes before an unsent item can be delivered, including while the origin is stopped
- **THEN** the item becomes `expired` and cannot be released or automatically sent

#### Scenario: Lose a delivery acknowledgement

- **WHEN** delivery cannot be confirmed after transmission or the origin restarts with a `sending` entry
- **THEN** the item remains visible as `uncertain` and cancellation fails with HTTP 409 and `queue_conflict`
- **AND** explicit release before expiry reconciles the same ID through the original target without starting a second turn after acceptance

#### Scenario: Expire an uncertain entry

- **WHEN** the deadline passes while the result is uncertain
- **THEN** the state remains `uncertain`, the retained text is removed and no further submission is allowed

### Requirement: Shared checkout bindings

The operator SHALL be able to use `bindings set --project DIR --thread HOST/ID` and `bindings clear --project DIR` to manage a persistent mapping on the serving orb. The CLI SHALL derive an opaque 64-character lowercase hexadecimal project key on the client and SHALL send no filesystem path. Only the operator SHALL see `data.binding_management` set to true in discovery.

#### Scenario: Share a checkout across editors

- **WHEN** two authorized editors run `bindings resolve --project DIR` from different subdirectories or aliases of one Git checkout after the orb restarts
- **THEN** both receive the same thread, session and pin
- **AND** a linked worktree or separate clone does not inherit the mapping

#### Scenario: Manage the shared destination

- **WHEN** the operator posts a project key and active thread to `/api/v1/bindings/set`
- **THEN** that project resolves to the selected thread until replaced or cleared with `POST /api/v1/bindings/clear`
- **AND** the operator can clear a stale entry and integrations cannot change a shared mapping

### Requirement: Scoped binding resolution

`POST /api/v1/bindings/resolve` SHALL require `bindings.resolve` and exactly one of `thread`, `binding` or `project`. The response SHALL include the current `thread`, owning `session`, opaque `binding` and `source` of `explicit`, `buffer` or `project`. Project responses SHALL echo the project key. A pin SHALL identify one thread on the original catalog, orb, execution destination and session without granting access to it.

#### Scenario: Override one buffer

- **WHEN** an editor retains a pin from `bindings resolve --thread HOST/ID` and supplies it via `--buffer` alongside a project
- **THEN** conversation, compose and submit choose that buffer's thread without changing the project
- **AND** an explicit `--thread` overrides both selectors and requires no binding lookup for the action

#### Scenario: Fail without fallback

- **WHEN** a selected target is missing, ambiguous, stale or outside the current grant
- **THEN** the CLI refuses the operation without using the configured default or a lower-priority selector
- **AND** failed lookup leaves stdin unread and omits private inputs and paths from diagnostics

### Requirement: Binding checks on use

A bound conversation query or prompt body SHALL carry the resolved thread and binding, plus the key when using a project. The origin SHALL check current scope, action permission and pin again before reading or writing. A project key without a binding SHALL be rejected. Ordinary unbound commands SHALL keep their existing behavior.

#### Scenario: Detect a changed project

- **WHEN** the project is reassigned after resolution and before the bound action
- **THEN** the original request fails with HTTP 409 and `binding_conflict` without modifying either thread
- **AND** an absent or inaccessible project lookup returns HTTP 404 and `binding_unavailable`

#### Scenario: Change mesh routes

- **WHEN** a new authorized path reaches the same execution orb, thread and session
- **THEN** the original binding remains usable and no project key or pin is forwarded to the next hop
- **AND** a different execution UUID or owning session cannot receive the bound prompt

### Requirement: Desktop notification example

The public guide SHALL provide a runnable Wayland notification client using only an explicit scoped event subscription. It SHALL show a validated thread address and fixed attention wording, omit titles, content and credentials, and leave the operator in control of focus and actions.

#### Scenario: Find and follow waiting threads

- **WHEN** an online thread is waiting in the initial snapshot or enters that state later
- **THEN** the example issues one notification for that waiting interval
- **AND** repeated rows and a route change to the same thread do not produce a duplicate
- **AND** offline observations alone do not trigger a notification

#### Scenario: Resume with the same grant

- **WHEN** the subscription disconnects
- **THEN** the client resumes after its last applied cursor or takes a snapshot if the cursor expired
- **AND** revocation terminates the client and prevents replay of restricted records

### Requirement: Portable editor example

The guide SHALL provide a runnable editor command using a separate scoped grant to compose selected text from stdin. It SHALL preserve the original input and allow an explicit thread, a buffer pin or a checkout binding.

#### Scenario: Prepare a selection for review

- **WHEN** an editor pipes a multiline selection to the example
- **THEN** the exact input becomes a private draft on the selected idle thread without starting a turn
- **AND** a missing credential or failed selection cannot fall back to another target or operator access

### Requirement: External integration acceptance exercise

The repository SHALL provide a repeatable headless exercise with private scripted orbs, a scoped observer and a separate authorized queue sender.

#### Scenario: Switch paths and recover one submission

- **WHEN** the observer sees a waiting thread through a relay and the path changes
- **THEN** the observer receives one alert and cannot read conversation text or submit an approval
- **AND** a submission queued during an outage stays held across origin restart and reconnection
- **AND** release with a lost reply and recovery through another relay starts one turn
- **AND** the revoked observer cannot resume its subscription

### Requirement: Explicit authorization for plugin data operations

The protocol SHALL advertise supported plugin data operations separately and authorize each operation against the authenticated grant, namespace, authority, scope identity and grant epoch.

#### Scenario: An existing integration connects

- **WHEN** a caller presents an existing thread, discovery or relay grant without plugin data permissions
- **THEN** it cannot read, watch, mutate or resolve plugin data
- **AND** existing thread operations retain their original permissions

#### Scenario: A peer lacks plugin data support

- **WHEN** the configured destination does not advertise the required operation
- **THEN** the client reports that this destination lacks support
- **AND** it sends no plugin data and makes no attempt through a discovered alternative

#### Scenario: A previously valid subscription reconnects

- **WHEN** a request presents an obsolete grant epoch or a different workspace identity
- **THEN** the authority denies access before releasing any values or queued notifications
- **AND** a write without matching current read and write authority cannot return the competing value
