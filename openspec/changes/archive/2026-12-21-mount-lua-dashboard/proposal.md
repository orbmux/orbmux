# ORB-52 · Open a Lua dashboard

Start after ORB-51. Max effort **Yes** (`ultra`).

## Why

A Kanban board can open over an existing screen today. A user who chooses that board as their home wants to see it on the first frame and come back to it after reading a reply.

## What Changes

- Let a personal or installed plugin register a named dashboard view. Let the user select it in Plug configuration.
- Supply current workspace data without mounting the built-in list. Reuse normal thread activation, return navigation and tmux switching.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `plugin-placement` — An optional Lua view as the dashboard at entry and on return.

## Impact

Separate window services from dashboard presentation in the client. Extend Plug declarations, the public Lua API and fixtures. Retain the current default for unconfigured clients until ORB-60.

[Design](design.md) · [Requirements](specs/plugin-placement/spec.md) · [Tasks](tasks.md)
