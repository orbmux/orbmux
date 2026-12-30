# distribution-updates Specification

## Purpose

Preview what an update changes after local overrides and apply one reviewed selection.

## Requirements

### Requirement: Review upstream distribution changes

Plug SHALL preview effective distribution changes, require explicit review for mutation and protect working configurations and personal files against interrupted, incompatible or stale updates.

#### Scenario: Preview a revised dashboard

- **WHEN** an upstream revision changes a role, changes a setting the user overrides and adds and drops plugins
- **THEN** check shows the effective changes, preserved override, additions and removals without changing the lock, approvals or running views
- **AND** update identifies the need for sync and cancellation leaves the old distribution active

#### Scenario: Confirm a combined change

- **WHEN** the operator accepts a sync after reviewing every new identity and removal
- **THEN** the resulting graph, lock and eligible registrations agree and personal files are byte-identical
- **AND** a plugin still selected by another owner survives and a second client retains its old snapshots until reload

#### Scenario: The review goes stale

- **WHEN** another client writes a lock or the user edits a file or revokes access during review
- **THEN** confirmation cannot apply the old decision and fresh review is required
- **AND** revocation takes effect immediately and process interruption leaves a recoverable coherent selection

#### Scenario: A view fails after a shell operation

- **WHEN** the shell installs a valid disk selection but a client cannot draw the replacement
- **THEN** the client retains eligible prior views and distinguishes active and disk revisions
- **AND** the diagnostic offers recovery and a pending reply stays unsent
