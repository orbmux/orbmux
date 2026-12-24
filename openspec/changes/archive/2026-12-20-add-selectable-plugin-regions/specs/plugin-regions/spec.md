## ADDED Requirements

### Requirement: Selectable layouts

A read-only plugin buffer SHALL support an opt-in view containing ordered, uniquely identified rectangular regions and plain text in logical terminal cells. The plugin SHALL be able to draw headings and mark one-line or multiline items. Rust SHALL validate bounded input and apply theme highlights and grapheme-safe clipping. The client SHALL preserve plain buffers, editable mappings and existing canvas views.

#### Scenario: Enter a board

- **WHEN** a plugin draws headings and two multiline cards
- **THEN** the first declared card is selected and the heading is ordinary drawing
- **AND** an empty layout has no selection

#### Scenario: Bad layout

- **WHEN** a plugin submits duplicate IDs, overlapping regions, invalid coordinates or excessive content
- **THEN** the client rejects that layout and reports the failure through plugin diagnostics
- **AND** the user can still close the view or recover its underlying document

### Requirement: Plugin-defined movement

Local mappings in a focused region view SHALL receive a copy of the current selection and layout. Lua SHALL be able to choose a destination by ID. The client SHALL reject unknown destinations, preserve read-only text, keep prefix navigation, commands and close available, and isolate paste and unmapped keys from the underlying reader. Callbacks SHALL NOT navigate out of the view, edit a document or access drafts.

#### Scenario: Change columns

- **WHEN** the plugin maps a key from the third card in one column to the second card in another
- **THEN** the second card becomes selected and scrolls into view without changing either card
- **AND** other views keep independent selections

#### Scenario: Invalid movement

- **WHEN** a mapping fails, times out or returns an unknown destination
- **THEN** the current selection remains usable and the error is available in Plug health

### Requirement: Selection lifetime

Selection SHALL follow the region ID through reflow and reordering. When the selected region disappears the client SHALL clear selection until another is explicitly selected. Late replies SHALL NOT affect a resized, replaced, closed, reloaded or unrelated view. Placement and private drafts SHALL remain under client control.

#### Scenario: Resize while navigating

- **WHEN** the plugin changes from columns to rows on resize
- **THEN** the same selected ID remains in view if still present and obsolete layouts cannot overwrite it

#### Scenario: Reload from a split

- **WHEN** a user reloads the plugin or dismisses its view
- **THEN** old callbacks cannot change the active view and closing restores the originating pane with its draft intact

### Requirement: Offline authoring

The fixture runner SHALL expose the initial selected ID, region bounds, drawings and mapping descriptions without executing mappings or connecting to a daemon.

#### Scenario: Inspect a local script

- **WHEN** an author tests a command with synthetic dimensions
- **THEN** the report shows the validated layout and existing plain buffer reports remain compatible
