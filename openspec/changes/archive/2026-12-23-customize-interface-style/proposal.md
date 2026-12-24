# ORB-63 · Style views and map keys

Start after ORB-62. Max effort **No** (`default`).

## Why

Two users of the same view may want different colors, keybindings and status information. Updating the plugin should preserve those choices.

## What Changes

- Allow named highlight overrides, status line composition and per-view key overrides through user Lua configuration.
- Expose the active binding and configuration errors through existing help and Plug diagnostics.

## Capabilities

### New Capabilities

- `interface-customization` — User overrides for terminal highlights, status lines and local mappings.

### Modified Capabilities

None.

## Impact

Build on the theme resolver, canvas clipping, status formatter and key routing. Preserve default terminal styles, existing mappings and input isolation.

[Design](design.md) · [Requirements](specs/interface-customization/spec.md) · [Tasks](tasks.md)
