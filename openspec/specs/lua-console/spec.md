# lua-console Specification

## Purpose

Evaluate a line or selection in an isolated Vim-editable scratch buffer.

## Requirements

### Requirement: Evaluate Lua interactively

The client SHALL support explicit one-shot and buffer-based Lua evaluation in an isolated, resource-limited scratch state with native editing.

#### Scenario: Two spellings select different entry points

- **WHEN** the operator enters `:lua =orb.api_version` and then `:Lua`
- **THEN** the first displays the public API major and the second opens an editable scratch buffer
- **AND** a user command collision is diagnosed without routing either form to a plugin

#### Scenario: Paste and selection are distinct

- **WHEN** the operator pastes multiple lines, edits with Vim motions and evaluates a selection
- **THEN** only the requested selection executes
- **AND** reset clears its globals and history and closing returns to the intact draft

#### Scenario: A chunk exceeds its authority or budget

- **WHEN** a chunk requests private state, attempts a submission or loops indefinitely
- **THEN** the client reports a bounded failure without revealing private input or sending a request
- **AND** a subsequent valid expression still works and no evaluated text appears in message history
