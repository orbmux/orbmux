# ORB-35 · Plugin canvas and named highlights

## Why

Plugin authors can open editable notes but cannot lay out text around them. A compact header, margin or agent count should fit the user's terminal theme and leave native editing intact.

## What Changes

- Allow a buffer view to supply a render callback that draws at terminal cell positions with named highlights and places its native editor in one rectangle.
- Keep drawing transient, bounded and separate from user input. Refresh it when the pane size or visible status counts change.
- Provide a working Lua example, fixture output, author documentation and terminal tests.

## Capabilities

### New Capabilities

- `plugin-canvas` — Safe per-view drawing and a native buffer region.

### Modified Capabilities

## Impact

Extends the existing Lua API v1, plugin worker, fixture runner and client renderer. Placement across panes and popups remains ORB-36. Prompt editing, Ctrl+G, the daemon and the plugin manager stay unchanged.
