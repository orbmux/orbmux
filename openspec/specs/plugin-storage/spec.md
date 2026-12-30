# plugin-storage Specification

## Purpose

Restart two clients and recover isolated preferences without sharing drafts.

## Requirements

### Requirement: Persist local plugin data

Orbmux SHALL isolate durable profile data by approved plugin identity and enforce revision checks and private-read restrictions across clients and restarts.

#### Scenario: Two clients share a theme

- **WHEN** one client receives a committed status for a theme change and exits abruptly
- **THEN** a second client in the same profile sees the committed revision after restart
- **AND** its watch receives an initial snapshot and ordered changes until explicitly cancelled

#### Scenario: Concurrent writers disagree

- **WHEN** two clients update or delete from the same observed revision
- **THEN** only the first change commits and the second reports a conflict
- **AND** false remains distinct from missing, deleted and unavailable and an unseen write cannot overwrite an existing record

#### Scenario: A source changes or reads private text

- **WHEN** a different checkout reuses the same plugin name or a callback reads an unsent draft
- **THEN** the checkout cannot read the previous source’s data and the private callback cannot persist the marker
- **AND** local data, diagnostics and the playground remain isolated

#### Scenario: A limit is reached

- **WHEN** the next write exceeds quota or storage cannot be decoded
- **THEN** the operation returns a bounded actionable failure
- **AND** existing accepted data is preserved without silent truncation or reset
