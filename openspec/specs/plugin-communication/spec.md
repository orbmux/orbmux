# plugin-communication Specification

## Purpose

Let a user connect independently authored views by routing events and named operations without merging Lua states or transferring permissions.

## Requirements

### Requirement: Scoped plugin connections

Users SHALL be able to connect named exports and custom events across isolated Lua instances. The host SHALL limit delivery to valid connections and preserve v1 event behavior. A background event SHALL NOT steal focus or submit an action.

#### Scenario: Follow a highlight

- **WHEN** a user wires one selection to two unrelated views in the same tab and moves the cursor
- **THEN** each connected view receives the verified selection once and another tab is unaffected
- **AND** a pinned view keeps its prior target and no draft is retargeted

#### Scenario: Commit an open

- **WHEN** the user presses Enter on B while another reader is pinned to A
- **THEN** the configured following reader or the invoking window opens B with its own composer
- **AND** Backspace restores the explorer selection and focus without disturbing A

### Requirement: Bounded delivery

The host SHALL reject forged built-in events, loops, stale dispatch and permission escalation. Data from a restricted instance SHALL remain restricted across subsequent callbacks.

#### Scenario: Reload during a cycle

- **WHEN** two exports call each other and one target reloads with a call queued
- **THEN** the cycle stops with a bounded diagnostic and no stale invocation reaches the replacement

#### Scenario: Attempt to forward private data

- **WHEN** an instance that received private content tries to publish it later through a custom event or an export result to an ungranted instance
- **THEN** the host rejects delivery without logging the payload
