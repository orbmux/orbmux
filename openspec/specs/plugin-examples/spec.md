# plugin-examples Specification

## Purpose

Give authors working Lua examples of an editable document and a live read-only terminal view that they can test with the public tools.

## Requirements

### Requirement: Read-only agent board

The shipped board SHALL use the public buffer and canvas APIs to display live status counts for visible online threads. It SHALL distinguish waiting, working, review and failure states through text and adapt to the available cells.

#### Scenario: Resize and update the board

- **WHEN** the board is open at 50 columns and the client expands to 120 columns or the online counts change
- **THEN** the board redraws with the current totals and a layout that fits the new width
- **AND** attempted edits and paste cannot change the board or answer a request

#### Scenario: Inspect the fixture

- **WHEN** an author runs the board against the sample pane without a daemon
- **THEN** the report shows a read-only buffer and canvas drawing with two working threads and one waiting thread
- **AND** the offline builder contributes nothing to the counts

### Requirement: Repeatable author workflow

The guide, LuaLS annotations and offline help SHALL describe the same shipped examples and the limits of the callbacks. A user SHALL be able to try the unchanged Scratch script in two placements alongside the board.

#### Scenario: Protect an unsent reply

- **WHEN** a user parks a reply, edits Scratch, changes its placement, and switches panes with a remapped prefix in tmux
- **THEN** Scratch retains its text and undo history, the board stays read-only and returning to the reply leaves it unsent

#### Scenario: Work offline

- **WHEN** a user opens the board help topic in a clean client and requests its example
- **THEN** the client displays the shipped Lua source without loading user scripts

### Requirement: Interactive Kanban example

The checkout SHALL include a read-only Kanban plugin using only public Lua APIs. The plugin SHALL group visible threads into selectable two-line cards, preserve host and thread identity and let the user filter by metadata and optionally granted excerpts. It SHALL leave placement, activation, rendering and lifecycle to the client.

#### Scenario: Move between groups

- **WHEN** the user presses j or k
- **THEN** selection stays within the group
- **WHEN** the user presses h or l at 50 or 120 columns
- **THEN** selection moves to the same ordinal in the next nonempty group in that direction or its last card if shorter, stopping at an outer edge
- **AND** movement never changes thread state

#### Scenario: Search and return

- **WHEN** the user applies a filter and opens a waiting thread from the board
- **THEN** Backspace in reader navigation mode restores the filtered selection when still present
- **AND** closing the board leaves the original draft and pending request intact

### Requirement: Kanban author trial

The guide, fixture and offline help SHALL describe the shipped Lua source and enable an author to change horizontal movement in Lua alone.

#### Scenario: Reproduce a layout and change movement

- **WHEN** an author tests the example offline at 50 and 120 columns
- **THEN** the report shows stacked groups and side-by-side groups respectively with the same bound targets
- **AND** the guide describes how to change the destination, reload and verify the edit using the existing client

### Requirement: Independent role examples

The checkout SHALL include runnable Lua providers for all three roles, a separate user configuration, public API documentation, offline help and synthetic fixtures. A fresh profile SHALL reproduce both selective and complete replacement through Plug.

#### Scenario: Install from the guide

- **WHEN** a user starts from an empty profile and follows the published steps with local examples
- **THEN** the dashboard alone can be replaced first and all three bundled roles can then be disabled
- **AND** the example works without private APIs, editing Rust or inheriting another profile's approvals

#### Scenario: Repeat the operator workflow

- **WHEN** a waiting remote thread appears during a tmux visit, the user returns, opens it, edits through Ctrl+G and exits with Esc
- **THEN** the selected provider opens the correct thread and the reply survives restart unsent
- **AND** the user can discard it explicitly and return to the exact tmux pane

#### Scenario: Recover without a data leak

- **WHEN** a role fails to reload or loses its grant during the exercise
- **THEN** a usable recovery path is available and the private marker appears in no unauthorized payload or diagnostics
