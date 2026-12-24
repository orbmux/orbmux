# plugin-buffers Specification

## Purpose

Let a plugin open a named scratchpad with local Vim mappings and keep the user's edits safe across panes and plugin reloads.

## Requirements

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

### Requirement: Shared edits and separate views

Each open view SHALL use the native Rust editor and viewport for its document, with independent cursor, selection, mode and scroll. A read-only view MAY opt into a selectable layout that uses the drawing area while retaining the document for recovery. Edits and undo SHALL update other views of that document. Positions before a change stay fixed, later positions move with the text, and positions in replaced text move to the replacement end, respecting grapheme boundaries and mode.

#### Scenario: Edit in a second pane

- **WHEN** two panes show one document and an edit inserts a line before the other pane's selection
- **THEN** the selection follows its original text and the two panes keep independent modes
- **AND** undo in either pane updates both views

#### Scenario: Detach a selectable layout

- **WHEN** a plugin reloads with a selectable view open
- **THEN** the native viewport shows the original document without executing the old mappings

### Requirement: Local mappings and safe input

The client SHALL dispatch a mapped key only in idle Normal mode of its owning buffer. A mapping may return a replacement for the current line as one undoable edit. Input, paste and callback failures SHALL stay isolated from the underlying reader. The client SHALL reject stale actions and keep prefix navigation available.

#### Scenario: Type the mapped key

- **WHEN** the same character is typed in Insert mode or pasted
- **THEN** the editor inserts literal text without invoking the mapping

#### Scenario: Reject an invalid result

- **WHEN** a callback fails, returns invalid data or replies to a stale document revision or view
- **THEN** the result cannot change text or navigate the underlying reader

### Requirement: Reload and recovery

Closing a view SHALL hide its document. Reload SHALL invalidate old handles and local mappings while retaining edits. The client SHALL allow users to recover notes independently of the plugin and explicitly discard a closed document.

#### Scenario: Broken or removed plugin

- **WHEN** the plugin becomes unavailable after reload
- **THEN** the user can reopen the notes through `:Plug buffers` without executing the old callbacks
- **AND** a later working version of the same plugin can reopen its named notes

#### Scenario: Explicit discard

- **WHEN** the user confirms discard of a closed buffer
- **THEN** reopening its name creates a fresh document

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
