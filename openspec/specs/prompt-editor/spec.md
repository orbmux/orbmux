# prompt-editor Specification

## Purpose

Let users revise private prompts, replies and answers in their preferred external editor and review the result before sending.

## Requirements

### Requirement: Review before submission
The composer SHALL offer Ctrl+G to open the current draft in the external editor. Saving and closing the editor SHALL return the edited draft to the composer without sending or parking it. The composer SHALL leave F3 unbound and omit Vim mode hints.

#### Scenario: Edit and review a new prompt
- **WHEN** a user types a prompt, opens it with Ctrl+G, adds a second line and saves and closes the editor
- **THEN** the composer shows both lines for review and no thread has started

#### Scenario: Continue typing after F3
- **WHEN** a user presses F3 while composing a prompt, reply or answer and types more text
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
The client SHALL keep one draft per composer. An unsuccessful external edit SHALL preserve the draft. A tmux handoff SHALL retain unsent text.

#### Scenario: Failed external edit
- **WHEN** an editor changes the temporary file but exits unsuccessfully
- **THEN** the original draft remains available for another edit

### Requirement: Pane-local display and navigation
The client SHALL wrap the draft by terminal cells and keep the caret visible in the invoking pane. Pane switching, zoom and resize SHALL preserve unsent text.

#### Scenario: Narrow the pane and switch focus
- **WHEN** a user saves a multiline Unicode draft, resizes the terminal, switches panes and zooms back
- **THEN** the composer shows the same draft and typing continues at its end

#### Scenario: Display a literal control sequence
- **WHEN** pasted text includes terminal control characters
- **THEN** rendering cannot execute those controls or add styling bytes to the draft
