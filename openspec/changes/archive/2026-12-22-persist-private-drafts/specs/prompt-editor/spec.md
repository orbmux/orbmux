## MODIFIED Requirements

### Requirement: Draft continuity

The client SHALL share a draft for the same target across its views with independent carets and scrolling. It SHALL preserve draft text, original destination and last active caret across thread changes, tmux handoff, client exit, daemon restart and reboot. An unsuccessful external edit SHALL preserve the draft.

#### Scenario: Failed external edit

- **WHEN** an editor changes the temporary file but exits unsuccessfully
- **THEN** the original draft remains available for another edit

#### Scenario: Edit in two tabs

- **WHEN** two windows show the same reply and one inserts a line before the other's cursor
- **THEN** both show the edit with independent positions and an undo from either updates both

#### Scenario: Cold recovery

- **WHEN** the user writes a multiline reply, changes threads, stops the client and daemon and starts new processes with only the saved local state
- **THEN** the original text and caret are recoverable on the original thread without any submission
- **AND** an answer for a resolved request stays recoverable separately from a new question

#### Scenario: Recover an uncreated prompt

- **WHEN** a user leaves a new prompt with Esc before any thread exists and restarts the client
- **THEN** a private recovery list offers the text with its intended session and provider
- **AND** opening it for review creates no thread and sends nothing

## ADDED Requirements

### Requirement: Close or discard a draft

Exiting the composer with Esc SHALL leave the draft saved and detach only that view. A separate discard command SHALL require confirmation against the current revision and remove the selected draft from all its views, undo history and local recovery. Old callbacks and saves SHALL NOT resurrect it.

#### Scenario: Exit one of two views

- **WHEN** the user exits one composer with Esc and returns later
- **THEN** the second view remains editable and reopening the first shows the current shared text

#### Scenario: Discard from a second window

- **WHEN** the user confirms discard and a save for the old revision arrives afterward
- **THEN** the draft and undo history are gone in every view and remain absent after restart
- **AND** unrelated prompts and explicitly parked daemon records remain intact

#### Scenario: Edit during confirmation

- **WHEN** another view edits the same draft before the user confirms discard
- **THEN** the stale confirmation is rejected and the newer revision remains available

### Requirement: Local autosave and conflicts

Autosave SHALL keep unsent content private and separate from parking, external drafts, queueing and sending. The host SHALL detect revision conflicts and preserve newer edits when a submission completes.

#### Scenario: Independent clients edit concurrently

- **WHEN** two clients write different replies from the same saved revision
- **THEN** both versions remain available for explicit resolution and neither is sent automatically

#### Scenario: Acknowledge an earlier revision

- **WHEN** a send is acknowledged after a newer edit
- **THEN** only the sent revision is consumed and the newer text remains recoverable

#### Scenario: An operation is uncertain

- **WHEN** a connection drops during submission and the client restarts
- **THEN** the client retains the uncertain draft without replaying it or selecting a different destination
