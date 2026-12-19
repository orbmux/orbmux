# ORB-34 · Plugin buffers

## 1. Lua interface

- [x] 1.1 Test and implement named declarations, opaque handles, local mappings and bounded callback dispatch. Max effort **Yes** (`ultra`).
- [x] 1.2 Add the scratchpad plugin and verify its offline fixture report. Max effort **No** (`default`).

## 2. Shared native editing

- [x] 2.1 Preserve peer cursors and selections across Unicode edits, mapping changes, undo and redo. Max effort **Yes** (`ultra`).
- [x] 2.2 Integrate pane-local input and rendering with independent views of shared client-owned documents. Max effort **Yes** (`ultra`).
- [x] 2.3 Invalidate stale callbacks on reload and support recovery and confirmed discard. Max effort **Yes** (`ultra`).

## 3. Verification

- [x] 3.1 Exercise scratchpad editing, isolation, navigation, reload and recovery in real tmux. Max effort **Yes** (`ultra`).
- [x] 3.2 Document the API, verify the Rust suites and validate and archive OpenSpec. Max effort **No** (`default`).
