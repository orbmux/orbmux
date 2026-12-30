# plugin-storage-access Specification

## Purpose

Grant a plugin access to one workspace or daemon and revoke it independently.

## Requirements

### Requirement: Authorize shared storage

Orbmux SHALL bind shared plugin access to an authenticated authority, stable destination, approved source, namespace and current permissions independently of thread access.

#### Scenario: A workspace or daemon is selected

- **WHEN** an operator authorizes a board for one workspace on a configured daemon
- **THEN** the grant targets that identity even when focus moves and confers no daemon-wide or thread access
- **AND** sharing with another checkout or a daemon-wide namespace requires separate approval

#### Scenario: A grant changes

- **WHEN** a read-only plugin tries to write or a writer loses permission
- **THEN** the daemon refuses mutations without both current read and write authority
- **AND** revoking read retires affected VMs and clears prior output and snapshots while unrelated pinned views keep working

#### Scenario: A name is recycled

- **WHEN** a workspace is deleted and recreated with the same name or its identity becomes ambiguous
- **THEN** the old binding and its queued work cannot reach the replacement
- **AND** the operator must review the new destination and a mesh route cannot supply implicit access

#### Scenario: A view changes scope

- **WHEN** a view switches workspaces after storing a shared marker in a Lua closure
- **THEN** the old output disappears before the replacement draws and late deliveries are discarded
- **AND** the marker cannot be recovered through a new scope, debug console, log, local preference or reload snapshot
