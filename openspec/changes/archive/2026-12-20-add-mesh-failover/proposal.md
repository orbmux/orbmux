# ORB-48 · Failover and deduplication

## Why

A relay can disconnect after the execution orb has started a turn. A developer retrying from tmux needs to know whether the prompt was accepted without starting the work twice.

## What Changes

- Let callers assign an operation ID to a compose or submit request and repeat it after a lost reply.
- Commit the ID and action together on the execution orb. Reject reuse with different content or a different target.
- Allow the first orb to try one other authorized route after a transport failure. Keep the existing event cursor when paths change.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `public-protocol` gains optional prompt operation IDs, durable receipts and bounded failover.

## Impact

The v1 CLI, daemon, mesh and catalog change. Existing clients can keep sending prompts without IDs. ORB-49 covers offline queues.
