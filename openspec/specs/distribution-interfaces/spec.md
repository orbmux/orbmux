# distribution-interfaces Specification

## Purpose

Open the chosen dashboard, reader and composer while keeping scripts isolated.

## Requirements

### Requirement: Compose full terminal interfaces

The client SHALL apply composed interface declarations with personal precedence and bind executable scripts, callbacks and sensitive access to verified owners.

#### Scenario: A user changes part of a setup

- **WHEN** two distributions select different homes and a user selects a reader and changes one placement
- **THEN** the later home wins, the personal reader and placement win and other compatible choices survive
- **AND** a real foreground return applies the selected policy once and Ctrl+G return does not repeat it

#### Scenario: A layout loses a target

- **WHEN** a proposed layout removes a window referenced by a connection or style
- **THEN** Plug identifies the incompatible declarations before activation
- **AND** the previous authorized layout remains usable with its unsent draft and the user can repair the selection

#### Scenario: Similar filenames have different owners

- **WHEN** two scripts share a repository or a downloaded script has the same filename as a personal script
- **THEN** a script can load only its own allowed modules and cannot inherit another script's data, grants or personal routing rights
- **AND** an ambiguous owner blocks activation with an actionable origin report

#### Scenario: A revision loses approval

- **WHEN** an attachment script or a connected view loses approval with queued work
- **THEN** stale callbacks cannot focus a window, access another owner's records or submit a prompt
- **AND** host recovery and clean startup remain available without private data exposure
