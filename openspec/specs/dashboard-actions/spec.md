# dashboard-actions Specification

## Purpose

Let a dashboard plugin browse visible work and request host-validated operations without relying on a built-in list.

## Requirements

### Requirement: Scoped dashboard data

A Lua dashboard SHALL be able to enumerate its allowed hosts, sessions, workspaces and threads and request active or archived views. Lua summaries SHALL use safe public titles and authoritative identities.

#### Scenario: Browse empty and remote sessions

- **WHEN** an explorer switches workspace and requests its sessions including one with no threads and one with an offline member
- **THEN** only eligible sessions appear with their owning addresses and offline status
- **AND** the host can display a private title without placing that text in Lua data

### Requirement: User-driven dashboard actions

A configured dashboard SHALL have public access to the same validated navigation, creation, pairing, membership, rename, archive, restore and deletion flows as the current client. The host SHALL reject stale actions and keep destructive confirmation under its own control.

#### Scenario: Start from an empty session

- **WHEN** a foreground mapping requests session creation, the user confirms the name and opens the composer
- **THEN** the new session is selectable without an agent being launched or any text sent

#### Scenario: Lose the target

- **WHEN** a bound thread becomes invisible or the window is replaced before the action runs
- **THEN** the host rejects the request without acting on another row

#### Scenario: Cancel a deletion

- **WHEN** Lua requests deletion and the user leaves the host review on Cancel
- **THEN** the session and all its agents survive and Lua cannot issue the deciding keystroke
