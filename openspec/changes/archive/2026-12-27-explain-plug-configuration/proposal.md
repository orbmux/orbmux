# ORB-86 · Explain the effective configuration

Start after ORB-85. Max effort **No** (`default`).

## Why

A setting can come from several distributions and personal Lua. Users need to find the winning file and understand why an update is blocked.

## What Changes

- Offer `:Plug explain NAME` and the matching `orbmux plug explain NAME` disk report.
- Show origins, revisions, dependency paths, overridden fields and compatibility failures using bounded, read-only output.

## Capabilities

### New Capabilities

- `plug-configuration-inspection` — Trace a setting or conflict to the file that supplied it without loading the plugin.

### Modified Capabilities

None.

## Impact

Reuse resolver metadata in `src/plugins/manager.rs`, `src/plugins/cli.rs` and `src/ui/client/plug/manager_view.rs`. Extend command completion, health and offline help.

[Design](design.md) · [Requirements](specs/plug-configuration-inspection/spec.md) · [Tasks](tasks.md)
