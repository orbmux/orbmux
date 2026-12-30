# ORB-79 · Resolve competing edits

Start after ORB-78. Max effort **Yes** (`ultra`).

## Why

A silent retry can overwrite somebody else’s work. Authors need a safe default and a way to merge a particular record according to its meaning.

## What Changes

- Default to host-owned manual review with the base, pending sequence and remote value available to an authorized operator even without a functioning plugin.
- Resolve the complete unconfirmed sequence for a key after reconciling receipts.
- Run `on_conflict` on the originating client in a bounded context without side effects.

## Capabilities

### New Capabilities

- `plugin-conflicts` — Review both versions or apply a bounded custom Lua merge.

### Modified Capabilities

None.

## Impact

Add operator conflict review to the client and a restricted resolver beside the Lua runtime. Reuse shared storage revision checks, offline receipts and the simulated backend.

[Design](design.md) · [Requirements](specs/plugin-conflicts/spec.md) · [Tasks](tasks.md)
