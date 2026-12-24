# ORB-40 · Live region views

## Context

The [interactive view design](../../../../docs/superpowers/specs/2026-12-20-interactive-plugin-views-design.md) calls for Lua-controlled layout and movement with client-owned reader navigation. ORB-39 already supplies per-view selections, layout revisions and scrolling.

## Goals / Non-Goals

Support a live set of selectable threads and a reliable path back. Keep drafts and conversation bodies out of callbacks. Keep the existing examples and defer search, grants and a published Kanban board.

## Decisions

- `orb.view.open(buf, { regions = draw, threads = true })` supplies `draw(canvas, threads)` and `view.threads` for local mappings. Each table is a copy of the same pane summaries. Static views keep their old signatures.
- `canvas:thread(index, row, column, width, height, highlight?)` looks up a one-based entry in Rust. Its ID is the full host/thread address. Each bound item reports its index as `thread`. Live views reserve slash in unbound IDs to keep identities disjoint.
- Invalidate layout and queued input on any summary change, including order, labels and connection state. Retain the last selected ID through reflow. Empty or missing selections stay cleared. A failed redraw cannot authorize an open.
- Enter belongs to the client. Load the selected reader asynchronously, verify its full address, online status, fresh workspace list and active view before showing it. Cancel pending work on changes to focus, dimensions, snapshot, selection or plugin lifetime. Never defer Enter to a future layout.
- Suspend the view in its own pane while reading. Restore the original reader or dashboard and view on Backspace in navigation mode. Keep the split return path and the reader draft cache independent. Reload retires callbacks and preserves access to the underlying document.

## Risks / Trade-offs

A changed catalog can require another Enter. This avoids opening a replacement target. A removed item stays unselected even if its ID reappears. The existing bounded layout and Lua execution limits apply.
