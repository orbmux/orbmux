# ORB-88 · Update a plugin independently

Start after ORB-87. Max effort **Yes** (`ultra`).

## Why

A user may need a board fix before the distribution author adopts it. The next general update must respect that independent choice.

## What Changes

- Extend named Plug updates to record when a plugin follows its own upstream.
- Offer a reviewed return to the distribution's recommendation and explain version decisions in previews and on disk.

## Capabilities

### New Capabilities

- `independent-plugin-updates` — Update Kanban on its own and deliberately return to the distribution recommendation.

### Modified Capabilities

None.

## Impact

Extend version selection in `src/plugins/manager.rs`, the portable lock, both command surfaces and configuration explanations. Preserve ordinary updates for standalone plugins.

[Design](design.md) · [Requirements](specs/independent-plugin-updates/spec.md) · [Tasks](tasks.md)
