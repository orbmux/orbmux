# ORB-46 · Event subscriptions

## Why

A notifier needs to discover pending approvals, keep following a thread while the dashboard is closed, and recover missed changes after disconnecting. A subscription must stop when the operator revokes access.

## What Changes

- Add a scoped v1 JSON Lines stream and `orbmux events subscribe` with explicit live, snapshot and cursor modes.
- Record changes to safe public thread summaries after local commits and validated host observations. Keep a bounded replay window and report gaps explicitly.
- Give newly issued observers and readers subscription access. Preserve the operation sets of existing grants.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `public-protocol` gains ordered event delivery, replay, stream errors and continuous authorization.

## Impact

The loopback API, client, grants, store and host cache share an in-memory history. Storage formats, Ctrl+G, operator actions and private API routes stay unchanged. Mesh routing and offline queues remain separate roadmap tasks.
