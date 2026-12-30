# plugin-conflicts Specification

## Purpose

Review both versions or apply a bounded custom Lua merge.

## Requirements

### Requirement: Resolve competing edits

Orbmux SHALL preserve unresolved versions, support explicit per-key conflict policy and apply a resolution only to the same authorized sequence and daemon revision.

#### Scenario: A plugin is unavailable

- **WHEN** the local board changes A to B to C and the daemon changes A to D while the plugin is absent
- **THEN** an authorized operator can inspect the base, both local edits and D without loading the plugin
- **AND** choosing D retires both edits and neither B nor C can replay later

#### Scenario: A policy chooses a result

- **WHEN** a key overrides its namespace with a local choice or a valid custom merge
- **THEN** the client records one replacement operation against the reviewed daemon revision and retires the superseded sequence atomically
- **AND** a crash or repeated acknowledgement cannot apply the resolution twice

#### Scenario: A resolver defers or fails

- **WHEN** custom Lua returns `nil`, times out, attempts an action or produces an invalid value
- **THEN** the competing versions remain available for manual review and independent keys continue
- **AND** only an explicit delete result can request deletion and no Lua runs on the daemon

#### Scenario: The reviewed inputs change

- **WHEN** a new pending edit, remote revision or permission change arrives before resolution commits
- **THEN** the prior decision cannot overwrite newer work or disclose a value without read access
- **AND** fresh review or renewed access is required and the outstanding work is preserved
