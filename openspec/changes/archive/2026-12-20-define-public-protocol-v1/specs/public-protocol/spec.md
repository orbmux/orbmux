# Public protocol

## Purpose

Give independent clients a versioned way to discover available operations and identify active threads without exposing private drafts or depending on the internal operator model.

## ADDED Requirements

### Requirement: Authenticated protocol discovery

The daemon SHALL serve `GET /api/v1/capabilities` and `GET /api/v1/threads` on its existing listener. Both endpoints SHALL require the daemon's operator bearer credential in ORB-43. Authentication SHALL precede discovery and data access. A host link, reviewer or peer credential SHALL NOT confer public API access.

#### Scenario: Discover implemented operations

- **WHEN** an authenticated operator requests `GET /api/v1/capabilities`
- **THEN** the daemon returns HTTP 200 with JSON version 1 and a `data.operations` array containing `capabilities.read` and `threads.list`
- **AND** the daemon advertises no future operations or credentials

#### Scenario: Reject other credentials

- **WHEN** either endpoint receives a missing or invalid bearer credential, including a reviewer, peer or parent link token with forwarding headers
- **THEN** it returns HTTP 401 with code `unauthorized` and no resource data
- **AND** no host discovery or forwarding occurs on behalf of the request

### Requirement: Versioned JSON responses

A GET to either v1 endpoint SHALL return `application/json` with integer `version` equal to 1 and exactly one of `data` or `error`. An error SHALL contain a stable string `code` and a human-readable `message`. Error text SHALL exclude request values, credentials, private text and internal diagnostics. Within v1 the server SHALL preserve the meaning and types of required fields. Consumers SHALL tolerate additional response fields and unknown operation names.

#### Scenario: Reject an unsupported filter

- **WHEN** an authenticated caller passes a nonempty query string to either initial endpoint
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

The thread list SHALL use the local catalog and the validated host cache maintained by the daemon. Neither public GET request SHALL initiate remote polls, write the host cache, reconcile membership or mutate durable sessions. Independent background polling and existing operator actions SHALL retain their current behavior.

#### Scenario: An execution host reports a missing session

- **WHEN** a cached thread references a session the local owner has yet to register and an empty imported session awaits reconciliation
- **THEN** a thread list includes the active thread with its reported session address
- **AND** the request neither registers the missing session nor archives the imported one

#### Scenario: Cold start

- **WHEN** a configured descendant has no validated cache entry at request time
- **THEN** the request completes using the known rows without waiting for that descendant
- **AND** a later request includes its eligible threads after a successful background poll

### Requirement: Addressed thread summaries

The daemon SHALL list active threads from the local orb and configured descendants in `data.threads`, ordered by full thread address. It SHALL exclude archived threads and threads in known archived sessions. The initial release SHALL return exactly seven fields per row.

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

- **WHEN** background discovery marks a previously observed branch unavailable after a timeout, invalid panel, or error response including a relay's own HTTP 409
- **THEN** the serving orb returns HTTP 200 with the last validated active rows for that branch marked `online` false and the other known rows intact
- **AND** a subsequent successful poll restores the reported connectivity without duplicating a thread

#### Scenario: No active threads

- **WHEN** all known threads are archived or their owning sessions are archived
- **THEN** the response is HTTP 200 with an empty `data.threads` array

#### Scenario: Ambiguous ownership

- **WHEN** two validated branches in the serving orb's snapshot claim the same execution host
- **THEN** the server returns HTTP 409 with code `ambiguous_host` and no partial list

#### Scenario: Local snapshot failure

- **WHEN** the serving orb encounters another internal error assembling the list
- **THEN** it returns HTTP 500 with code `internal_error` and no partial list or underlying diagnostic

### Requirement: Public metadata only

A thread title SHALL be returned verbatim only when the execution host's public name record matches the current title for the full thread address. Otherwise the server SHALL use `Thread ` followed by the first eight characters of the thread ID or the full ID if shorter. The API SHALL exclude draft bodies, unverified titles, conversation content, request text, credentials, checkout paths, and host discovery internals from both endpoints.

#### Scenario: Park a draft and change its status

- **WHEN** a unique line from an unsent prompt becomes a thread's automatic title and the user subsequently edits and sends the prompt
- **THEN** neither the original marker nor the edited text occurs in public responses before or after sending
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
