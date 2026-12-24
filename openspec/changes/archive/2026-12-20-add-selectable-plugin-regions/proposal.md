# ORB-39 · Navigate selectable regions in a read-only plugin view

## Why

AgentBoard can draw in a pane, but its read-only view cannot select a row or move between cards. Plugin authors need to control spatial navigation without editing a document or taking control of the terminal.

## What Changes

- Let a read-only view opt into an ordered layout of named rectangles and text in terminal cells.
- Give Lua local keys that choose a region by ID. Give each view independent selection and scrolling.
- Keep ordinary buffer and canvas behavior and the user's placement settings. Add offline layout inspection, types, help and synthetic terminal tests.

## Capabilities

### New Capabilities

- `plugin-regions` covers selectable rows and multiline cards, movement and view lifetime.

### Modified Capabilities

- `plugin-buffers` distinguishes the native text viewport from the selectable layout a read-only view can opt into.

## Impact

Client, Lua worker, fixture runner, documentation and tests. The daemon, thread data and composer keep their current behavior. Live thread activation, filtering and the published Kanban example follow in ORB-40 through ORB-42.
