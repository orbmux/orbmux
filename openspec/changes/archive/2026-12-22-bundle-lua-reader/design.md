# ORB-61 · Replace the reader

## Context

Read a streaming conversation, review a specific result and return to the selected card using either reader.

## Decisions

- Give the view stable entry identities within the thread, anchors, kinds, ordering and invalidation on stream revisions. A public host-rendered region can display live content without giving the callback the bytes. Keep position when reading older messages. Follow the tail only when already at the bottom.
- Use a distinct revocable reader permission for the active address. Return only verified started prompts, completed ordinary agent messages and submitted results. Keep streaming partials, tool output, approvals, request text and answers in Rust-rendered fields. Omit private reasoning, drafts, queued text and credentials.
- Use the existing host controls for review, questions, approvals, interruption, provider commands, Autopilot and archive. Bind the exact turn, request or result being displayed to the final host decision. Recheck after refresh. A stale selection never falls through to a newer decision.
- Preserve pinned readers, per-window scroll, direct targets and Backspace. Exercise both the bundled and a custom implementation with a separately selected dashboard.

[Architecture and constraints](../../../../docs/superpowers/specs/2026-12-21-replaceable-interfaces-design.md)
