# plugin-development Specification

## Purpose

Save in any editor and see one safe refresh or an actionable error.

## Requirements

### Requirement: Watch approved local sources

The client SHALL support opt-in editor-independent watching of an approved local plugin and apply only the newest complete edit through the reviewed reload path.

#### Scenario: Save by rename

- **WHEN** a developer saves a module through a temporary file and atomic rename
- **THEN** one stable change refreshes the board without losing its selected thread
- **AND** an edit during staging cannot let older source win

#### Scenario: Repair a bad edit

- **WHEN** a syntax error is saved and then corrected
- **THEN** the prior eligible view remains available with a safe file and line diagnostic
- **AND** one further save applies the fix without reattaching

#### Scenario: Stop watching

- **WHEN** development mode is turned off or the approved directory is retargeted
- **THEN** further saves cannot trigger execution in that client
- **AND** another client’s preference and the ordinary no-watch default stay intact
