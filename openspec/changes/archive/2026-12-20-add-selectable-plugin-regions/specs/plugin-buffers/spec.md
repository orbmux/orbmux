## MODIFIED Requirements

### Requirement: Shared edits and separate views

Each open view SHALL use the native Rust editor and viewport for its document, with independent cursor, selection, mode and scroll. A read-only view MAY opt into a selectable layout that uses the drawing area while retaining the document for recovery. Edits and undo SHALL update other views of that document. Positions before a change stay fixed, later positions move with the text, and positions in replaced text move to the replacement end, respecting grapheme boundaries and mode.

#### Scenario: Edit in a second pane

- **WHEN** two panes show one document and an edit inserts a line before the other pane's selection
- **THEN** the selection follows its original text and the two panes keep independent modes
- **AND** undo in either pane updates both views

#### Scenario: Detach a selectable layout

- **WHEN** a plugin reloads with a selectable view open
- **THEN** the native viewport shows the original document without executing the old mappings
