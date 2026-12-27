# ORB-83 · Resolve source and version conflicts explicitly

## Context

Select a repository or version deliberately and catch incompatible API requirements. Declaration order is useful for settings. Applying it to competing repositories or fixed revisions could run different code under a familiar name.

## Decisions

1. Compare the Plug name or explicit alias and normalized source. Omitted selectors are neutral. Collapse identical requirements. Different sources for one name, incompatible explicit refs or competing recommended commits need a decision.
2. Propose `resolve = true` on a personal declaration naming the source and, for disputed versions, an explicit branch, tag or commit. An imported choice is scoped to the author's own composition. Only the recipient can decide disputes between separately selected roots. Revalidate each affected consumer and exclude settings and edges from rejected sources.
3. An optional integer `api` names the required client API major. Compare it with the host version before runtime activation. An omitted value leaves normal validation intact. Never infer compatibility from a repository name.
4. Keep conflicting input out of the committed plan. Identify affected consumers and suggest a distinct alias, explicit selection or removal. Never transfer trust or private grants to a replacement. On cold start show recovery with the old lock intact. Never replay a hidden copy of prior personal Lua.

## Verification

Reverse the disputed declarations, resolve with a personal tag, then add a consumer requiring the rejected source. Compare selected identities, diagnostics, approval records and lock bytes after each step.

[Milestone design](../../../docs/superpowers/specs/2026-12-27-community-plugins-design.md) · [Task index](../../../docs/tasks/community-plugins.md)
