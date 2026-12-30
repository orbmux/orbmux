# ORB-71 · Evaluate Lua interactively

Start after ORB-70. Max effort **Yes** (`ultra`).

## Why

Small API experiments should be possible from inside a terminal without changing an installed plugin or sharing a composer’s private state.

## What Changes

- Distinguish `:lua` chunks and `:lua =expression` from the case-sensitive `:Lua` scratch buffer.
- Use native Vim editing with explicit line and selection evaluation.
- Expose only public context queries for visible windows and thread summaries.

## Capabilities

### New Capabilities

- `lua-console` — Evaluate a line or selection in an isolated Vim-editable scratch buffer.

### Modified Capabilities

None.

## Impact

Update command dispatch in `src/plugins/config.rs` and `src/ui/client/command_line.rs`, reuse `src/editor` and `src/ui/client/plug/buffers.rs` and give scratch evaluation its own limited Lua state.

[Design](design.md) · [Requirements](specs/lua-console/spec.md) · [Tasks](tasks.md)
