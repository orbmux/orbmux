# ORB-95 · Return to waiting work after a Wayland alert

Start after ORB-93. Max effort **Yes** (`ultra`).

## Why

An operator writing code wants an alert even when the dashboard is closed. An alert should leave the editor focused until the operator chooses to switch.

## What Changes

Provide the optional external watcher and a replaceable distribution attachment policy. Document ordinary terminal use and the existing tmux switch.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `daily-workspace` — Receive an optional alert, switch deliberately and return to the same draft or editor pane.

## Impact

Reuse the public events subscription and the reviewed attachment script. Keep the helper independent of client Lua, tmux and the distribution install process.

[Design](design.md) · [Requirements](specs/daily-workspace/spec.md) · [Tasks](tasks.md)
