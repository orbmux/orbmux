# ORB-44 · Integration permissions

## Why

A notifier needs to discover waiting threads in one workspace without receiving the operator token. An operator must be able to stop its access without restarting the daemon or changing other integrations.

## What Changes

- Add local commands to grant, list and revoke named integration credentials. Show a new secret once and persist only its digest alongside the grant.
- Accept scoped credentials on the two public v1 reads. Advertise only granted operations. Match the execution thread, session owner, execution host, saved workspace or whole orb.
- Keep the operator interface and the public seven-field summary unchanged. Leave conversation access, prompt submission, events and forwarding to later changes.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `public-protocol` adds per-integration authorization, live revocation and filtering to v1.

## Impact

Local CLI, daemon authentication, workspace membership, a private `integrations.json` beside the orb configuration, documentation and tests. Existing orbs need no migration or new listener.
