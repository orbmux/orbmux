# ORB-81 · Load a copied plugin declaration

Start after ORB-74 and ORB-79. Max effort **No** (`default`).

## Why

Today an author can share a complete declaration, but a recipient still has to discover the root setup call before Plug sees it.

## What Changes

- Use the existing directory import rules when the root `init.lua` is absent.
- Keep explicit configuration and personal script loading intact. Teach the difference in the guide.

## Capabilities

### New Capabilities

- `portable-plugin-config` — Open Kanban from one copied Lua file in a fresh profile.

### Modified Capabilities

None.

## Impact

Extend `src/plugins/config.rs` and the Plug help examples. Reuse the current loader, graph, review and lazy activation paths.

[Design](design.md) · [Requirements](specs/portable-plugin-config/spec.md) · [Tasks](tasks.md)
