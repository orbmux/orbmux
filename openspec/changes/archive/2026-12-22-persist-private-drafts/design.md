# ORB-57 · Recover shared drafts

## Context

Edit a reply in two windows, restart and recover the text and caret. Keep conflicting edits and preserve Ctrl+G.

## Decisions

- Use an operator-local store keyed by local orb identity, owning session, execution host, thread and draft kind. Include turn and request for answers. Use an independent ID and intended placement for an uncreated prompt. Keep provider and host choices. Never infer identity from a title or a row.
- Use atomic, owner-only, revision-checked writes. Save edits automatically and flush before leaving a target. Preserve both versions on a competing write. A storage error keeps the dirty text in memory with a visible retry path. Rebuild view positions on reopen and keep undo memory-only.
- Restore the matching draft on reopening its composer. Offer a private `:Drafts` list for uncreated prompts, conflicts and stale answers. Let the user recover or discard them without navigating to a replacement target. Keep the list out of plugin search and events.
- Esc in a picker still dismisses the picker. In a Vim-enabled composer respect mode changes first. On composer exit detach only the current view. Make `:DraftDiscard` a host command identifying the draft and revision. Confirm before erasing shared text, undo and recovery, then invalidate stale writes. Preserve already parked daemon records and independent external drafts.
- Only a confirmed park or send can transfer or consume the corresponding revision. A stale target, failed send or ambiguous acknowledgement preserves recoverable text with status and no replay. Do not recover a resolved answer into another request.
- Keep Ctrl+G's terminal handoff, editor detection, prompt context and review behavior. Apply only a successful edit to the originating revision. Resolve concurrent changes without overwriting either copy.

[Architecture and constraints](../../../../docs/superpowers/specs/2026-12-21-replaceable-interfaces-design.md)
