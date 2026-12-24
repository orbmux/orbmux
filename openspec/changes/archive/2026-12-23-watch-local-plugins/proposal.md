# ORB-67 · Watch approved local sources

Start after ORB-66. Max effort **Yes** (`ultra`).

## Why

An editor save may produce several filesystem events. Authors need one predictable refresh without restarting a client or approving a different directory.

## What Changes

- Offer `:Plug dev NAME`, `:Plug dev NAME off` and local `dev = true`.
- Watch Lua sources and modules inside the reviewed root.
- Reuse named reload and expose watch status and errors in health.

## Capabilities

### New Capabilities

- `plugin-development` — Save in any editor and see one safe refresh or an actionable error.

### Modified Capabilities

None.

## Impact

Extend local declarations in `src/plugins/config.rs`, Plug commands and the runtime reload queue. Keep ordinary profiles idle and independent of the editor.

[Design](design.md) · [Requirements](specs/plugin-development/spec.md) · [Tasks](tasks.md)
