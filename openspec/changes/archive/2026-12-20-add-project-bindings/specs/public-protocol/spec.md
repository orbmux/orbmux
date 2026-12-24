## MODIFIED Requirements

### Requirement: Explicit integration operations

Grants SHALL retain issued operations. Presets SHALL grant `capabilities.read` and `threads.list`, plus `events.subscribe` for observers and readers, `conversations.read` for readers and `prompts.compose` and `prompts.submit` for editors. No preset grants approval rights. Custom grants SHALL require at least one supported operation and include discovery. Only the operator and explicit custom grants SHALL have `routes.read`, `queue.manage` or `bindings.resolve`.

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

## ADDED Requirements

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
