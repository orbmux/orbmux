# plugin-canvas Specification

## Purpose

Let a plugin draw a custom terminal interface around its own editable document without controlling the terminal.

## Requirements

### Requirement: Transient drawing

A plugin SHALL be able to supply a render callback when opening a buffer. Each render SHALL receive a fresh, scoped canvas with its width and height in cells and a separate snapshot of online status counts for this pane. The callback SHALL be unable to navigate, submit work or obtain private draft text. The client SHALL retain the existing view for plugins that omit the renderer.

#### Scenario: Draw notes with a live header

- **WHEN** a plugin places a title and an editor using the canvas
- **THEN** the title appears at the requested cells and edits affect only the document
- **AND** ordinary input, selection, undo, paste and local mappings continue working

#### Scenario: Expired canvas

- **WHEN** a plugin tries to draw with a canvas from a previous callback
- **THEN** the operation fails without changing the displayed document

### Requirement: Cell layout and highlights

The client SHALL resolve named highlights from the terminal theme, sanitize control characters and clip drawings to the available cells. Later text replaces earlier text without leaving half a wide grapheme. The native buffer rectangle SHALL take priority over drawing and keep the caret in view. Orbmux SHALL retain the mode line when space permits.

#### Scenario: Overlapping a wide glyph

- **WHEN** a later drawing or the editor covers only part of a wide glyph
- **THEN** no part of the obscured glyph remains and neighboring text keeps its column

#### Scenario: Narrow view

- **WHEN** the editor has just one available cell or the pane shrinks
- **THEN** the cursor stays inside the pane and drawing cannot spill into a neighboring pane

### Requirement: Rendering lifecycle

The client SHALL coalesce background renders and discard stale results after size or count changes, reload, workspace switch or view closure. A render SHALL be bounded by the plugin runtime and drawing limits. Errors SHALL leave the buffer usable and be discoverable through plugin diagnostics.

#### Scenario: Delayed response

- **WHEN** the pane resizes while a render is pending
- **THEN** the old reply cannot draw over the new layout or consume pending input
- **AND** the latest dimensions are requested without queuing intermediate renders

#### Scenario: Failed drawing

- **WHEN** a callback raises an error, attempts navigation, exceeds a limit or omits a visible editor region
- **THEN** the client falls back to native editing with an error indication
- **AND** closing the view or reloading keeps the user's notes recoverable

### Requirement: Offline authoring

Authors SHALL be able to inspect canvas dimensions, the editor rectangle, clipped text and highlight names with the existing offline fixture runner.

#### Scenario: Test a canvas command

- **WHEN** a fixture provides pane dimensions and visible threads
- **THEN** the command reports the drawing in plain JSON without opening a terminal or starting an agent
- **AND** the existing plain buffer report stays compatible
