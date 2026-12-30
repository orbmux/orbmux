## MODIFIED Requirements

### Requirement: Authenticated protocol discovery

The daemon SHALL serve `GET /api/v1/capabilities`, `GET /api/v1/threads`, `GET /api/v1/conversation`, `POST /api/v1/compose`, `POST /api/v1/submit` and `GET /api/v1/events` on its existing listener. It SHALL authenticate a local operator or active integration before queries or resource access. Discovery SHALL list only implemented, granted operations. Only mesh orbs SHALL return `data.orb` or advertise `routes.read` or `queue.manage`.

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

### Requirement: Explicit integration operations

Grants SHALL retain issued operations. Presets SHALL grant `capabilities.read` and `threads.list`, plus `events.subscribe` for observers and readers, `conversations.read` for readers and `prompts.compose` and `prompts.submit` for editors. No preset grants approval rights. Custom grants SHALL require at least one supported operation and include discovery. Only the operator and explicit custom grants SHALL have `routes.read` or `queue.manage`.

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

### Requirement: Universal command line client

The CLI SHALL support `capabilities`, `routes [--host HOST]`, `threads list`, `conversation`, `compose --stdin`, `submit --stdin` and `queue` on v1. Both prompt commands SHALL accept optional `--operation-id UUID`. The CLI SHALL default to the local orb and accept a paired loopback address and grant file or explicit `--profile FILE` without operator configuration. It SHALL check capabilities before sending content and SHALL NOT fall back to operator routes or credentials.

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
- **AND** conversation, compose and submit require an explicit thread on that host and leave the local mesh unchanged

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

## ADDED Requirements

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
