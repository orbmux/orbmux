## MODIFIED Requirements

### Requirement: Authenticated protocol discovery

The daemon SHALL serve `GET /api/v1/capabilities`, `GET /api/v1/threads`, `GET /api/v1/conversation`, `POST /api/v1/compose` and `POST /api/v1/submit` on its existing listener. It SHALL authenticate the local operator or an active integration bearer credential before query handling or resource access. A reviewer, peer or host-link credential SHALL NOT confer public API access. Discovery SHALL list only implemented operations granted to the caller.

#### Scenario: Discover implemented operations

- **WHEN** an authenticated operator requests `GET /api/v1/capabilities`
- **THEN** the daemon returns HTTP 200 with JSON version 1 and a `data.operations` array containing `capabilities.read`, `threads.list`, `conversations.read`, `prompts.compose` and `prompts.submit`
- **AND** the daemon advertises no future operations or credentials

#### Scenario: Reject other credentials

- **WHEN** a v1 operation receives a missing or invalid bearer credential, including a reviewer, peer or parent link token with forwarding headers
- **THEN** it returns HTTP 401 with code `unauthorized` and no resource data
- **AND** no host discovery or forwarding occurs on behalf of the request

#### Scenario: Discovery only

- **WHEN** a caller with only `capabilities.read` asks for capabilities
- **THEN** the only advertised operation is `capabilities.read`
- **AND** its thread list request returns HTTP 403 with code `forbidden` and no resource data

### Requirement: Versioned JSON responses

Each supported v1 request SHALL return `application/json` with integer `version` equal to 1 and exactly one of `data` or `error`. An error SHALL contain a stable string `code` and a human-readable `message`. Error text SHALL exclude request values, credentials, private text and internal diagnostics. Within v1 the server SHALL preserve the meaning and types of required fields. Consumers SHALL tolerate additional response fields and unknown operation names.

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

The thread list SHALL use the local catalog and the validated host cache maintained by the daemon. No public GET request SHALL initiate remote polls, write the host cache, reconcile membership or mutate durable sessions. Independent background polling and existing operator actions SHALL retain their current behavior.

#### Scenario: An execution host reports a missing session

- **WHEN** a cached thread references a session the local owner has yet to register and an empty imported session awaits reconciliation
- **THEN** a thread list includes the active thread with its reported session address
- **AND** the request neither registers the missing session nor archives the imported one

#### Scenario: Cold start

- **WHEN** a configured descendant has no validated cache entry at request time
- **THEN** the request completes using the known rows without waiting for that descendant
- **AND** a later request includes its eligible threads after a successful background poll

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

A grant SHALL persist its operations at issuance. All named presets SHALL include `capabilities.read` and `threads.list`. Newly issued readers SHALL also receive `conversations.read` and newly issued editors SHALL also receive `prompts.compose` and `prompts.submit`. Observer and orchestrator SHALL retain the two initial reads. Custom grants SHALL require at least one supported operation and always include discovery. No preset SHALL confer implicit approval rights or gain permissions on upgrade.

#### Scenario: Refuse implicit privilege

- **WHEN** a caller presents an integration credential to a private operator, approval or reviewer route
- **THEN** access is denied and no action is taken

#### Scenario: Reject unsupported permissions

- **WHEN** the operator requests an unknown permission, malformed scope or nonexistent workspace
- **THEN** the command fails without issuing a credential

#### Scenario: An existing grant survives an upgrade

- **WHEN** a previously issued editor token has only discovery and thread listing
- **THEN** discovery still advertises only those two operations and prompt requests return HTTP 403

## ADDED Requirements

### Requirement: Universal command line client

The CLI SHALL support `capabilities`, `threads list`, `conversation`, `compose --stdin` and `submit --stdin` on v1. It SHALL accept paired loopback address and grant file options without needing operator configuration. It SHALL check capabilities before sending content and SHALL NOT fall back to operator routes or credentials.

#### Scenario: Find waiting threads

- **WHEN** a script runs `threads list --status waiting_for_you --format json` with a scoped grant
- **THEN** it receives a single v1 JSON response on stdout containing just the matching rows in address order, with exit 0 and empty stderr

#### Scenario: Distinguishable failures

- **WHEN** usage or input, authentication, permission, target, conflict, transport, or protocol and server errors occur respectively
- **THEN** the CLI exits with 2, 3, 4, 5, 6, 7 or 8, leaves stdout empty and diagnoses the failure on stderr without printing secrets or prompt bodies

### Requirement: Scoped thread operations

The daemon SHALL require the respective operation and match the current execution thread, session owner, execution host or workspace against the grant on each request. Conversation and prompt operations SHALL serve only active threads executing locally. It SHALL reject malformed input without reflecting it.

#### Scenario: Conversation history

- **WHEN** a caller with `conversations.read` requests `GET /api/v1/conversation?thread=HOST/ID` in scope
- **THEN** the response identifies the thread and lists verified user messages, completed assistant text and submitted results by turn in chronological order
- **AND** it excludes drafts, queued work, provider commands, tool events, requests and private state

#### Scenario: Target unavailable

- **WHEN** the caller has the operation but the target is missing, outside scope, remote, archived or in an archived session
- **THEN** the daemon returns HTTP 404 with `thread_unavailable` without forwarding or mutating any thread

### Requirement: Independent prompt actions

The daemon SHALL require `prompts.compose` for `POST /api/v1/compose` and `prompts.submit` for `POST /api/v1/submit`. Both accept only a thread address and nonblank UTF-8 text up to 16384 bytes. The CLI SHALL preserve stdin verbatim and require an explicit thread address for every submission and each targeted integration command. Operator reads and composition MAY use the configured thread. Neither action SHALL answer a request, grant approval or replace a private draft.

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

- **WHEN** a prompt targets an existing draft, outstanding request, result awaiting review or busy thread
- **THEN** the daemon returns HTTP 409 with `thread_conflict` without modifying existing work or disclosing its contents
