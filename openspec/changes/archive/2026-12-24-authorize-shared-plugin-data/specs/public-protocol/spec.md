## ADDED Requirements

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

## MODIFIED Requirements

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
