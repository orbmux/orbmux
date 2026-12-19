# ORB-31 · Native Vim commands

## 1. View input

- [x] 1.1 Test and implement Normal and Insert modes, insertion commands, logical editing keys and literal paste. Max effort **Yes** (`ultra`).
- [x] 1.2 Test cancellable counts, operator prefixes, pending `g` and per-view isolation. Max effort **Yes** (`ultra`).

## 2. Motions and operators

- [x] 2.1 Resolve grapheme, column, word and line motions. Check punctuation, Unicode, blank lines, large counts and Neovim examples. Max effort **Yes** (`ultra`).
- [x] 2.2 Resolve counted `x d c y` commands and doubled operators. Check final lines, captured text, buffer isolation and exact reversal. Max effort **Yes** (`ultra`).
- [x] 2.3 Implement characterwise Visual mode, forward and backward selections, paste and operators. Max effort **Yes** (`ultra`).

## 3. Verification

- [x] 3.1 Run focused Rust tests, existing Ctrl+G checks, `cargo test --locked`, formatting, whitespace and strict OpenSpec validation. Confirm the composer and terminal remain unchanged. Max effort **No** (`default`).
