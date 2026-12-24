# plugin-offline-sync Specification

## Purpose

Edit offline, restart and reconnect without losing or duplicating a write.

## Requirements

### Requirement: Queue offline data edits

Orbmux SHALL preserve authorized offline plugin edits durably and deliver them in order at most once to the original destination or retain them for explicit review.

#### Scenario: A client restarts offline

- **WHEN** an authorized cached board changes a value twice and deletes another while disconnected
- **THEN** each acknowledged edit remains pending in order after restart with its confirmed base revision
- **AND** an unseen scope, expired permission or exhausted quota rejects new edits without evicting old ones

#### Scenario: An acknowledgement is lost

- **WHEN** the server commits a change and the connection fails before the client records its receipt
- **THEN** reconnecting after restart reconciles the original operation without a second mutation or spurious conflict
- **AND** an expired or mismatched receipt blocks replay and reports the uncertainty

#### Scenario: Access changes while offline

- **WHEN** authorization expires or reconnection reveals revocation or a replaced destination
- **THEN** the client withholds cached data and retains blocked work for operator review or discard
- **AND** reapproval alone cannot release it and local preferences remain available

#### Scenario: A revision diverges

- **WHEN** one pending key has a different remote revision and another is unchanged
- **THEN** the client freezes the entire affected sequence for review and delivers the independent change
- **AND** no resend, watch or replay can submit prompts, grant approval or start an agent
