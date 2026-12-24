# ORB-39 · Selectable plugin regions

## 1. Lua and offline reports

- [x] 1.1 Test and implement bounded read-only region declarations, drawing and movement by ID on the Lua worker. Max effort **Yes** (`ultra`).
- [x] 1.2 Verify initial selection, malformed layouts and compatible fixture output with `orbmux plug test`. Max effort **No** (`default`).

## 2. Client

- [x] 2.1 Render and scroll selectable regions in terminal cells. Check wide graphemes, overlapping drawings and distant targets. Max effort **Yes** (`ultra`).
- [x] 2.2 Route focused local keys with independent view state, stale result checks, diagnostics and recovery. Max effort **Yes** (`ultra`).
- [x] 2.3 Verify custom movement, resize, placements, reload and draft isolation in private tmux sessions. Max effort **Yes** (`ultra`).

## 3. Author experience

- [x] 3.1 Update the guide, LuaLS declarations and offline help with a small synthetic example. Max effort **No** (`default`).
- [x] 3.2 Run the regression suites, check formatting, update the roadmap and validate and archive OpenSpec. Max effort **No** (`default`).
