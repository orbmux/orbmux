## MODIFIED Requirements

### Requirement: Authenticated protocol discovery

The daemon SHALL serve `GET /api/v1/capabilities`, `GET /api/v1/threads`, `GET /api/v1/conversation`, `POST /api/v1/compose`, `POST /api/v1/submit` and `GET /api/v1/events` on its existing listener. It SHALL authenticate a local operator or active integration before queries or resource access. Discovery SHALL list only implemented, granted operations. Only mesh orbs SHALL return `data.orb` or advertise `routes.read`.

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

### Requirement: Universal command line client

The CLI SHALL support `capabilities`, `routes [--host HOST]`, `threads list`, `conversation`, `compose --stdin` and `submit --stdin` on v1. Both prompt commands SHALL accept optional `--operation-id UUID`. The CLI SHALL default to the local orb and accept a paired loopback address and grant file or explicit `--profile FILE` without operator configuration. It SHALL check capabilities before sending content and SHALL NOT fall back to operator routes or credentials.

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

#### Scenario: Send one prompt with an ID

- **WHEN** a caller supplies a valid `--operation-id` and the orb advertises support
- **THEN** the CLI sends the ID as `operation_id` with the original input and requires the same ID, thread and expected state in the receipt
- **AND** a missing or mismatched receipt ID causes exit 8 without printing a receipt or retrying

#### Scenario: Refuse unsafe delivery

- **WHEN** the action is granted but `data.prompt_operation_ids` is absent or not true
- **THEN** a command with an ID exits 8 before transmitting prompt content
- **AND** a malformed or nil UUID exits 2 before discovery

### Requirement: Independent prompt actions

The daemon SHALL require `prompts.compose` for `POST /api/v1/compose` and `prompts.submit` for `POST /api/v1/submit`. Both accept only `thread`, nonblank UTF-8 `text` up to 16384 bytes and an optional non-nil UUID `operation_id`. The CLI SHALL preserve stdin verbatim. Submission and targeted integration commands SHALL require explicit addresses. Operator reads and composition MAY use the configured thread. Neither action SHALL answer a request, grant approval or replace a draft.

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

## ADDED Requirements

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
