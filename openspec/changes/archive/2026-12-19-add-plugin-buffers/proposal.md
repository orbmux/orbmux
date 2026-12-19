# ORB-34 · Plugin text buffers

## Why

A plugin author needs a way to open editable notes next to a conversation without taking over the terminal. The native Vim editor now supports private prompts and can also power a client-local scratchpad.

## What Changes

- Let a Lua command request a named buffer and attach Normal mode mappings.
- Share text across panes of one client with separate cursors, modes and selections.
- Preserve notes when a view closes or a plugin reloads. Offer recovery and explicit discard from the client.
- Ship a working `:Scratch` example and a fixture report for plugin authors.

## Capabilities

### New Capabilities

- `plugin-buffers` — Named, client-local plugin documents and their editable views.

### Modified Capabilities

## Impact

The Rust client owns text and rendering. Isolated Lua callbacks stay on the plugin worker. This extends client API v1 without changing the daemon, prompt editing shortcuts or dependencies.
