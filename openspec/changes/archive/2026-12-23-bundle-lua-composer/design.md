# ORB-62 · Replace the composer

## Context

Use a different composer with the same private editor, submit once to the intended target and disable all bundled roles.

## Decisions

- Let a Lua view allocate space around the private editor and request standard host controls. Keep the caret and destination visible on small terminals. Default to existing typing behavior. Offer the native Vim engine only when deliberately selected. Keep F3 unbound.
- Route prompt, reply and answer input to Rust. Ctrl+G retains existing external editor selection, handoff, context and validation. Apply a successful edit only to the same draft. No control or view change implies send, park or queue.
- Use the exact original thread, session, provider and request where applicable. Host-owned user submission stays available to an ungranted presenter. Check plugin-initiated operations through ORB-58. Keep command completion, F2, F5, Esc and literal paste in their current contexts as amended by ORB-57.
- Exercise the bundled and custom composers with both readers. Prevent implicit creation of any disabled role, even for restore, a failed reload or an editor return.

[Architecture and constraints](../../../../docs/superpowers/specs/2026-12-21-replaceable-interfaces-design.md)
