# Plugin examples

## Purpose

Give authors working Lua examples of an editable document and a live read-only terminal view that they can test with the public tools.

## ADDED Requirements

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
