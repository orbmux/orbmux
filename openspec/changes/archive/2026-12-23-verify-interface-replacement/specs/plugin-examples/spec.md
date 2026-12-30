## ADDED Requirements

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
