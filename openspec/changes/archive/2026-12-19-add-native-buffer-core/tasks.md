# ORB-30 · Native text buffers

Max effort **Yes** (`ultra`) for the change. The [spec](specs/text-buffer/spec.md) defines behavior and the [design](design.md) explains the implementation choices.

## 1. Multiline document and caret

- [x] 1.1 Start with a failing unit test under `src/editor`. Register the private module in `src/main.rs`, paste `界\r\ne\u{301}` between `a` and `b` and assert the resulting text and caret at (1, 1). Confirm the test fails on the missing behavior. Max effort **No** (`default`).
- [x] 1.2 Implement logical lines, grapheme positions, validated range replacement and paste normalization. Run `cargo test --locked --bin orbmux editor::` and check the first test plus cases for empty text, trailing breaks, reversed ranges and identical replacements. Max effort **Yes** (`ultra`).
- [x] 1.3 Add insertion, newline, Backspace and forward delete through the same edit operation. Test both line joins, deleting a combined accent, emoji sequences, command-like paste and no-ops at document edges. Max effort **Yes** (`ultra`).

## 2. Movement and exact reversal

- [x] 2.1 Implement horizontal and vertical motion, including a preferred display column. Verify movement across newlines, tabs, double-width glyphs and short lines with the spec examples. Max effort **Yes** (`ultra`).
- [x] 2.2 Capture byte-exact inverse edits and validate their document and order. Reverse the paste and two Backspaces from the spec and compare the original caret and text. Test combining marks joining either neighbor, out-of-order reversal, revision progression and isolation between buffers. Max effort **Yes** (`ultra`).

## 3. Integration checks

- [x] 3.1 Run `cargo test --locked --bin orbmux editor::` and confirm a nonzero test count. Run `cargo test --locked`, `cargo fmt --all -- --check` and `git diff --check`. Verify the change leaves prompt bindings, Lua APIs and daemon state untouched. Max effort **No** (`default`).
