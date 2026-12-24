## MODIFIED Requirements

### Requirement: Authenticated protocol discovery

The daemon SHALL serve `GET /api/v1/capabilities`, `GET /api/v1/threads`, `GET /api/v1/conversation`, `POST /api/v1/compose`, `POST /api/v1/submit` and `GET /api/v1/events` on its existing listener. It SHALL authenticate the local operator or an active integration bearer credential before query handling or resource access. A reviewer, peer or host-link credential SHALL NOT confer public API access. Discovery SHALL list only implemented operations granted to the caller.

#### Scenario: Discover implemented operations

- **WHEN** an authenticated operator requests `GET /api/v1/capabilities`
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

### Requirement: Explicit integration operations

Grants SHALL retain the operations issued. Named presets SHALL include `capabilities.read` and `threads.list`. New observers and readers SHALL also receive `events.subscribe`, readers `conversations.read` and editors `prompts.compose` and `prompts.submit`. Orchestrators retain the two initial reads. Custom grants SHALL require at least one supported operation and include discovery. No preset SHALL grant implicit approval rights or gain permissions on upgrade.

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

## ADDED Requirements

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

The daemon SHALL capture changes to safe public summaries at successful local commits and validated descendant observations. Each change SHALL identify the execution thread, kind and stable event ID. The daemon SHALL apply current grants and workspace membership to live and replayed records. Unsubmitted drafts, automatic titles, request text, conversation content and internal routing details SHALL remain private.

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

### Requirement: Scriptable event delivery

The CLI SHALL expose `orbmux events subscribe` with exactly one of `--live`, `--snapshot`, or `--after CURSOR` and JSON Lines output. It SHALL preserve the existing public credential rules and distinguish a gap from a disconnect.

#### Scenario: Consume a stream

- **WHEN** the CLI receives split or combined JSON Lines and blank heartbeats
- **THEN** it flushes each successful record to stdout as a single JSON line and omits heartbeats

#### Scenario: Handle interruption

- **WHEN** the stream ends unexpectedly or the requested cursor has expired
- **THEN** the CLI reports the failure on stderr and exits with 7 for a disconnect or 9 for an expired cursor
- **AND** a terminal authentication failure uses exit 3 without exposing a token or server diagnostic
