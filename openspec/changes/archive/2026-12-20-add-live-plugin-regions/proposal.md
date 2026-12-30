# ORB-40 · Open a live thread from a plugin view

## Why

Authors can move between synthetic cards. They need a safe way to draw the threads in a pane, open one reader, then return to the same selection and draft.

## What Changes

- Opt in to the same workspace-scoped summaries a picker receives. Bind a rectangle to a snapshot entry and refresh on metadata changes.
- Let Enter open a verified online thread and let Backspace return in reader navigation mode.
- Expose the mapping in fixtures, LuaLS, offline help and the plugin guide.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `plugin-regions` gains live thread bindings, activation and reader return.

## Impact

Client, Lua worker, fixtures and documentation. Keep the existing manager, public title projection, plain buffers, synthetic regions and Ctrl+G. Leave filtering and excerpts to ORB-41 and the published board to ORB-42.
