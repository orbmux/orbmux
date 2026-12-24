# ORB-59 · Drive session and thread actions

Start after ORB-55. Max effort **Yes** (`ultra`).

## Why

Listing active threads alone cannot reproduce a dashboard. Users also need to find empty sessions, switch workspaces and manage work across hosts.

## What Changes

- Provide scoped session, workspace, host and thread snapshots, including empty sessions and explicit archive views.
- Expose the host's navigation and management actions to foreground Lua controls. Keep identity validation, sensitive input and confirmations in Rust.

## Capabilities

### New Capabilities

- `dashboard-actions` — Scoped dashboard data and user-initiated operations.

### Modified Capabilities

None.

## Impact

Refactor client commands and session, workspace and host navigation to share operations with Lua. Keep daemon storage and integration grants unchanged.

[Design](design.md) · [Requirements](specs/dashboard-actions/spec.md) · [Tasks](tasks.md)
