# plugin-lifecycle Specification

## Purpose

Restore collapsed columns in two windows and recover from a broken hook.

## Requirements

### Requirement: Carry state through reload

Orbmux SHALL transfer explicitly saved plain plugin data on eligible reloads without serializing host or protected state and SHALL retain usable views when staging fails.

#### Scenario: Transfer state once

- **WHEN** two views of a board have different selections when their owner reloads
- **THEN** the successor receives one bounded snapshot after load and before drawing
- **AND** the old owner unloads once and the views keep separate selections

#### Scenario: Reject a transfer

- **WHEN** save returns a cyclic table, restore times out or the candidate tries to submit a prompt
- **THEN** the replacement fails without a durable side effect
- **AND** the approved old board remains usable and a later valid reload succeeds

#### Scenario: Private instance

- **WHEN** an old VM has read protected data or its grant was revoked
- **THEN** no snapshot from it reaches the next VM
- **AND** the host can still recover the private draft without granting it to Lua
