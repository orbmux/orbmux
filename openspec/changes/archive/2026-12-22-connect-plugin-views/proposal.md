# ORB-55 · Connect plugins

Start after ORB-54. Max effort **Yes** (`ultra`).

## Why

Independently authored plugins should be able to follow a selection or stay pinned. Importing one plugin into another would couple their lifetimes and permissions.

## What Changes

- Connect host events, namespaced custom events and named exports from personal Lua configuration.
- Distinguish preview from committed navigation. Keep legacy Lua events and their signatures.

## Capabilities

### New Capabilities

- `plugin-communication` — Scoped UI events and named operations across plugin instances.

### Modified Capabilities

None.

## Impact

Extend the Lua runtime, event tracker, view lifecycle, diagnostics and fixture runner. Keep daemon subscriptions independent.

[Design](design.md) · [Requirements](specs/plugin-communication/spec.md) · [Tasks](tasks.md)
