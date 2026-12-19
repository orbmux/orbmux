# vim-commands Specification

## Purpose

Let a view edit a multiline buffer using a predictable subset of Vim keys without requiring a terminal or a running Neovim process.

## Requirements

### Requirement: Keep modes and incomplete commands local to the view

A view SHALL start in Normal mode with a cursor on a grapheme or column zero of an empty line. It SHALL keep counts, pending operators, a pending `g` and the Visual anchor local to that view. Escape SHALL clear pending input and return to Normal without triggering any host action. Unrecognized commands SHALL cancel the prefix without editing text.

#### Scenario: Cancel a partial command

- **GIVEN** two views at the start of `one two`
- **WHEN** the first types `2d3` and the second types `w`
- **THEN** only the second cursor moves, to the start of `two`
- **WHEN** the first presses Escape twice and types `l`
- **THEN** the first cursor advances one grapheme and the text stays unchanged

### Requirement: Edit at insertion boundaries

The view SHALL support `i a I A o O` for insertion before or after a character, at the first nonblank or end of line, or on a new line below or above. Insert mode SHALL treat printable keys literally, support Enter, Backspace and forward deletion, and move left on Escape without crossing a line. A paste SHALL be one literal edit, even when it contains commands or line breaks.

#### Scenario: Append a second line

- **GIVEN** `ab` in Normal mode
- **WHEN** the user types `A`, Enter, `dd` and Escape
- **THEN** the text is `ab\ndd` and the Normal cursor is on the last `d`

#### Scenario: Paste into a selection

- **GIVEN** `abc` with `ab` selected
- **WHEN** the user pastes `:q\r\ndd`
- **THEN** the text becomes `:q\nddc` in one revision and the view returns to Normal

### Requirement: Resolve counted motions on grapheme boundaries

The view SHALL support `h j k l`, `w b e`, `0 $`, `gg G` and Enter. Horizontal steps SHALL stay on the line. Vertical steps SHALL preserve the preferred terminal column across short lines. Word motions SHALL distinguish words, punctuation and whitespace. Counts before and after an operator SHALL multiply without overflow or unbounded repetition.

#### Scenario: Move by word and punctuation

- **GIVEN** `foo_bar..baz 45` at the start
- **WHEN** the user types `2w` followed by `e`
- **THEN** the cursor visits the first and last letters of `baz`

#### Scenario: Preserve the display column

- **GIVEN** `a界b\nx\nabcd` with the cursor on `b`
- **WHEN** the user types `jj`
- **THEN** the cursor visits `x` and then `d`

#### Scenario: Select a logical line

- **GIVEN** `a\n  bc\nd` at the start
- **WHEN** the user types `2G`, then `gg`, then Enter
- **THEN** the cursor visits column zero of the second line, `a` and then `b` as Enter seeks the first nonblank

### Requirement: Apply operators to one resolved range

The view SHALL support `x`, delete, change and yank with motions, doubled line operators and characterwise Visual selections entered with `v`. Selection endpoints SHALL be inclusive in either direction. A yank SHALL leave the text and revision unchanged. Capture text and its characterwise or linewise shape privately per buffer. A modifying operator SHALL use a single reversible splice and change SHALL enter Insert mode.

#### Scenario: Multiply operator and motion counts

- **GIVEN** `a b c d e f g` at the start
- **WHEN** the user types `2d3w`
- **THEN** only `g` remains and the buffer advances one revision

#### Scenario: Change a word

- **GIVEN** `one two` at the start
- **WHEN** the user types `cwX` and Escape
- **THEN** the text is `X two` and the cursor is on `X`

#### Scenario: Operate on the final line

- **GIVEN** `first\nlast` on the last line
- **WHEN** the user types `yy` and then `dd`
- **THEN** the yank captures a line containing `last` without modifying the buffer
- **AND** the deletion leaves `first` with no trailing break

#### Scenario: Cancel a blocked line operation

- **GIVEN** `first\nlast` on the last line
- **WHEN** the user types `2dd`
- **THEN** the text, cursor and unnamed register remain unchanged

#### Scenario: Delete a backward selection

- **GIVEN** `a👩‍💻bc` with the cursor on `b`
- **WHEN** the user types `vhd`
- **THEN** the result is `ac` in Normal mode with the cursor on `c`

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
