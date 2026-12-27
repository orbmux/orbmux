# distribution-recovery Specification

## Purpose

Reproduce exact commits in a second profile and recover a previous selection locally.

## Requirements

### Requirement: Restore and roll back complete selections

Plug SHALL restore or roll back an exact compatible set of distribution and plugin revisions while retaining personal configuration, local approval boundaries and snapshots required for recovery.

#### Scenario: Restore with moved branches

- **WHEN** a second machine receives personal configuration and a lock after every branch advanced
- **THEN** restore selects the recorded distribution and plugin commits and preserves independent choices
- **AND** fresh local approval is required and no credentials, data grants or private state are copied

#### Scenario: A recorded object is unavailable

- **WHEN** a locked revision is missing, tampered with or inconsistent with a declared source
- **THEN** restore reports the failing identity and never silently substitutes a tip
- **AND** the prior authorized installation and personal files remain intact

#### Scenario: Rollback meets a personal edit

- **WHEN** the current personal configuration conflicts with the previous selection
- **THEN** rollback reports the conflict without rewriting personal Lua or reviving revoked grants
- **AND** after a compatible edit and fresh review it restores the prior complete selection and mode

#### Scenario: Another client still uses a snapshot

- **WHEN** clean runs with snapshots needed by the previous lock or another client
- **THEN** those snapshots and all local directories survive
- **AND** a later reviewed clean may remove an unreferenced managed snapshot after the last lease ends
