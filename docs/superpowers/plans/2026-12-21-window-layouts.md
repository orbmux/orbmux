# Window layouts implementation plan

> **For agentic workers** — Use subagent-driven development and follow the ORB-53 OpenSpec checklist.

**Goal** — Arrange named views in nested rows and columns, resize them from the keyboard, and recover the same windows when the terminal expands.

**Architecture** — Plug validates the whole declaration and prepares the named factories before replacing a generation. Rust matches stable window identities to the split tree, gives each window its own input and view state, and renders into the existing terminal.

**Tech stack** — Rust 2024, mlua, Crossterm and private tmux fixtures.

**Spec** — [ORB-53](../../../openspec/changes/archive/2026-12-21-compose-window-layouts/specs/plugin-placement/spec.md) and [design](../specs/2026-12-21-replaceable-interfaces-design.md).

## Global constraints

Preserve the ORB-52 dashboard, ordinary plugin placements, explicit readers, clean mode, Ctrl+G, tmux handoff, private drafts and existing permission checks. Geometry changes stay in this client.

## Review focus

- A bad declaration or unavailable factory keeps the last working tree.
- A late draw cannot run in a replacement just because its name or position matches.
- Shrinking and zooming keep the selected window, editor mode and visible selection.
- User mappings follow the effective prefix and preserve reserved shortcuts.
- An ordinary popup or temporary split returns to the original view.

## 1. Declare layouts and commands · Max effort Yes (`ultra`)

- [x] Add failing parser, activation and rollback tests under `src/plugins/config/` and `src/plugins/runtime/tests.rs`.
- [x] Parse `plug.layout` into `config::Layout` with a named focus, fixed or flexible children and user keys. Parse the same arguments through `WindowAction::parse(&str)` for commands and keys.
- [x] Validate all factories in the candidate generation. Route `Job::Window(Route, String)` to its named leaf using the existing dashboard reply. Run `cargo test --locked --bin orbmux plugins::`.

## 2. Preserve windows while resizing · Max effort Yes (`ultra`)

- [x] Test fixed and flexible groups, odd widths, undersized terminals and sibling removal in `src/ui/client/panes.rs` and its modules.
- [x] Implement `Panes::install`, `focus_named` and `resize`. Keep the tree independent of the current pane rectangles and use stable IDs for split returns.
- [x] Bind each named factory in `src/ui/client/plug/dashboard.rs` and route `:Window` and prefix mappings through the same actions. Reuse scoped snapshots, Vim buffers and reader state.

## 3. Verify in tmux · Max effort Yes (`ultra`)

- [x] Exercise two plugins, remapped keys, shrink, zoom, restore, close, reload failure and reader bypass in `tests/window_layouts.rs`.
- [x] Run `cargo test --locked --test window_layouts --test plugin_placement --test plugin_buffers --test terminal_switch`.

## 4. Publish and archive · Max effort No (`default`)

- [x] Document a runnable nested layout, sizing rules and commands in `docs/plugins.md` and offline help.
- [x] Run `cargo test --locked` and `openspec validate compose-window-layouts --strict`. Archive ORB-53, refresh roadmap links and validate all specs.

## Reproduce the layout

1. Run `python3 examples/dashboard_demo.py --layout` in a terminal at least 57 columns wide and 19 rows tall. The script uses a temporary profile.
2. Use your prefix then `L` to edit notes, `J` to focus activity and `H` to return to the thread list. Use `:Window zoom` twice, then shrink and expand the terminal. The selected thread and edits remain in place.
3. Run `cargo test --locked --test window_layouts` for the private tmux cases, including a remapped prefix, failed reload, pending render, parked reply and preview revocation.
