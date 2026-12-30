# text-buffer Specification

## Purpose

Provide consistent multiline editing for agent prompts and plugin-owned text across terminals with different sizes.

## Requirements

### Requirement: Preserve logical lines and graphemes

A document SHALL expose at least one logical line and preserve spaces, tabs, empty lines and a final line break. Positions SHALL use zero-based lines and boundaries between extended grapheme clusters, including the boundary after the last cluster.

#### Scenario: Empty text and trailing breaks

- **WHEN** a caller creates an empty document
- **THEN** the only valid position is (0, 0)
- **WHEN** the caller inserts `a \t\n\n` there
- **THEN** the document contains three lines, the first ending with a space and a tab, and the caret is at (2, 0)

#### Scenario: Step across an emoji sequence

- **GIVEN** `a👩‍💻b` with the caret after `a`
- **WHEN** the caller moves right once
- **THEN** the caret is immediately before `b` at (0, 2)
- **AND** moving left once returns it to (0, 1)

#### Scenario: Preserve an existing CRLF as a single line break

- **GIVEN** a document containing `a\r\nb` with the caret at (0, 1)
- **WHEN** the caller moves right once
- **THEN** the caret reaches (1, 0) without stopping between CR and LF
- **WHEN** the caller presses Backspace and reverses the edit
- **THEN** the text changes to `ab` and returns to `a\r\nb` byte for byte

### Requirement: Apply edits atomically

Insertion, line breaks, bracketed paste, Backspace, forward deletion and replacement SHALL each be one atomic edit. A replacement includes its start and excludes its end. Paste SHALL treat input as literal text and convert CRLF and bare CR to LF. The resulting caret SHALL be at the first valid boundary at or after the end of the inserted text.

#### Scenario: Paste and remove an accented letter

- **GIVEN** `ab` with the caret between the letters
- **WHEN** the caller pastes `界\r\ne\u{301}` with a combining acute accent
- **THEN** the text is `a界\ne\u{301}b` and the caret is at (1, 1)
- **WHEN** the caller presses Backspace once
- **THEN** the text is `a界\nb` and the caret is at (1, 0)
- **WHEN** the caller presses Backspace again
- **THEN** the text is `a界b` and the caret is at (0, 2)

#### Scenario: Delete across a line boundary

- **GIVEN** `ab\ncd` with the caret at (0, 2)
- **WHEN** the caller deletes forward
- **THEN** the text is `abcd` with the caret at (0, 2)

#### Scenario: Replace multiple lines with command-like input

- **GIVEN** `one\ntwo\nthree`
- **WHEN** a paste replaces the range from (0, 1) to (2, 2) with `:q\rX`
- **THEN** the text is `o:q\nXree` with the caret at (1, 1)
- **AND** no command is executed

### Requirement: Keep a preferred display column

Horizontal movement SHALL step by grapheme and cross a line break in one step. Vertical movement SHALL use logical lines and preserve the preferred terminal column across short lines. When the target column falls inside a wide glyph or tab, choose the preceding boundary. A tab occupies four cells. Moving beyond the document SHALL stop at the edge.

#### Scenario: Restore a column after a short line

- **GIVEN** `a界b\nx\nabcd` with the caret after `界` in display column 3
- **WHEN** the caller moves down twice
- **THEN** the first move reaches (1, 1) and the second reaches (2, 3)

#### Scenario: Land before a tab or wide glyph

- **GIVEN** `ab\n\tX\na界b` with the caret at (0, 2)
- **WHEN** the caller moves down twice
- **THEN** the first move reaches (1, 0) and the second reaches (2, 1)

### Requirement: Reverse changes without losing text

Every text change SHALL advance the document revision exactly once and return a record that can reverse that change on the same document in reverse edit order. Reversal SHALL restore the original UTF-8 bytes and caret while advancing the revision. Invalid or reversed ranges SHALL fail without mutation. No-op edits and caret motion SHALL leave the revision unchanged.

#### Scenario: Reverse an edit that joins a grapheme

- **GIVEN** `eb` with the caret at (0, 1)
- **WHEN** the caller inserts a combining acute accent and reverses the edit
- **THEN** the result is the original `eb` with the caret at (0, 1)
- **AND** the revision has advanced twice

#### Scenario: Reject invalid edits and ignore empty changes

- **GIVEN** `abc` with the caret at (0, 0)
- **WHEN** the caller tries a reversed range or a position beyond the end of the line
- **THEN** each attempt returns an error and leaves text, caret and revision unchanged
- **WHEN** the caller presses Backspace at the start or replaces a span with identical text
- **THEN** the state remains unchanged and no reversal record is produced

#### Scenario: Protect other documents and intervening edits

- **GIVEN** two independent buffers with identical text
- **WHEN** a caller applies the first buffer's reversal record to the second buffer or tries to reverse an older edit before a newer one
- **THEN** the operation fails and both documents retain their text, caret and revision
