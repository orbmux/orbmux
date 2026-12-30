# distribution-workflow Specification

## Purpose

Repeat the copy, compose, update and recovery workflow in private tmux sessions.

## Requirements

### Requirement: Verify portability across profiles

The release exercise SHALL demonstrate standalone and composed installation, independent update and exact recovery in isolated profiles while preserving the tmux and draft contracts.

#### Scenario: A copied file outlives its distribution

- **WHEN** the distribution repository becomes unavailable before the first profile installs the copied declaration
- **THEN** the board still installs from its own source with its declared library and opens using the documented command
- **AND** no distribution fetch or implicit link appears

#### Scenario: The recommended setup changes

- **WHEN** the operator combines two distributions, overrides settings, takes ownership of an entry and disables another
- **THEN** the report shows the winning origins and records a rejected conflict, a deliberate resolution and an independent update followed by a newer upstream tip
- **AND** cancellation and a stale review preserve the working selection and sync leaves personal files untouched

#### Scenario: A second installation restores the lock

- **WHEN** another fresh profile restores after branch tips move and rolls back a later update
- **THEN** the recorded commits and independent modes match and the recipient supplies fresh approvals
- **AND** at 50 and 120 columns Ctrl+G success and failure, exact pane return, draft retention and explicit discard pass without an unprivileged marker leak

#### Scenario: Only scripted evidence exists

- **WHEN** the fixture report is written
- **THEN** it records commands, versions, failures and limitations and makes no claim of independent ORB-80 acceptance
- **AND** the test neither publishes a repository nor contacts another person
