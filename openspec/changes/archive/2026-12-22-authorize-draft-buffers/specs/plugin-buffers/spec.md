## MODIFIED Requirements

### Requirement: Named documents and private drafts

The client SHALL scope each ordinary document to one plugin identity, one name and one client lifetime. Initial text SHALL apply only at creation. Only a command or key callback may request a view with `orb.view.open`. Lua SHALL NOT access another plugin's documents or private draft keystrokes, registers or history. Private draft content SHALL be inaccessible without an explicit scoped grant through the separate draft API.

#### Scenario: Open and reopen notes

- **WHEN** a plugin calls `orb.buf.get_or_create` and `orb.view.open`, the user edits the notes, closes the view and invokes the command again
- **THEN** the same text and undo history are available in the invoking pane
- **AND** the underlying conversation and its parked draft are intact

#### Scenario: Reuse a name

- **WHEN** another plugin, a replacement source or another client opens the same name
- **THEN** it gets its own document

#### Scenario: Attempt access by role

- **WHEN** an approved composer without a draft grant displays the native editor and attempts to read it
- **THEN** the user can edit in the host and the Lua read is denied

## ADDED Requirements

### Requirement: Scoped draft operations

The client SHALL authorize read, edit and submit separately by loaded instance and target. It SHALL check scope, revision and invocation context at use time and invalidate pending work on revocation.

#### Scenario: Format a selection

- **WHEN** a trusted plugin with read and edit access replaces the selected range and attempts to submit
- **THEN** the change is reversible in one undo step and submission is denied

#### Scenario: Revoke during a callback

- **WHEN** the user revokes access, changes scope or replaces the plugin before a response arrives
- **THEN** the old response cannot read, change or send a draft
- **AND** diagnostics and other plugins receive no private content

#### Scenario: Bounded send authority

- **WHEN** a user invokes an authorized ordinary send followed by an event or an attempted approval
- **THEN** only the foreground send for the original target and revision can proceed
- **AND** the event and attempted approval do not act on the pending request
