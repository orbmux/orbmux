# ORB-30 · Native buffer design

## Context

The [client](../../../../src/ui/client.rs) edits many small prompts by appending to a string. The [picker query](../../../../src/ui/client/plug/query.rs) already respects grapheme boundaries during inline edits, but filters control characters and caps the query length. Neither representation covers an unrestricted multiline edit in the middle of a draft.

## Goals / Non-Goals

Keep the buffer testable in the existing Rust binary without a terminal, daemon, Lua state or external editor. This change owns the [text contract](specs/text-buffer/spec.md). Vim command parsing, grouped undo, wrapping, sending prompts and Lua exposure have separate milestones.

## Decisions

1. **Keep the document separate from the caret.** The document owns text, identity and revision. The caller supplies the editing caret, including its preferred display column. A mutation returns a new caret and, for a real change, a reversal record. Keeping the caret in the document would force every future view to share its position.
2. **Start with a UTF-8 string.** The intended documents are prompts and notes. A line index or rope can follow if measuring actual edits shows a need. Resolve logical positions against the unmodified text before applying one splice. Avoid allocating a copy of the entire document for every undo step.
3. **Measure three different things.** Edit positions count extended graphemes, storage uses byte offsets, and vertical movement counts display cells. Use the existing `unicode-segmentation` and `unicode-width` dependencies. Count a tab as four cells to match [the client layout](../../../../src/ui/layout.rs). Resolve vertical ties at the last boundary up to the target column. Keep the preferred column during vertical movement and recompute it after horizontal movement or a text change.
4. **Record exact changed bytes.** A logical inverse range can become unrepresentable when graphemes join. Record the original byte offset, removed and inserted text, and original caret. For reversal validate the originating document and latest edit, then reverse by byte range at valid UTF-8 boundaries. Recompute grapheme boundaries after each splice. Byte positions stay private to the engine.
5. **Separate revision from edit order.** Use a monotonically increasing revision for observers. Give each edit a unique identity and store its predecessor in the reversal record. After reversing an edit, restore the predecessor as the latest edit while increasing the revision. Comparing a record only to the current revision would break the second undo. A new edit after reversal gets a fresh identity.

## Risks / Trade-offs

- Rescanning a long line costs time. Start with straightforward code and keep the storage private so it can change independently of the tests.
- A character inserted next to a combining mark can join the next grapheme. Test edits on both sides of the caret and compare the restored bytes without normalizing Unicode.
- The module has no interactive consumer until later tasks. Keep it private, with no global changes to input handling or crate-wide warning suppression.

## Delivery

Exercise the first edit and its reversal in binary unit tests. Run the existing suite for regressions. There is no data migration. Removing the private module and its declaration rolls this change back.
