# ORB-67 · Watch approved local sources

## Context

Save in any editor and see one safe refresh or an actionable error. An editor save may produce several filesystem events. Authors need one predictable refresh without restarting a client or approving a different directory.

## Decisions

- Offer `:Plug dev NAME`, `:Plug dev NAME off` and local `dev = true`. The session override wins until exit. A watch requires an approved local directory and stops on disable, revocation or trust change.
- Watch Lua sources and modules inside the reviewed root. Coalesce editor rename bursts, include create and delete, ignore temporary and unrelated paths, and discard stale candidates when a newer edit arrives.
- Reuse named reload and expose watch status and errors in health. Never fetch, approve, start agents or follow a replaced root on save. Keep manual retry available if the watcher fails.

## Verification

Test save-in-place, temporary rename, create, delete and rapid saves with a controllable clock. Assert one activation for a stable edit. Exercise a broken save, a newer edit during staging and a lost approval. Confirm the latest safe view and no automatic trust change.

[Milestone design](../../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../../docs/tasks/plugin-development.md)
