# ORB-60 · Ship the Lua dashboard

Start after ORB-56, ORB-59. Max effort **Yes** (`ultra`).

## Why

Users need a working interface without a dotfiles setup. Bundling a Lua dashboard exercises the same public APIs that third-party authors depend on.

## What Changes

- Ship the default dashboard as a local Lua plugin selected when no replacement is configured.
- Let users override or disable the bundled dashboard independently. Keep recovery and diagnostics accessible even when a selected plugin is broken.

## Capabilities

### New Capabilities

- `dashboard-provider` — The default Lua dashboard and independent provider selection.

### Modified Capabilities

None.

## Impact

Affects normal client startup, role selection, Plug reload and bundled sources. Keep the existing reader and composer until their own migrations.

[Design](design.md) · [Requirements](specs/dashboard-provider/spec.md) · [Tasks](tasks.md)
