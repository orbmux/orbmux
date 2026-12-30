# ORB-39 · Movement inside a custom view

## Context

The current canvas always includes the native editor. [The approved design](../../../../docs/superpowers/specs/2026-12-20-interactive-plugin-views-design.md) also needs a full drawing area for a plugin whose cursor selects a logical item.

## Goals / Non-Goals

Prove plugin-directed movement with synthetic content. Preserve the existing buffer store, placement, tmux and Ctrl+G. Leave live data, reader actions, search and publishing a Kanban plugin to their own changes.

## Decisions

- Open an `editable = false` buffer with `orb.view.open(buf, { regions = function(canvas) ... end })`. This replaces the ordinary render callback for this view. The native document is the fallback. Use `canvas:text` for drawing and `canvas:region(id, row, column, width, height, highlight?)` to register a selectable rectangle. The call returns whether it is selected. Its active highlight defaults to `Visual`.
- Use one-based logical cells up to 65,535 on each axis. Allow at most 256 non-overlapping rectangles with distinct nonblank, control-free UTF-8 IDs of up to 128 bytes. Keep the existing 256 drawing and 64 KiB text limits. Avoid allocating the whole logical grid.
- Use `orb.keymap.set` before opening. In region mode a mapping receives `{ selected, regions, width, height }` and returns an existing ID or nil to stay. Give Lua a fresh copy. Draw again after movement. Never run either callback as a command. Reserve `q`, `:` and prefix handling. Preserve native Vim behavior outside this mode.
- A view owns its last good layout, selection, scroll and pending request. Initially select the first registered item. On redraw retain only the same ID. Scroll just enough on both axes to reveal it, anchoring oversized items at the top left. Use the existing worker with panel identity and revision checks. Coalesce redraws and queue up to 64 mapped keys per view. Submit one at a time against the last accepted layout. Discard outdated moves and queued keys on resize or loss of focus. Keep diagnostics and recovery available on errors.
- Report the initial layout in an optional `regions` object on the existing buffer fixture report. Keep callbacks local to the same worker and generation.

## Risks / Trade-offs

Bounds prevent a distant rectangle from consuming memory proportional to its position. Detect intersections in the bounded set. Clip wide characters at viewport edges and keep control sequences out of the terminal. Check placement, reload and isolation with real tmux.
