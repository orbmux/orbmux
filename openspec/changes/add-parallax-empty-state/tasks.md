# Parallax implementation checklist

## 1. Render terminal cells

- [x] 1.1 Derive the static field from `assets/logo.svg`. Check the Braille bit order, open ring gaps, detached center and 32 × 11 silhouette against the [terminal sample](design.md#terminal-preview). Max effort **Yes** (`ultra`).
- [x] 1.2 Implement pane-local sizing and aspect correction. Test the four size cases in the design, zero-sized panes, odd dimensions and missing pixel metrics. Max effort **No** (`default`).
- [x] 1.3 Add foreground blending, 256-color mapping, dim fallback and suppression. Check light and dark palettes, unknown colors, `NO_COLOR`, `TERM=dumb` and style reset. Max effort **No** (`default`).

## 2. Integrate both empty views

- [x] 2.1 Gate the new-thread composer and first-prompt reader on real draft and conversation state. Test typing, paste, clearing, saved drafts, Ctrl+G, command selection and an incoming turn during an overlay. Max effort **Yes** (`ultra`).
- [x] 2.2 Paint padding rows only. Compare cursor, scroll position, anchors, footer and status with undecorated frames. Verify cached redraws, resize, zoom, pane isolation and removal on the first input frame. Max effort **Yes** (`ultra`).

## 3. Verify in the terminal

- [x] 3.1 Extend the `dashboard_rows`, `thread_client`, `plug_client` and `terminal_switch` tests. Run `cargo test --locked` and verify no new thread, provider call or persisted text from displaying the mark. Max effort **No** (`default`).
- [x] 3.2 Inspect an 80 × 24 standalone terminal and a 120 × 44 tmux client. Open `:ThreadNew`, erase a draft, open an empty thread with `/cd`, then send. Check styled and plain captures, repeat in `--clean`, and confirm no animation redraws during the initial wait or stale dots after input. Max effort **No** (`default`).
- [x] 3.3 Run `cargo fmt --check`, `git diff --check` and `openspec validate add-parallax-empty-state --strict`. Max effort **No** (`default`).

## 4. Loop Orbit after 10 idle seconds

- [x] 4.1 Animate the shell, belt and moon into a continuously moving ringed planet. Compare the pose and lighting on both sides of the loop and inspect color captures. Max effort **Yes** (`ultra`).
- [x] 4.2 Schedule frames only for the focused, eligible pane. Test idle timing, skipped paints, resize, focus, clearing and input in unit and tmux tests. Max effort **No** (`default`).
- [x] 4.3 Check the release build in a standalone terminal across multiple orbits, measure client CPU usage and verify that focus loss and typing stop animation without a provider turn. Max effort **No** (`default`).
