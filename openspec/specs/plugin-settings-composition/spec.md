# plugin-settings-composition Specification

## Purpose

Keep two distributions' compatible settings and give personal Lua final precedence.

## Requirements

### Requirement: Merge settings across configurations

Plug SHALL combine settings for a matching name and source across configuration roots deterministically, applying personal declarations last and preserving the origin of each decision.

#### Scenario: A personal import appears first

- **WHEN** Alice sets columns and preview, Bob sets sorting and the user's earlier import sets preview to false
- **THEN** columns come from Alice, sorting from Bob and the explicit false from the user
- **AND** each field identifies its origin and reversing the two distributions changes only competing settings

#### Scenario: Replace or clear a collection

- **WHEN** a later declaration replaces columns, clears keys and changes one nested option
- **THEN** the columns retain exactly the new order, keys are empty and untouched sibling options survive
- **AND** a repeated bare library reference contributes no defaults or duplicate activation

#### Scenario: Take ownership

- **WHEN** a user supplies a complete `inherit = false` entry and an upstream update changes the former options, keys and dependencies
- **THEN** only the replacement settings and edges apply to this plugin
- **AND** another plugin can still require the old library and the copied file stays unchanged

#### Scenario: Disable an inherited entry

- **WHEN** personal Lua disables a plugin required by another entry
- **THEN** the disabled plugin installs no new code, registers no triggers and retains its lock
- **AND** the dependent explains the disabled edge and unrelated plugins remain available
