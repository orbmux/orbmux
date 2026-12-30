# plugin-playground Specification

## Purpose

Open a local plugin with synthetic threads in an isolated terminal.

## Requirements

### Requirement: Run the terminal playground

The playground SHALL present the ordinary interactive terminal with synthetic data, source reload and isolated state while preventing access to live operators, providers and daemons.

#### Scenario: Inspect a layout offline

- **WHEN** a local dashboard, reader or composer opens at 50 columns and resizes to 120
- **THEN** navigation and redraw use the actual terminal layout and the selected synthetic address
- **AND** hot reload preserves the focused view and a reliable close path

#### Scenario: No live fallback

- **WHEN** a fixture is missing or a plugin requests a real submission, editor action or provider
- **THEN** the client simulates supported actions and reports unsupported ones locally
- **AND** no production endpoint, profile file, approval store, editor process or provider is used by the simulation

#### Scenario: Fresh run

- **WHEN** the playground closes and opens the same plugin again
- **THEN** synthetic drafts, grants and data from the earlier run are absent
- **AND** the existing fixture CLI continues to return its original JSON
