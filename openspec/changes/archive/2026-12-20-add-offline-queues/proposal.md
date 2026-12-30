# ORB-49 · Offline queues

## Why

When a remote agent disconnects, a developer may still want to prepare its next task. The local orb needs to retain that work through a restart, let the sender check its status or cancel it and distinguish a lost delivery reply from work that never left the queue. The operator also needs to review the saved prompt before releasing it.

## What Changes

- Add explicit queue commands and v1 endpoints on the originating mesh orb. Leave ordinary prompt submission, private drafts and approvals unchanged.
- Hold work for review by default. Allow automatic delivery or rejection by host.
- Save the original destination, grant identity, operation ID and deadline. Check them again before delivery and reuse the execution receipt when reconciling a lost reply.
- Keep prompt content private and remove it after confirmed delivery, cancellation or expiration.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `public-protocol` gains an explicit, scoped queue for remote submissions.

## Impact

The CLI, v1 daemon, grant model, configuration and catalog change. Operators can configure policy without changing client scripts. Existing grants retain their issued permissions. The catalog upgrades to version 12.
