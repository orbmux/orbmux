## MODIFIED Requirements

### Requirement: Authenticated protocol discovery

The daemon SHALL serve `GET /api/v1/capabilities` and `GET /api/v1/threads` on its existing listener. It SHALL authenticate the local operator or an active integration bearer credential before query handling or resource access. A reviewer, peer or host-link credential SHALL NOT confer public API access. Discovery SHALL list only implemented operations granted to the caller.

#### Scenario: Discover implemented operations

- **WHEN** an authenticated operator requests `GET /api/v1/capabilities`
- **THEN** the daemon returns HTTP 200 with JSON version 1 and a `data.operations` array containing `capabilities.read` and `threads.list`
- **AND** the daemon advertises no future operations or credentials

#### Scenario: Reject other credentials

- **WHEN** either endpoint receives a missing or invalid bearer credential, including a reviewer, peer or parent link token with forwarding headers
- **THEN** it returns HTTP 401 with code `unauthorized` and no resource data
- **AND** no host discovery or forwarding occurs on behalf of the request

#### Scenario: Discovery only

- **WHEN** a caller with only `capabilities.read` asks for capabilities
- **THEN** the only advertised operation is `capabilities.read`
- **AND** its thread list request returns HTTP 403 with code `forbidden` and no resource data

## ADDED Requirements

### Requirement: Local integration credentials

The local CLI SHALL grant, list and revoke named credentials with exactly one explicit scope. It SHALL return a fresh bearer secret only on successful grant and persist only its digest with grant metadata. Existing grants SHALL survive daemon restarts. A completed revocation SHALL prevent access on every subsequent request, even after reissuing the same name.

#### Scenario: Manage an integration

- **WHEN** the operator grants a named credential
- **THEN** the result includes name, scope, preset, operations and token
- **AND** listing omits tokens and digests, and a duplicate name fails without changing existing grants

#### Scenario: Revoke a live token

- **WHEN** the operator revokes an integration and the same client requests either endpoint again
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

A grant SHALL persist its operations at issuance. The default observer, reader, editor and orchestrator presets SHALL currently grant only `capabilities.read` and `threads.list`. Custom grants SHALL require at least one supported operation and always include discovery. No preset SHALL confer implicit approval rights or gain permissions on upgrade.

#### Scenario: Refuse implicit privilege

- **WHEN** a caller presents an integration credential to a private operator, approval or reviewer route
- **THEN** access is denied and no action is taken

#### Scenario: Reject unsupported permissions

- **WHEN** the operator requests an unknown permission, malformed scope or nonexistent workspace
- **THEN** the command fails without issuing a credential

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
