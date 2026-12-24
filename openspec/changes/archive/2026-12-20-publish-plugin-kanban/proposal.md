# ORB-42 · Publish the Kanban example

## Why

Authors need one complete example that goes from a notification to the right thread and back without losing a parked reply. The earlier AgentBoard demonstrates counts and Steps demonstrates local movement.

## What Changes

- Ship a read-only Lua board with two-line cards, grouped movement, filtering and reader return.
- Provide synthetic input, offline help, a guide and a temporary `--kanban` demo for changing horizontal movement by editing Lua.
- Record results from the fixture runner, Neovim and private tmux sessions.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `plugin-examples` gains a live Kanban example and a reproducible author trial.

## Impact

Examples, documentation, embedded help and tests. Keep the existing manager, public API, editor and board examples intact.
