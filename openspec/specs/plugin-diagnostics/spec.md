# plugin-diagnostics Specification

## Purpose

Trace a key to its source and filter messages without exposing private data.

## Requirements

### Requirement: Inspect views and logs

The client SHALL identify the owner and source of active behavior and provide filtered, bounded diagnostics that respect private reads and source approvals.

#### Scenario: A local mapping wins

- **WHEN** two windows have different handlers for the same key
- **THEN** inspection reports the focused window’s actual handler and registration location
- **AND** an explicit jump reaches that verified line in the configured editor

#### Scenario: A stale location is selected

- **WHEN** the inspected source now resolves outside the approved checkout or its registration was replaced
- **THEN** the client refuses the jump and explains how to refresh
- **AND** no process starts and the existing view stays usable

#### Scenario: A private callback logs and fails

- **WHEN** a callback reads a protected marker, logs it and raises an error during a burst of messages
- **THEN** filtered history retains bounded failure metadata with no marker or callback arguments
- **AND** other plugins’ allowed entries remain filterable by owner, severity and source
