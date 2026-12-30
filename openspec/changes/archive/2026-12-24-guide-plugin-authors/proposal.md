# ORB-74 · Ship the authoring guide and checks

Start after ORB-72 and ORB-73. Max effort **No** (`default`).

## Why

The ORB-64 trial left a new user at an unavailable dashboard with no visible approval step. Authoring support should work without cloning Orbmux.

## What Changes

- Guide the author from project creation through reload, scenario replay, inspection and a pinned test installation.
- Add `:checkhealth` while retaining `:Plug health`.
- Show `:Plug install` beside an unapproved local role and distinguish missing sources and invalid factories.

## Capabilities

### New Capabilities

- `plugin-authoring` — Diagnose missing approval and use help and LuaLS from an installed binary.

### Modified Capabilities

None.

## Impact

Update `src/ui/client/plug/help/topics.rs`, `src/ui/client/plug/manager_view.rs`, role recovery screens, `docs/plugins.md` and the distributed `docs/lua` definitions.

[Design](design.md) · [Requirements](specs/plugin-authoring/spec.md) · [Tasks](tasks.md)
