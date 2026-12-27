# ORB-81 · Load a copied plugin declaration

## Context

Open Kanban from one copied Lua file in a fresh profile. Today an author can share a complete declaration, but a recipient still has to discover the root setup call before Plug sees it.

## Decisions

1. Pass the implicit import through the same file ordering, path confinement, Lua limits and diagnostics as an explicit import. Missing directories are a valid empty profile.
2. Keep `init.lua` authoritative when present, including an empty file. Never fall back after a read or syntax error. Continue to load `plugin/*.lua` under its existing personal script rules.
3. Use a real list of specs in the example, including a declared library, a command, a key and options. A copy has no subscription or implicit dependency on the distribution.

## Verification

Compare a fresh profile with an explicit directory import. Both must produce the same review and exactly one deferred command. Repeat with the distribution repository absent.

[Milestone design](../../../docs/superpowers/specs/2026-12-27-community-plugins-design.md) · [Task index](../../../docs/tasks/community-plugins.md)
