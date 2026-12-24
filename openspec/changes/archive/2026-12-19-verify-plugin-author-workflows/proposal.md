# ORB-37 · Try the public plugin workflow

## Why

A plugin author needs to see what the public interface can build and where it gets in the way. A read-only agent board and an editable scratchpad exercise drawing, native editing and user placement in the same client.

## What Changes

- Ship a small Lua agent board that reads live counts from the canvas callback.
- Test the examples with synthetic data and in real tmux at two widths.
- Connect offline help, LuaLS and the guide, and record the findings before considering another API.

## Capabilities

### New Capabilities

- `plugin-examples` — Reproducible examples for authors working with editable and read-only views.

### Modified Capabilities

## Impact

Examples, fixtures, help, annotations, documentation and tests. Keep the existing client API, plugin manager, terminal controls and Ctrl+G behavior.
