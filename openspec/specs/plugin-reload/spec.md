# plugin-reload Specification

## Purpose

Reload a changed board without resetting an unrelated plugin.

## Requirements

### Requirement: Reload one local plugin

The client SHALL replace an approved named local plugin and its affected loaded consumers as one operation while preserving unrelated instances and rejecting superseded work.

#### Scenario: A shared module changes

- **WHEN** two loaded plugins consume the edited module and a third has an outstanding draw
- **THEN** the two consumers acquire the new code together
- **AND** the third keeps its state and draw result and a dormant consumer remains unloaded

#### Scenario: A command opened a board

- **WHEN** a named board in two windows reloads after a command created it
- **THEN** the client rebuilds both windows through the new factory without repeating the command
- **AND** an affected open view with no factory prevents replacement and reports how to close it and retry

#### Scenario: A factory fails

- **WHEN** one candidate fails during its first draw
- **THEN** no partial group becomes visible and eligible previous mappings still work
- **AND** the error identifies the source while a private reply remains intact

#### Scenario: Revocation during staging

- **WHEN** the approved root is replaced or revoked before activation
- **THEN** new code cannot run under the former approval
- **AND** a revoked callback or a late navigation reply cannot reach the client
