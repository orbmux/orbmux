# ORB-31 · Vim command design

## Context

The buffer accepts half-open ranges between graphemes and supplies exact reversal records. A Normal cursor points at a grapheme, while Insert uses the boundary before the next character. Views must be able to share text without sharing unfinished commands.

## Goals / Non-Goals

Exercise complete key sequences against the native buffer. Preserve the existing composer, including Ctrl+G. Defer grouped undo, redo and put to ORB-32 and terminal key translation to ORB-33. Ex commands, macros, indentation rules and full Vim compatibility are outside this subset.

## Decisions

1. **Separate input from the terminal.** Feed one typed character, editing key or paste event to a view at a time. Store only the prefix needed to resolve the command, so Escape can discard it immediately.
2. **Resolve before editing.** Motions supply a destination. Operators distinguish exclusive, inclusive and linewise ranges. Convert an inclusive Visual selection to a half-open range once, after ordering its endpoints. A change replaces the range and stays at the insertion boundary.
3. **Preserve line shape.** A final-line delete may consume the preceding break. The captured line still starts at column zero and includes a logical line terminator for later put. Keep this value on the buffer so views of unrelated prompts cannot share it.
4. **Reuse buffer operations.** Use the existing display widths, grapheme positions, literal paste and reversal records. Cap motion work at the available text, even when count arithmetic saturates.
5. **Follow clean Neovim for line jumps.** Preserve the preferred column for `gg` and `G`. Enter goes to the first nonblank on the destination line. A blocked motion cancels its pending operator, so `2dd` on the last line preserves the text.

## Risks / Trade-offs

- Vim has exceptions for commands such as `cw`, `dw` at a line break and `dd` at the end of a buffer. Check representative sequences in clean Neovim and record expected text and positions in Rust tests.
- A stale prefix must never turn a later key or paste into an unintended deletion. Exercise cancellation, unknown input, independent views and oversized counts.
- This milestone has no user-facing bindings. The unit tests are the executable examples until the composer is connected.
- Word boundaries use Unicode character classes and grapheme widths. Adjacent scripts can group differently from Neovim. Counts apply to motions and operators. Repeating an entire Insert session with a count is outside this subset.

## Verification

Run `cargo test --locked --bin orbmux editor::vim::` for the permanent regression cases. During development a temporary harness compared the resulting text, cursor, register text and register type with clean headless Neovim 0.13 on 40,000 Normal and 40,000 Visual cases using ASCII text. Both samples matched. The Visual comparison sent the operator separately after a complete motion because a blocked motion stops the rest of a single `:normal!` command. Counts stayed with their command. A separate randomized check exercised 20,000 Unicode input sequences for valid caret positions and revision changes.
