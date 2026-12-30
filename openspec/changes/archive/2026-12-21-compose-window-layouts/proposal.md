# ORB-53 · Arrange windows

Start after ORB-52. Max effort **Yes** (`ultra`).

## Why

The existing split preferences open one view at a time. An explorer, conversation and activity panel need a layout users can resize without changing any plugin.

## What Changes

- Compose named views in nested rows and columns in user configuration. Allow fixed cell sizes and flexible space.
- Expose focus, split, resize, zoom and close through commands and user mappings. Retain the current, popup and temporary split behavior of ordinary plugin opens.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `plugin-placement` — User-defined split trees and interactive sizing.

## Impact

Extend the client pane geometry and Plug configuration parser. No tmux layout commands or new daemon resources.

[Design](design.md) · [Requirements](specs/plugin-placement/spec.md) · [Tasks](tasks.md)
