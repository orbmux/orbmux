# ORB-32 · History and put design

## Context

The buffer already returns reversible byte splices. A Vim view interprets commands and owns its cursor and pending keys. A buffer owns its unnamed register and must retain history even if a view goes away.

## Goals / Non-Goals

Implement the in-memory commands in the native engine. Terminal key translation, prompt integration, named registers, clipboard synchronization, persistent undo and undo trees are outside this change. Ctrl+G stays with the existing external editor.

## Decisions

1. **Keep a linear history per buffer.** Retain up to 100 whole steps. A new edit removes the redo branch. A view can extend its Insert group only if the buffer, revision and history position have stayed unchanged. Record traversal separately because two undos can leave the text unchanged. Direct edits and raw reversals invalidate stale history before it can replay.
2. **Replay bytes.** Reuse the exact changed bytes, including splices inside a newly merged grapheme. Combine typed text into one splice. If an edit extends outside the existing splice, reconstruct just the affected span by reversing both edits in a temporary string. A counted undo or redo returns one reversal record and advances the revision once if the text changed.
3. **Preserve the register.** Replay saved changes directly. Running commands again could read or overwrite a later yank. Build the whole put before replacing text and check count arithmetic before allocating.
4. **Separate paste and put.** Paste accepts external literal input. Put reads the buffer's private register and respects linewise or characterwise shape.
5. **Remember the editing position.** Undo restores the original Normal cursor or Visual anchor. Redo restores the completed edit cursor, which can differ from Neovim after appending text. Keep both positions separate from the Insert boundary.

## Risks / Trade-offs

- Indefinite history would retain old prompts. Evict whole steps and test at the retention boundary.
- A huge repeated put can exhaust memory. Limit count expansion to 8 MiB while permitting a single copy of an existing capture.
- Multiple views can hold older cursor positions. Clamp an idle view's cursor and Visual anchor to valid positions on its next input. Tracking positions through edits in other windows belongs to the later multi-view work.

## Verification

The permanent Rust tests cover grouped Insert, changing operators, register shape, replay across merged graphemes and history shared between views. A temporary harness also checked 30,000 ASCII puts against clean Neovim 0.13. It compared text, cursor and register across Normal and Visual mode. A separate check undid and redid 20,000 randomized Unicode command sequences and compared the exact text at both ends.
