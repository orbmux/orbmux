# Plugin development and storage

**ORB-65 through ORB-79 are complete.** [Resolve competing edits](../plugins.md#resolve-competing-edits), [edit shared records offline](../plugins.md#edit-shared-records-offline), [follow shared changes](../plugins.md#follow-shared-changes), [open a shared storage view](../plugins.md#open-a-shared-storage-view), [save local preferences](../plugins.md#save-local-preferences), [follow the offline guide](../plugin-authoring.md), [check plugin health](../plugins.md#check-plugin-health), [generate a plugin](../plugins.md#generate-a-local-plugin), [reload one approved local plugin](../plugins.md#reload-one-local-plugin), [preserve each view’s state](../plugins.md#keep-collapsed-columns-across-reload), [watch for saves](../plugins.md#watch-a-local-plugin), [replay an agent scenario](../plugins.md#replay-a-question-and-a-reconnect), [trace a key to its Lua registration](../plugins.md#trace-a-key-to-its-lua-registration), [try Lua in the client](../plugins.md#try-lua-in-the-client) or [debug a live plugin](../plugins.md#debug-a-live-plugin). The [ORB-80 automated trial](../decisions/plugin-author-trial.md) passed at 50 and 120 columns. The independent author and second operator still need to verify the workflow with a published revision.

Each task links to its proposal, implementation checklist and acceptance scenarios. **Yes** recommends maximum reasoning effort (`ultra`). **No** recommends the usual effort (`default`). Each checklist also marks the effort for individual steps.

The phases give a suggested order. After ORB-69, project generation can proceed alongside debugging. After ORB-72, storage can proceed while the author guide is finished. ORB-80 needs both the guide and the complete offline workflow.

## Save and reload

| Task | Acceptance scenarios | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-65 · Reload one local plugin · Complete](../../openspec/changes/archive/2026-12-23-reload-local-plugins/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-23-reload-local-plugins/tasks.md) | [Reload a changed board without resetting an unrelated plugin.](../../openspec/changes/archive/2026-12-23-reload-local-plugins/specs/plugin-reload/spec.md) | ORB-64 | **Yes** (`ultra`) |
| [ORB-66 · Carry state through reload · Complete](../../openspec/changes/archive/2026-12-23-preserve-plugin-state/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-23-preserve-plugin-state/tasks.md) | [Restore collapsed columns in two windows and recover from a broken hook.](../../openspec/changes/archive/2026-12-23-preserve-plugin-state/specs/plugin-lifecycle/spec.md) | ORB-65 | **Yes** (`ultra`) |
| [ORB-67 · Watch approved local sources · Complete](../../openspec/changes/archive/2026-12-23-watch-local-plugins/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-23-watch-local-plugins/tasks.md) | [Save in any editor and see one safe refresh or an actionable error.](../../openspec/changes/archive/2026-12-23-watch-local-plugins/specs/plugin-development/spec.md) | ORB-66 | **Yes** (`ultra`) |

## Interactive playground

| Task | Acceptance scenarios | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-68 · Run the terminal playground · Complete](../../openspec/changes/archive/2026-12-23-run-plugin-playground/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-23-run-plugin-playground/tasks.md) | [Open a local plugin with synthetic threads in an isolated terminal.](../../openspec/changes/archive/2026-12-23-run-plugin-playground/specs/plugin-playground/spec.md) | ORB-67 | **Yes** (`ultra`) |
| [ORB-69 · Replay agent scenarios · Complete](../../openspec/changes/archive/2026-12-23-replay-playground-scenarios/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-23-replay-playground-scenarios/tasks.md) | [Repeat the same question, disconnection and recovery interactively and in CI.](../../openspec/changes/archive/2026-12-23-replay-playground-scenarios/specs/playground-scenarios/spec.md) | ORB-68 | **Yes** (`ultra`) |

## Inspect and debug

| Task | Acceptance scenarios | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-70 · Inspect views and logs · Complete](../../openspec/changes/archive/2026-12-23-inspect-plugin-runtime/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-23-inspect-plugin-runtime/tasks.md) | [Trace a key to its source and filter messages without exposing private data.](../../openspec/changes/archive/2026-12-23-inspect-plugin-runtime/specs/plugin-diagnostics/spec.md) | ORB-69 | **Yes** (`ultra`) |
| [ORB-71 · Evaluate Lua interactively · Complete](../../openspec/changes/archive/2026-12-23-evaluate-client-lua/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-23-evaluate-client-lua/tasks.md) | [Evaluate a line or selection in an isolated Vim-editable scratch buffer.](../../openspec/changes/archive/2026-12-23-evaluate-client-lua/specs/lua-console/spec.md) | ORB-70 | **Yes** (`ultra`) |
| [ORB-72 · Debug a live plugin · Complete](../../openspec/changes/archive/2026-12-23-attach-plugin-console/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-23-attach-plugin-console/tasks.md) | [Inspect an exposed table and call a live function on the intended instance.](../../openspec/changes/archive/2026-12-23-attach-plugin-console/specs/plugin-debugging/spec.md) | ORB-71 | **Yes** (`ultra`) |

## Create and share

| Task | Acceptance scenarios | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-73 · Generate a runnable plugin · Complete](../../openspec/changes/archive/2026-12-23-scaffold-local-plugins/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-23-scaffold-local-plugins/tasks.md) | [Create a project and run its fixture and playground from the generated README.](../../openspec/changes/archive/2026-12-23-scaffold-local-plugins/specs/plugin-scaffolding/spec.md) | ORB-69 | **No** (`default`) |
| [ORB-74 · Ship the authoring guide and checks · Complete](../../openspec/changes/archive/2026-12-24-guide-plugin-authors/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-24-guide-plugin-authors/tasks.md) | [Diagnose missing approval and use help and LuaLS from an installed binary.](../../openspec/changes/archive/2026-12-24-guide-plugin-authors/specs/plugin-authoring/spec.md) | ORB-72 and ORB-73 | **No** (`default`) |

## Persistent plugin data

| Task | Acceptance scenarios | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-75 · Persist local plugin data · Complete](../../openspec/changes/archive/2026-12-24-persist-local-plugin-data/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-24-persist-local-plugin-data/tasks.md) | [Restart two clients and recover isolated preferences without sharing drafts.](../../openspec/changes/archive/2026-12-24-persist-local-plugin-data/specs/plugin-storage/spec.md) | ORB-72 | **Yes** (`ultra`) |
| [ORB-76 · Authorize shared storage · Complete](../../openspec/changes/archive/2026-12-24-authorize-shared-plugin-data/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-24-authorize-shared-plugin-data/tasks.md) | [Grant a plugin access to one workspace or daemon and revoke it independently.](../../openspec/changes/archive/2026-12-24-authorize-shared-plugin-data/specs/plugin-storage-access/spec.md) | ORB-75 | **Yes** (`ultra`) |
| [ORB-77 · Synchronize connected clients · Complete](../../openspec/changes/archive/2026-12-24-watch-shared-plugin-data/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-24-watch-shared-plugin-data/tasks.md) | [Change a card on one machine and see the other board redraw in place.](../../openspec/changes/archive/2026-12-24-watch-shared-plugin-data/specs/shared-plugin-storage/spec.md) | ORB-76 | **Yes** (`ultra`) |

## Offline synchronization

| Task | Acceptance scenarios | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-78 · Queue offline data edits · Complete](../../openspec/changes/archive/2026-12-24-sync-offline-plugin-data/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-24-sync-offline-plugin-data/tasks.md) | [Edit offline, restart and reconnect without losing or duplicating a write.](../../openspec/changes/archive/2026-12-24-sync-offline-plugin-data/specs/plugin-offline-sync/spec.md) | ORB-77 | **Yes** (`ultra`) |
| [ORB-79 · Resolve competing edits · Complete](../../openspec/changes/archive/2026-12-24-resolve-plugin-conflicts/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-24-resolve-plugin-conflicts/tasks.md) | [Review both versions or apply a bounded custom Lua merge.](../../openspec/changes/archive/2026-12-24-resolve-plugin-conflicts/specs/plugin-conflicts/spec.md) | ORB-78 | **Yes** (`ultra`) |

## Independent author trial

| Task | Acceptance scenarios | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-80 · Independent author trial pending](../../openspec/changes/verify-plugin-authoring/proposal.md) · [Tasks](../../openspec/changes/verify-plugin-authoring/tasks.md) | [Build a plugin from the guide and verify a pinned install in another profile.](../../openspec/changes/verify-plugin-authoring/specs/plugin-examples/spec.md) | ORB-74 and ORB-79 | **No** (`default`) |

Run `cargo test --locked --test plug_sharing trial:: -- --nocapture` to repeat both widths. You can [package a local rehearsal](../decisions/plugin-author-trial.md#prepare-a-local-rehearsal) without publishing anything. The [participant worksheet](../plugin-trial.md) covers the evidence needed to close ORB-80.

## Check the proposals

Run these from the repository root. OpenSpec status tracks planning documents. The unchecked tasks track implementation and acceptance.

```sh
openspec status --change verify-plugin-authoring
openspec validate --all --strict --no-interactive
```
