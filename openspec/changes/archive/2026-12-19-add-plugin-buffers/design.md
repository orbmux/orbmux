# ORB-34 · Plugin buffers

## Context

One Lua worker serves all panes of a client. Plugin instances can be replaced or retained on reload. The client already owns a Vim engine and a terminal-safe viewport.

## Goals / Non-Goals

Provide a usable scratchpad in the invoking pane with local callbacks, shared edits, independent views and recovery. Leave custom drawing and user-configured placement to ORB-35 and ORB-36. Keep notes in memory.

## Decisions

- A command creates an opaque, invocation-scoped declaration with a name, initial text and local key callbacks. Opening it sends plain metadata. Callbacks remain with their VM and are released like panel callbacks.
- Index Rust documents by plugin name, source and buffer name within one client. Each open pane has its own Vim view. Map peer positions through the actual byte splice and snap to grapheme boundaries.
- An idle Normal mapping receives a bounded snapshot of the current logical line and cursor. Returning text requests a line replacement. Check the original pane, generation, view and revision before applying it as one undo step.
- Use Normal `q` to close and `:` for commands. On reload detach mappings from live documents. The client-owned `:Plug buffers` list can recover notes and confirm discard even if a plugin disappears.

## Risks / Trade-offs

- A plugin may keep a stale handle or generate excessive declarations. Validate types, lifetime and allocation limits at the Lua boundary.
- A reload may retain a previous VM. Scope mappings to the current view and invalidate them on each reload.
- A user may be composing in a neighboring pane. Route only explicit local keys to the worker and test prompt isolation in tmux.
