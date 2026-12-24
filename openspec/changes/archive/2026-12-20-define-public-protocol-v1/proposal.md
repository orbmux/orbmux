# ORB-43 · Define the public protocol v1

## Why

An integration should be able to identify a waiting thread without loading the dashboard or receiving a private draft. Existing operator responses expose more data than an observer needs and can change with internal state. Start the [public protocol milestone](../../../../docs/superpowers/specs/2026-12-20-public-protocol-design.md) with a small contract that a second client can test.

## What Changes

- Define a major-versioned JSON contract for discovering supported operations and listing active thread summaries. Ship two read-only HTTP endpoints on the existing daemon.
- Preserve the execution thread and owning session addresses separately. Return only explicitly public names or neutral labels. Read the local catalog and the daemon's last observation of each configured branch without initiating discovery or changing sessions.
- Document the stable fields, error codes and compatibility rules. Check examples against real daemon responses from synthetic local and remote threads.
- Require the existing operator credential for this first increment. Scoped integration access follows in ORB-44. Keep existing clients and routes working.

## Capabilities

### New Capabilities

- `public-protocol` covers the versioned API boundary, capability discovery, errors and safe thread summaries.

### Modified Capabilities

None. The new API follows the existing [thread title privacy rules](../../../../openspec/specs/plugin-thread-summaries/spec.md) without changing the Lua contract.

## Impact

Daemon routing, a dedicated public response model, existing host discovery, integration tests and protocol documentation. No new listener, storage migration or change to the interactive client. Leave integration credentials, new CLI commands, event delivery, mesh routing, offline work and editor bindings to ORB-44 through ORB-51.
