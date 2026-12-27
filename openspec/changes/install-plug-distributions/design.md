# ORB-84 · Install ordinary configuration repositories

## Context

Review and install a Git configuration without overwriting personal files. A recipient needs the same setup the author uses, with updates isolated from personal Lua and with a chance to review every newly introduced source.

## Decisions

1. Use `orbmux plug install-distribution SOURCE` on a fresh profile to create a minimal root setup plus a personal import after review. Refuse existing root files, symlinks or conflicting profile state and print the equivalent manual declaration. Recheck before exclusive creation. Use standard `install` for declared distributions.
2. Collect only configuration through a bounded interpreter per root. Restrict local imports to that verified snapshot. Reject local checkout references, watches, path escapes, invalid Git trees and cycles. Expand nested distribution roots in dependency order, preserving sibling order and visiting an identical root once. Bound total graph size and work.
3. Use the outer distribution's lock to select tested nested revisions and matching plugin commits. When Alice imports Bob, propose Alice's tested Kanban B and show Bob's recommendation A. Fall back to the nested recommendation when the outer lock omits it. Validate source and hard requirements. A lock from a publisher supplies no approval or independent tracking preference for the recipient.
4. Present each newly introduced repository for consent before fetching it. Review resulting exact identities, dependency edges and diffs before commit. Do not execute downloaded scripts during discovery. Until ORB-85, refuse activation of unsupported interface or script content with an actionable diagnostic.
5. Add separate distribution entries to a versioned lock, holding safe sources, refs and commits. Leave existing v1 profiles readable and unchanged when no new state is required. Verify approved snapshots on startup. Keep credentials, private grants and machine paths out of portable state.

## Verification

Install the same plain repository through the shortcut and an existing setup. Compare exact revisions and review decisions. Remove network access, restart and verify that approval on one machine cannot authorize another.

[Milestone design](../../../docs/superpowers/specs/2026-12-27-community-plugins-design.md) · [Task index](../../../docs/tasks/community-plugins.md)
