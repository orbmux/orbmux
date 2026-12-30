# Native Vim commands

## ADDED Requirements

### Requirement: Group edits into buffer-local undo steps

Each buffer SHALL own a bounded history shared by its views. A continuous Insert session, including its initiating change or open-line command, SHALL form one step. A standalone modifying operator, a put and a bracketed paste SHALL each form a separate step. A paste during Insert SHALL separate the surrounding typed runs. Edits from distinct views SHALL never merge.

#### Scenario: Undo a change and replacement together

- **GIVEN** `one two` at the start
- **WHEN** the user types `cwthree`, Escape and `u`
- **THEN** the text returns to `one two` and the Normal cursor is on the original `o`

#### Scenario: Separate paste from typing

- **GIVEN** an empty buffer in Insert mode
- **WHEN** the user types `a`, pastes `界\r\nb`, types `c` and presses Escape
- **THEN** three successive undos yield `a界\nb`, `a` and the empty buffer

#### Scenario: Share history between views

- **GIVEN** two views of one buffer and a third view of another buffer
- **WHEN** the first two views make interleaved insertions and one requests undo
- **THEN** only the latest uninterrupted edit in the shared buffer is undone
- **AND** the other buffer retains its own text and history

### Requirement: Undo and redo exact edits

In Normal mode `u` SHALL undo and Ctrl+R SHALL redo, with optional counts limited to available steps. Undo SHALL restore the pre-command cursor and redo SHALL restore the completed edit cursor, clamped to valid Normal positions. Replay SHALL preserve exact UTF-8 bytes and the current unnamed register. A fresh edit SHALL invalidate redo. Motion, yank, cancellation and empty history commands SHALL leave the history intact.

#### Scenario: Restore joined graphemes

- **GIVEN** two adjacent emoji `👩💻` with the cursor on the first
- **WHEN** the user appends a zero-width joiner, leaves Insert, undoes and redoes
- **THEN** undo restores the two original emoji and redo recreates `👩‍💻` as one grapheme

#### Scenario: Retain redo until the next edit

- **GIVEN** a user deletes a character and undoes the deletion
- **WHEN** the user yanks a line and presses Ctrl+R
- **THEN** the deletion is redone and the yanked line remains in the register
- **WHEN** the user undoes again and edits the text
- **THEN** Ctrl+R leaves the new text unchanged

### Requirement: Put captured text by shape

In Normal mode `p` and `P` SHALL put characterwise text after and before the cursor respectively, and linewise text below and above the current line. A count SHALL repeat the payload in a single edit. An empty register or unsafe expansion SHALL leave text and history unchanged. In characterwise Visual mode both commands SHALL replace the selection. Lowercase `p` SHALL capture the replaced text and uppercase `P` SHALL preserve the source register.

#### Scenario: Repeat characterwise text

- **GIVEN** `abcd` on `b` with characterwise `XY` captured
- **WHEN** the user types `2p`
- **THEN** the text becomes `abXYXYcd` with the cursor on the last inserted `Y`
- **AND** one undo restores `abcd`

#### Scenario: Put a complete line

- **GIVEN** `one\ntwo` on the final line
- **WHEN** the user types `yyp`
- **THEN** the text becomes `one\ntwo\ntwo` and the cursor is on the first nonblank of the new line

#### Scenario: Replace a selection

- **GIVEN** `bc` selected in `abcd` and characterwise `XY` captured
- **WHEN** the user types `P`
- **THEN** the text becomes `aXYd` and the register still contains `XY`
