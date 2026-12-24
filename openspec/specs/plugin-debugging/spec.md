# plugin-debugging Specification

## Purpose

Inspect an exposed table and call a live function on the intended instance.

## Requirements

### Requirement: Debug a live plugin

The client SHALL restrict live evaluation to an explicitly selected eligible instance and its exposed values, invalidating access when identity or eligibility changes.

#### Scenario: Expose and attach

- **WHEN** an approved development board exposes state and a rendering function and the operator selects it
- **THEN** the console identifies the target and permitted edits affect its next draw
- **AND** another instance with a similar name remains untouched

#### Scenario: Attempt an indirect action

- **WHEN** an exposed function calls a helper that tries to navigate, submit or change grants
- **THEN** the host rejects the operation under the evaluation context
- **AND** no callback can use the console to reach another VM or unexposed closure locals

#### Scenario: An attachment becomes invalid

- **WHEN** the attached instance reads protected data or its generation or grant changes mid-call
- **THEN** returned values, history and stale references are unavailable
- **AND** a new instance requires explicit attachment and no marker reaches output or logs
