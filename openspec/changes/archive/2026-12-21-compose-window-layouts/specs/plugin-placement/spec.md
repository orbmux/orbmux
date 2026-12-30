## ADDED Requirements

### Requirement: User-defined layouts

The client SHALL let users compose named views in nested columns and rows, size them in cells or share available space, and control window focus and geometry at runtime. Geometry changes SHALL preserve live buffer and view state.

#### Scenario: Resize a nested layout

- **WHEN** a user places an explorer beside two stacked views, moves a divider, zooms and restores the lower view
- **THEN** the intended dimensions and focus return with the same cursor and selection
- **AND** the enclosing tmux geometry is unchanged

#### Scenario: Terminal becomes too narrow

- **WHEN** a split tree cannot fit after a resize and is later given enough space
- **THEN** the focused leaf stays usable while narrow and the complete split tree returns on expansion

### Requirement: Safe layout edits

The client SHALL keep the previous working layout on invalid configuration and reject callbacks targeting removed or replaced windows.

#### Scenario: Reload and close

- **WHEN** a reload repeats a window name and the user then closes a sibling with a render pending
- **THEN** the invalid tree is rejected and the old reply cannot draw over the surviving window
