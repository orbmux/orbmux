# ORB-82 · Merge settings across configurations

Start after ORB-81. Max effort **Yes** (`ultra`).

## Why

The current graph coalesces bare and identical declarations. It cannot distinguish an omitted option from a deliberate override after defaults have been filled in.

## What Changes

- Collect declarations with their supplying root, file and explicit fields before filling defaults.
- Merge compatible entries in order, honoring personal replacement and disable controls.
- Keep dependency validation, same-root diagnostics and enough origin data to explain a result.

## Capabilities

### New Capabilities

- `plugin-settings-composition` — Keep two distributions' compatible settings and give personal Lua final precedence.

### Modified Capabilities

None.

## Impact

Separate collection from resolution in `src/plugins/config.rs` and `src/plugins/graph.rs`. Exercise composition with isolated local test roots before Git installation arrives in ORB-84.

[Design](design.md) · [Requirements](specs/plugin-settings-composition/spec.md) · [Tasks](tasks.md)
