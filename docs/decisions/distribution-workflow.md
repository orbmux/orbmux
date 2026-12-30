# ORB-91 · Can a profile travel without its local permissions?

**Yes.** On 2026-12-27 two isolated runs reproduced the same plugin and
distribution revisions. Both recipients reviewed fresh approvals. Personal
Lua stayed byte-identical across accepted updates, restore and rollback.
Keep the [single-file and full setup paths](../distribution-sharing.md)
together in the installed guide.

## Repeat the exercise

From the repository root, with the locked Rust dependencies already cached,
run the [verification script](../../tests/verify_distributions.py).

```sh
python3 tests/verify_distributions.py
```

It builds the integration binaries with Cargo offline, then runs seven suites
twice. Each pass gets a fresh home and temporary directory. The fixtures use
private tmux sockets, synthetic workers, loopback connections and local Git
upload-pack processes. The runner passes no account tokens or live provider
settings. It compares the two structured reports, including the ordered fetch
log, and exits on a failed check or differing report.

The Orbmux binary came from commit `9139452` with the ORB-91 tests added.
The tools were Rust and Cargo 1.98.0, Git 2.56.1, tmux 3.8a and Python 3.14.10.
The two passes each ran 90 tests. The four targeted suites also passed when
run separately.

```sh
cargo test --locked --test plug_sharing --test interface_replacement --test terminal_switch --test plugin_draft_isolation
cargo test --locked
openspec validate --all --strict --no-interactive
```

## Observed selections

The [copied board](../../tests/plug_distributions/guide.rs) opened through
both `:Kanban` and the prefix followed by `K`. Its complete fetch log was
`bob/base`, then `team/kanban`. Alice's configuration had no available
revision. The [full demo](../../tests/plug_distributions/demo.rs) added
`alice/setup` as its first fetch.

The [composed workflow](../../tests/plug_distributions/workflow.rs) uses
fixed commit dates. The table shows abbreviated Git IDs from both runs.
The runner prints the full IDs.

| Repository | Revisions in order | Observed choice |
| --- | --- | --- |
| Kanban | A `5f58b36c`, B `e3894260`, C `18a23328`, D `e996df28`, E `3ecae985` | Alice alone selected B over Bob's A. A named update selected C. Sync advanced to D. A second profile restored D, advanced to E and rolled back to D. |
| Alice | `781e1cd8`, `38cb4b8b`, `bc47c74c` | Updating the board left Alice unchanged. Sync applied the middle revision. Rollback returned to that revision. |
| Bob | `5360f207`, `b9102342` | The restored profile used the earlier revision even after the branch advanced. |

Selecting Alice and Bob directly exposed the competing recommendations.
Plug blocked installation before another plugin fetch. A personal
`resolve = true` and `branch = "main"` settled the choice. The title came
from the personal file, `inherit = false` replaced the tools configuration
and the disabled command stayed unavailable.

Each composed run recorded **20 local fetches**, **four fresh approvals**
and **five deferred Kanban activations** in the order C, D, D, E, D.
The recipient approved two distribution snapshots and two plugin snapshots.
An initial check counted three plugin names. The disabled alias and the
active tool share one source and commit, so the final check compares the
four approved identities against the selected revisions.
Cancellation and an edit during confirmation preserved the installed lock
and approvals. The stale review also preserved the concurrent edit. The
recipient copied only personal Lua and the lock. Rollback required no fetch.

## Terminal and draft checks

The [interface trials](../../tests/distribution_interfaces.rs) used a separate
pair of script-based distributions. Each recipient restored after both
branches moved, accepted an update and rolled back to the original lock
before starting offline.

At both **50 and 120 columns**, Ctrl+A followed by `a` returned to the
exact original tmux pane. Ctrl+G accepted the successful editor result and
kept that text after an editor exited with status 1. A bad layout left
the previous reader available. Closing the terminal and restarting the
service preserved the draft. Confirming `:DraftDiscard` cleared it in
both normal and clean clients. No turn was sent. The private marker was
absent from public status, list, health and clean dashboard output.

The [two-client update test](../../tests/plug_update_runtime.rs) also rejected
a first draw at one width while the other client adopted the new revision.
Revoking the old approval retired the old commands.

## Limits

These checks use local repositories and a scripted editor. They do not
measure remote hosting availability, real provider behavior or independent
author usability. The [ORB-80 author trial](../tasks/plugin-development.md)
remains separate. No repositories were published.
