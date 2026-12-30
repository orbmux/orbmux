# prompt-editor Specification

## Purpose

Let users revise private prompts, replies and answers in their preferred external editor and review the result before sending.

## Requirements

### Requirement: Review before submission

The composer SHALL offer Ctrl+G to open the current draft in the external editor. Saving and closing the editor SHALL return the edited draft to the composer without sending or parking it. F3 SHALL remain unbound. The bundled composer SHALL omit Vim mode hints. A custom composer MAY opt into native Vim editing.

#### Scenario: Edit and review a new prompt

- **WHEN** a user types a prompt, opens it with Ctrl+G, adds a second line and saves and closes the editor
- **THEN** the composer shows both lines for review and no thread has started

#### Scenario: Continue typing after F3

- **WHEN** a user presses F3 while composing a prompt, reply or answer with the standard input behavior and types more text
- **THEN** the text is appended to the same draft and Ctrl+G remains available

#### Scenario: Answer a particular question

- **WHEN** another question arrives while a user edits an answer with Ctrl+G and the user returns and submits
- **THEN** ordinary validation and delivery apply once to the question originally being answered

### Requirement: Editor input isolation
The client SHALL give the external editor control of the terminal during an edit. Bracketed paste in the composer SHALL insert literal text. F2 and F5 SHALL retain their ordinary composer behavior on return.

#### Scenario: Paste and park a prompt
- **WHEN** a user pastes several lines including command-like text in a new prompt and presses F5
- **THEN** the composer parks the text with its usual validation and any required host selection, without running a command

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

### Requirement: Pane-local display and navigation
The client SHALL wrap the draft by terminal cells and keep the caret visible in the invoking pane. Pane switching, zoom and resize SHALL preserve unsent text.

#### Scenario: Narrow the pane and switch focus
- **WHEN** a user saves a multiline Unicode draft, resizes the terminal, switches panes and zooms back
- **THEN** the composer shows the same draft and typing continues at its end

#### Scenario: Display a literal control sequence
- **WHEN** pasted text includes terminal control characters
- **THEN** rendering cannot execute those controls or add styling bytes to the draft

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

### Requirement: Independent composer presentation

The default Lua composer and any selected replacement SHALL be able to place a private native editor and invoke standard user controls with the same public APIs. Presentation alone SHALL confer no draft access. Replacing all three interfaces SHALL leave no bundled role running.

#### Scenario: Compose without a text grant

- **WHEN** an ungranted custom composer displays a shared draft, the user edits with Ctrl+G and exits the composer with Esc
- **THEN** the edited text remains recoverable for the user and is absent from callbacks
- **AND** no prompt was sent or parked

#### Scenario: Use entirely custom roles

- **WHEN** the user disables every bundled interface, chooses a host and agent provider, writes a new prompt and explicitly submits it once
- **THEN** one turn starts on the confirmed host and no bundled interface is initialized

#### Scenario: Replace only the composer

- **WHEN** the user opts into Vim editing in a replacement composer and then reloads the standard one
- **THEN** the same draft remains available with standard input and unchanged external editing
