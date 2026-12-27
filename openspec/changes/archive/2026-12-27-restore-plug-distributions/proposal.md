# ORB-89 · Restore and roll back complete selections

Start after ORB-88. Max effort **Yes** (`ultra`).

## Why

A plugin-only lock cannot reconstruct the configuration that selected its versions. Recovery must preserve the user's own files and local trust decisions.

## What Changes

- Restore the distribution revisions, plugin commits and independent selections recorded in the portable lock.
- Review the previous complete lock for rollback and retain snapshots needed by other clients or recovery.

## Capabilities

### New Capabilities

- `distribution-recovery` — Reproduce exact commits in a second profile and recover a previous selection locally.

### Modified Capabilities

None.

## Impact

Extend `src/plugins/store.rs`, `src/plugins/manager.rs`, `src/plugins/leases.rs`, trust checks and Plug history. Keep older plugin-only lockfiles usable.

[Design](design.md) · [Requirements](specs/distribution-recovery/spec.md) · [Tasks](tasks.md)
