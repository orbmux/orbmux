# ORB-87 · Review upstream distribution changes

Start after ORB-86. Max effort **Yes** (`ultra`).

## Why

An upstream edit can replace the dashboard, change settings and introduce repositories. Reviewing only a Git diff hides the effect on a personal configuration.

## What Changes

- Use Plug's keyboard and shell review for effective configuration, source, permission and membership changes.
- Keep check read-only, show changes requiring sync and protect live clients against failed or stale updates.

## Capabilities

### New Capabilities

- `distribution-updates` — Preview what an update changes after local overrides and apply one reviewed selection.

### Modified Capabilities

None.

## Impact

Extend manager previews, Git staging, write guards, snapshot leases and the existing client review. Leave personal files, grants and provider behavior unchanged.

[Design](design.md) · [Requirements](specs/distribution-updates/spec.md) · [Tasks](tasks.md)
