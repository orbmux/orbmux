# plugin-regions Specification

## Purpose

Let Lua plugins define how users select rows and multiline cards in read-only views. Orbmux renders the layout, tracks selection per view and protects the underlying draft.

## Requirements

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

### Requirement: Live thread regions

Read-only views MAY opt into the pane’s visible active threads. Drawing and movement SHALL receive separate copies of the same picker metadata with private titles protected. Rust SHALL resolve one-based indices against the original snapshot, preserve selection by full host and thread ID, and reject invalid or duplicate bindings. Fixtures SHALL report resolved IDs and indices without opening a reader.

#### Scenario: Two hosts use the same local ID

- **WHEN** a plugin binds two regions to different hosts' review threads and the order or labels change without a change in status totals
- **THEN** the view redraws and selection follows the same host and thread
- **AND** changing the Lua copy cannot redirect a binding

#### Scenario: Selected thread disappears

- **WHEN** a selected thread leaves the visible set
- **THEN** selection clears and Enter cannot activate another card

### Requirement: Verified activation and reader return

Enter SHALL open only the current, bound, visible and online selection. The client SHALL discard stale activation after selection, snapshot, scope, dimensions, focus or lifecycle changes. Opening SHALL neither submit work nor answer a request. Backspace in reader navigation mode SHALL restore the same view and its selection and scroll where possible. Closing the view SHALL preserve the origin, including its private draft and placement.

#### Scenario: Navigation from a parked reply

- **WHEN** a user opens a waiting thread from a live view above a parked reply and presses Backspace in reader navigation mode
- **THEN** the same view resumes with the waiting card selected if still present
- **AND** closing the view returns to the parked reply without answering the request

#### Scenario: A target goes offline or the user moves away

- **WHEN** the selected host disconnects or the view loses focus while activation is pending
- **THEN** no reader opens and the pending input is never replayed
- **AND** the user can still move or close the view

### Requirement: View-local filtering

Live region views MAY opt into a client-edited filter. Each view SHALL own its query, selection and scroll. Lua SHALL receive the committed query and determine matches and order using the original snapshot. A changed filter MAY select its first result. Other refreshes SHALL preserve stable selection where possible.

#### Scenario: Edit and cancel

- **WHEN** a user types or pastes into the filter then presses Esc
- **THEN** the committed query, selection and scroll survive
- **AND** no movement mapping, reader action or draft edit runs

#### Scenario: Apply and open

- **WHEN** the user applies a new query with Enter
- **THEN** the view redraws with the new query without opening a thread
- **AND** subsequent movement and reader return retain the query in this view alone

### Requirement: Consent for conversation excerpts

A separate explicit grant SHALL cover only one loaded plugin instance in one client, including personal scripts. Explain the scope and ability to remember text before confirmation. Only picker and live view callbacks for a granted instance MAY receive optional excerpts of visible online threads in the invoking pane. Ordinary metadata search SHALL remain available without permission. Diagnostics SHALL protect private inputs.

#### Scenario: Deny or revoke access

- **WHEN** a user declines, reloads or restarts
- **THEN** no grant survives for the resulting instance
- **WHEN** the user revokes access
- **THEN** the client immediately clears that instance's preview displays and discards pending work, and the worker unloads the instance

#### Scenario: Change workspace or connection

- **WHEN** a thread leaves the visible online set or a pending response belongs to a previous view
- **THEN** its excerpts cannot enter the new snapshot

### Requirement: Bounded conversation sources

Each excerpt SHALL be the plain-text tail of at most 256 Unicode code points clipped at a grapheme boundary. Only a user prompt that started a turn and an ordinary agent message from a completed turn are eligible. Omit ambiguous content. Never include drafts, queued work, peer or scheduled inputs, provider commands, tools, questions, answers, approvals, submitted results or reasoning.

#### Scenario: A draft and a submitted prompt differ

- **WHEN** only the edited prompt has started a turn
- **THEN** only the submitted version can appear in the user excerpt
- **AND** no composer text or keystrokes are visible to the plugin
