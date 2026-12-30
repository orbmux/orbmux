# ORB-65 · Reload one local plugin

Start after ORB-64. Max effort **Yes** (`ultra`).

## Why

Changing one local module currently risks rebuilding unrelated views. A manual reload provides a repeatable operation for the later file watcher.

## What Changes

- Target an approved local plugin with `:Plug reload NAME`.
- Add `orb.view.define` and `orb.view.show` so named views can reload without replaying user commands.
- Stage registrations, active factories and visible draws before switching the affected group.
- Recheck source identity and trust at commit.

## Capabilities

### New Capabilities

- `plugin-reload` — Reload a changed board without resetting an unrelated plugin.

### Modified Capabilities

None.

## Impact

Extend `src/plugins/manager.rs`, `src/plugins/graph.rs`, `src/plugins/runtime/instances.rs` and client route validation. Keep existing whole-profile reload semantics.

[Design](design.md) · [Requirements](specs/plugin-reload/spec.md) · [Tasks](tasks.md)
