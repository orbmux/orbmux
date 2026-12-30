## Purpose

Change one key or color, replace a role and keep personal choices through an update.

## ADDED Requirements

### Requirement: Adapt daily defaults with personal Lua

The distribution SHALL provide readable, discoverable terminal defaults and preserve an operator's compatible personal overrides across reload, reviewed updates and rollback.

#### Scenario: Color is disabled

- **WHEN** the operator navigates at 50 columns with NO_COLOR
- **THEN** status, focus and movement remain understandable from text and the active commands are discoverable

#### Scenario: The operator changes only one key

- **WHEN** a personal dashboard key overrides a default and a reviewed update changes an unrelated setting
- **THEN** the personal key remains active, the unrelated change applies and the personal file remains untouched
- **AND** rollback preserves the same personal choice and native controls

#### Scenario: The user replaces a component

- **WHEN** the user selects a compatible personal home and disables the board
- **THEN** the chosen home and remaining commands work without loading the disabled board
