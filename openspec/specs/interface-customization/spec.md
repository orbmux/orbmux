# interface-customization Specification

## Purpose

Let users tailor the appearance, status information and keys of each terminal view without maintaining their own copy of a plugin.

## Requirements

### Requirement: Per-view user overrides

Users SHALL be able to customize named highlights, compose status segments and override view-local mappings without editing plugin source. Unknown or invalid settings SHALL leave the previous working configuration usable.

#### Scenario: Style the same plugin twice

- **WHEN** a user changes a highlight, status segment and local key for one instance and reloads
- **THEN** the selected instance reflects the changes while another instance retains its own bindings
- **AND** resizing to a narrow terminal clips whole graphemes and leaves the cursor visible

#### Scenario: Reject conflicting keys

- **WHEN** a configuration attempts to override a protected host action or intercept private editor input
- **THEN** the protected input still reaches the host and a diagnostic identifies the conflict
- **AND** a failed reload preserves the earlier usable mapping and unsent reply
