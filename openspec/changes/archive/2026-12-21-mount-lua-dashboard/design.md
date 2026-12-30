# ORB-52 · Open a Lua dashboard

## Context

Start in a configured Lua view, open a waiting thread and return to the same selection with zero default dashboard instances.

## Decisions

- Start at `src/ui/client.rs` and `src/ui/client/panes.rs`. Move refresh, workspace, last-session validation and navigation outside the list presenter. A window can host a registered root without constructing the default list, even for one frame.
- Resolve the user-selected plugin identity and local view name at startup through Plug's normal approval and dependency checks. Let a factory describe a buffer or live region view. Rust mounts it. Keep `orb.view.open` restricted to existing command and key contexts.
- Bind the factory result to its window and plugin generation. Use the existing verified region activation. Keep the root's filter, selection, scroll and return point while a reader is open.
- Give explicit thread targets and `--clean` priority. Preserve a working view on failed reload. A failed initial root shows a host error with reload, clean-start guidance and a way back to tmux.

[Architecture and constraints](../../../../docs/superpowers/specs/2026-12-21-replaceable-interfaces-design.md)
