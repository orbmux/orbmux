# ORB-36 · User-controlled plugin placement

## 1. User preferences

- [x] 1.1 Test and implement bounded placement rules in init.lua with safe reload and clean-mode behavior. Max effort **Yes** (`ultra`).

## 2. Layout and lifecycle

- [x] 2.1 Render pane-local popups with themed borders, a translated cursor and a small-terminal fallback. Max effort **Yes** (`ultra`).
- [x] 2.2 Route buffer opens into native splits, preserve callback ownership, and restore the original layout on dismissal. Max effort **Yes** (`ultra`).
- [x] 2.3 Integrate placement with editor input, redraw, reload, focus, zoom and recovery. Max effort **Yes** (`ultra`).

## 3. Verification

- [x] 3.1 Verify the same plugin across placements and resizes, including remapped prefixes and unsent drafts, in real tmux. Max effort **Yes** (`ultra`).
- [x] 3.2 Publish configuration examples and offline help, run the suites and archive OpenSpec. Max effort **No** (`default`).
