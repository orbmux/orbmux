# ORB-58 · Grant draft access

## Context

Let a trusted formatter edit a selection as one undo step. Deny a send without a separate grant and revoke access live.

## Decisions

- Show plugin identity, source revision, target and operations in a host-owned grant review. Include dependency code running in that state. Limit grants to this loaded instance and client. Revalidate each use. Reload, replacement, revocation and scope loss invalidate access and pending replies.
- Use revision-bound handles. Gate text and selection reads independently from writes. Write-only callbacks get no previous content. Validate grapheme boundaries and apply successful batches as a single undo group. Keep raw input and registers private.
- Only a foreground command or key action with explicit submit permission may request an ordinary send of a specific draft revision. Reject indirect calls from events, exports and renderers. Require the host's own fresh decision for answers, approval, result acceptance, interruption and destructive operations.
- After private access, treat the entire Lua state and retained data as restricted. Reject arbitrary outbound payloads to recipients lacking equivalent access. Never expose raw errors from a sensitive callback. Revocation unloads the affected state. Explain that trusted code may remember text while loaded.

[Architecture and constraints](../../../../docs/superpowers/specs/2026-12-21-replaceable-interfaces-design.md)
