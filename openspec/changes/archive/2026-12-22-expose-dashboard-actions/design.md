# ORB-59 · Drive session and thread actions

## Context

Use a custom dashboard to create a session, switch workspace and request validated actions without the default list.

## Decisions

- Return plain scoped summaries with stable owner and execution addresses. Give Lua the same safe title treatment as live regions. Allow an operator-only title field to be rendered by Rust at the view's requested location.
- Cover session and workspace browsing, creation, renaming and membership, thread creation and navigation, host selection, pairing, archive, restore and session deletion. Use existing host forms for input and validation. A command requesting the composer creates no agent or thread.
- Resolve a bound target from the original visible snapshot. Recheck scope and current identity after any wait. Require live user input for mutations. Keep the existing cancel-first deletion review and fresh confirmation on retry. Do not pass an operator token or confirmation credential into Lua.

[Architecture and constraints](../../../../docs/superpowers/specs/2026-12-21-replaceable-interfaces-design.md)
