# ORB-82 · Merge settings across configurations

## Context

Keep two distributions' compatible settings and give personal Lua final precedence. The current graph coalesces bare and identical declarations. It cannot distinguish an omitted option from a deliberate override after defaults have been filled in.

## Decisions

1. Give each configuration its own restricted environment. Preserve the order of distribution roots, then apply personal declarations last even when the local import came first. Keep existing same-root duplicate rules.
2. Merge string-keyed `opts` recursively. Replace scalars, lists, type changes and explicit empty tables. Replace supplied `cmd`, `event` and `keys` lists as units. Preserve explicit false values and apply defaults once.
3. Combine dependency edges in first-seen order. A bare dependency cannot reset an owner. `inherit = false` discards earlier settings and edges for this entry. `enabled = false` keeps a disabled node and explains blocked dependents.
4. Record each setting's winning and displaced origins without retaining extra copies of option payloads. Keep source and revision disputes outside this merge.

## Verification

Run the same inputs twice with different file creation order. Check graph order, origins and active dependencies. Existing conflicting same-root declarations must still report both files.

[Milestone design](../../../docs/superpowers/specs/2026-12-27-community-plugins-design.md) · [Task index](../../../docs/tasks/community-plugins.md)
