# ORB-32 · Grouped undo, redo and put

## 1. History

- [x] 1.1 Test and implement reversible buffer-local history with bounded retention, monotonic revisions and exact Unicode replay. Max effort **Yes** (`ultra`).
- [x] 1.2 Group Insert, change and open-line edits, separate paste, and verify cursor restoration, interleaved views and raw reversals. Max effort **Yes** (`ultra`).
- [x] 1.3 Add Normal `u` and Ctrl+R, including counts, cancellation, no-ops, register preservation and redo invalidation. Max effort **Yes** (`ultra`).

## 2. Register puts

- [x] 2.1 Test and implement `p` and `P` with counts, both register shapes, Visual replacement and bounded expansion. Max effort **Yes** (`ultra`).
- [x] 2.2 Verify each put is one undo step and redo uses the saved text after a new yank. Max effort **Yes** (`ultra`).

## 3. Verification

- [x] 3.1 Run focused editor and Ctrl+G checks, `cargo test --locked`, formatting, whitespace and strict OpenSpec validation. Confirm the composer and terminal remain unchanged. Max effort **No** (`default`).
