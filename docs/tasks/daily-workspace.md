# Daily Lua workspace · v0.0.1

**ORB-92 through ORB-98 are complete.** [Try the Daily workspace](../../examples/daily/README.md) with a disposable profile or install it through Plug. The [verification report](../decisions/daily-workspace.md) records the host, distribution and plugin revisions. The v0.0.1 candidate covers Phase 10 only. [Phases 11 and 12](../superpowers/specs/2026-12-28-daily-workspace-design.md#deferred-beyond-v001) remain deferred. The ORB-80 author trial proceeds independently.

## Completed work

Each row links to the archived proposal, checklist and acceptance scenarios. **Yes** recommends maximum reasoning effort (`ultra`). **No** recommends usual effort (`default`).

| Task | Acceptance scenarios | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-92 · Install the daily Lua workspace · Complete](../../openspec/changes/archive/2026-12-28-package-daily-workspace/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-28-package-daily-workspace/tasks.md) | [Install a usable home in a fresh profile and reach the first prompt without tmux.](../../openspec/changes/archive/2026-12-28-package-daily-workspace/specs/daily-workspace/spec.md) | ORB-91 | **No** (`default`) |
| [ORB-93 · Find a thread from the project dashboard · Complete](../../openspec/changes/archive/2026-12-28-add-workspace-thread-search/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-28-add-workspace-thread-search/tasks.md) | [Open a waiting thread by name, project, provider, address or an allowed message tail.](../../openspec/changes/archive/2026-12-28-add-workspace-thread-search/specs/daily-workspace/spec.md) | ORB-92 | **Yes** (`ultra`) |
| [ORB-94 · Browse agents on a live Kanban board · Complete](../../openspec/changes/archive/2026-12-28-distribute-workspace-kanban/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-28-distribute-workspace-kanban/tasks.md) | [Navigate live cards at two widths and return from the reader to the same thread.](../../openspec/changes/archive/2026-12-28-distribute-workspace-kanban/specs/daily-workspace/spec.md) | ORB-93 | **No** (`default`) |
| [ORB-95 · Return to waiting work after a Wayland alert · Complete](../../openspec/changes/archive/2026-12-28-connect-workspace-alerts/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-28-connect-workspace-alerts/tasks.md) | [Receive an optional alert, switch deliberately and return to the same draft or editor pane.](../../openspec/changes/archive/2026-12-28-connect-workspace-alerts/specs/daily-workspace/spec.md) | ORB-93 | **Yes** (`ultra`) |
| [ORB-96 · Customize the workspace theme and keys · Complete](../../openspec/changes/archive/2026-12-28-customize-workspace-defaults/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-28-customize-workspace-defaults/tasks.md) | [Change one key or color, replace a role and keep personal choices through an update.](../../openspec/changes/archive/2026-12-28-customize-workspace-defaults/specs/daily-workspace/spec.md) | ORB-94 and ORB-95 | **No** (`default`) |
| [ORB-97 · Review the public APIs against daily use · Complete](../../openspec/changes/archive/2026-12-28-review-workspace-plugin-api/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-28-review-workspace-plugin-api/tasks.md) | [Reproduce any remaining limitations and distinguish release blockers from optional improvements.](../../openspec/changes/archive/2026-12-28-review-workspace-plugin-api/specs/daily-workspace/spec.md) | ORB-96 | **Yes** (`ultra`) |
| [ORB-98 · Verify the v0.0.1 release candidate · Complete](../../openspec/changes/archive/2026-12-28-verify-daily-workspace-release/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-28-verify-daily-workspace-release/tasks.md) | [Repeat the daily workflow from a pinned candidate and record exactly what passed.](../../openspec/changes/archive/2026-12-28-verify-daily-workspace-release/specs/daily-workspace/spec.md) | ORB-97 | **No** (`default`) |

The [workspace requirements](../../openspec/specs/daily-workspace/spec.md) cover the complete flow. ORB-97 also fixed [selection after a picker refresh](../../openspec/specs/plugin-thread-summaries/spec.md#requirement-preserve-identity-during-live-picker-refreshes).

## Release check

1. **Start standalone.** Install from a private Git remote into a clean profile. Use the host controls to create an agent session and prepare a prompt. Reopen offline after review. Repeat with an existing personal setup.
2. **Find work.** Locate a waiting agent from a different project, inspect the request, switch to the board and return. Test repeated names, changed rows, permission revocation and an empty workspace. No navigation action may send, answer or approve.
3. **Leave and return.** Test an optional alert with a fake sink and tmux with a remapped prefix. Check the original editor pane, Ctrl+G success and failure, draft recovery and deliberate discard. Repeat at 50 and 120 columns.
4. **Update and recover.** Review an upstream change, preserve personal overrides, cancel once, apply and roll back. Record the exact distribution, plugin and Orbmux revisions and the checks that ran.

[Reproduce the check](../decisions/daily-workspace.md#reproduce-the-release-check) with the exported Git repositories. The [design](../superpowers/specs/2026-12-28-daily-workspace-design.md) and [roadmap](programmable-orbmux.md#roadmap) track the release boundary. Validate the integrated specifications with `openspec validate --all --strict --no-interactive`.
