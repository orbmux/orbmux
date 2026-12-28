## Purpose

Reproduce any remaining limitations and distinguish release blockers from optional improvements.

## ADDED Requirements

### Requirement: Verify public API sufficiency

The release review SHALL identify the public interface used for each required workflow and distinguish unresolved blockers from optional improvements.

#### Scenario: An operator wants a completed result

- **WHEN** the installed attachment API cannot select a specific completed thread
- **THEN** the report shows the manual dashboard or picker path and records direct landing as a follow-up
- **AND** the release does not rely on a private callback or a named client session

#### Scenario: A required workflow depends on private state

- **WHEN** a required workflow cannot be reproduced without undocumented host access
- **THEN** the report identifies the failing step, revision and smallest reproducer
- **AND** release readiness remains blocked until the workflow passes through a supported interface
