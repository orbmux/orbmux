# ORB-55 · Connect plugins

## Context

Wire a selection to two unrelated plugins through Lua. Pin one reader and reject stale or unauthorized updates.

## Decisions

- Use `ThreadSelected` for highlight changes, `WindowFocused` for focus transitions and `BufferChanged` for ordinary document changes. Retain `ThreadEnter` after a successful open. Carry the originating tab and window in the new event context. Preserve the v1 callback argument and deduplicated status behavior.
- Resolve calls by configured instance name within the source tab. Pass bounded plain values through a host queue. Run the export in its own state with no additional permissions from the caller. Reject cycles, impersonation, excessive depth, stale generation and a target outside the recipient's scope.
- Apply links from user configuration. Preview updates only following windows. Enter opens in the configured unpinned reader and pairs its composer to that target. Without one, open in the initiating window. Backspace restores that navigation's origin and focus.
- Track private access for the entire loaded Lua state. Reject plugin-defined data to a less privileged recipient after sensitive access, including delayed emissions and return values. Allow host-generated safe identity events. Keep user actions distinct from background messages.

[Architecture and constraints](../../../../docs/superpowers/specs/2026-12-21-replaceable-interfaces-design.md)
