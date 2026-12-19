# prompt-editor Specification

## Purpose

Let users revise a private prompt, reply or answer with Vim commands in its own terminal pane and return to the composer for review.

## Requirements

### Requirement: Review before submission
The client SHALL offer F3 in a new prompt and an active reply or answer. F3 SHALL open the same draft in Normal mode on the last grapheme of the final line, or at column zero on an empty final line. F3 in any editor mode SHALL return to ordinary composition without sending. Only ordinary composition may submit.

#### Scenario: Edit and review a new prompt
- **WHEN** a user opens a prompt with F3, presses Enter in Normal, types in Insert, presses Enter and returns with F3
- **THEN** Normal Enter only moves, Insert Enter adds a newline and the edited draft is ready to review with zero launches

#### Scenario: Answer a particular question
- **WHEN** another question arrives while a user edits an answer and the user returns with F3 and submits
- **THEN** ordinary validation and delivery apply once to the question originally being answered

### Requirement: Editor input isolation
The editor SHALL consume editor input before ordinary composer, reader or plugin key actions. Escape SHALL cancel pending input or leave Insert or Visual, and idle Normal Escape SHALL stay in the editor. Bracketed paste SHALL form one literal edit. F2 and Ctrl+G SHALL retain their ordinary behavior after returning. F5 SHALL leave editing and use the existing park flow.

#### Scenario: Edit while an agent runs
- **WHEN** a user presses Escape twice, Enter, F2 and Ctrl+G inside the editor
- **THEN** the editor stays open and no interrupt, send, acceptance, picker or external edit occurs

#### Scenario: Paste and undo
- **WHEN** a user pastes several lines including command-like text and undoes the paste
- **THEN** the previous draft is restored and no command runs

#### Scenario: Park from the editor
- **WHEN** a user presses F5 while editing
- **THEN** the composer parks the edited text with its usual validation and any required host selection

### Requirement: Draft continuity
The client SHALL keep one authoritative draft per composer, preserve editor history across visits to unchanged text and start fresh after ordinary or external changes. An unsuccessful external edit SHALL preserve the draft. A tmux handoff SHALL retain unsent text and may resume in ordinary composition.

#### Scenario: Replace text outside the editor
- **WHEN** the user returns with F3, changes the text by typing or saving with Ctrl+G and opens F3 again
- **THEN** undo cannot restore text from before the outside edit

#### Scenario: Revisit unchanged text
- **WHEN** the user returns with F3 and opens the same draft again without changing it
- **THEN** the previous native edit can still be undone

### Requirement: Pane-local display and navigation
The client SHALL render visible rows within the invoking pane, wrap by terminal cells, display the selection safely and keep the caret visible. It SHALL show the mode and F3 hint where space permits. Prefix navigation, pane switching, zoom and resize SHALL preserve text, mode, selection, cursor and history.

#### Scenario: Narrow the pane and switch focus
- **WHEN** a user selects multiline Unicode text, resizes the terminal, switches panes and zooms back
- **THEN** the selection and caret still address the same text and the viewport fits the new dimensions

#### Scenario: Display a literal control sequence
- **WHEN** pasted text includes terminal control characters
- **THEN** rendering cannot execute those controls or add styling bytes to the draft
