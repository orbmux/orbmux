# ORB-83 · Resolve source and version conflicts explicitly

Start after ORB-82. Max effort **Yes** (`ultra`).

## Why

Declaration order is useful for settings. Applying it to competing repositories or fixed revisions could run different code under a familiar name.

## What Changes

- Compare normalized identities, requested refs and recommended commits separately from settings.
- Require a personal choice for conflicts and validate the resulting dependency and API requirements.
- Report both origins and keep the last authorized selection available while a decision is pending.

## Capabilities

### New Capabilities

- `plugin-source-selection` — Select a repository or version deliberately and catch incompatible API requirements.

### Modified Capabilities

None.

## Impact

Extend the Plug configuration, graph validation and manager diagnostics. Keep existing identity checks, locks, pins and approval requirements.

[Design](design.md) · [Requirements](specs/plugin-source-selection/spec.md) · [Tasks](tasks.md)
