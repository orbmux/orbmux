# Daily Lua workspace · v0.0.1

**Proposed · Phase 10 only.** The [design](../superpowers/specs/2026-12-28-daily-workspace-design.md) starts with one operator opening Orbmux in a terminal and ends with a repeatable install of the tested distribution. Existing agent sessions and private drafts remain available. [Phases 11 and 12](../superpowers/specs/2026-12-28-daily-workspace-design.md#deferred-beyond-v001) are outside the release. The ORB-80 author trial proceeds independently.

## Queue

Start with **ORB-92**. Each row links to one OpenSpec proposal, its checklist and acceptance scenarios. **Yes** recommends maximum reasoning effort (`ultra`). **No** recommends usual effort (`default`). Checklists track implementation separately from spec validation.

| Task | Acceptance scenarios | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-92 · Install the daily Lua workspace](../../openspec/changes/package-daily-workspace/proposal.md) · [Tasks](../../openspec/changes/package-daily-workspace/tasks.md) | [Install a usable home in a fresh profile and reach the first prompt without tmux.](../../openspec/changes/package-daily-workspace/specs/daily-workspace/spec.md) | ORB-91 | **No** (`default`) |
| [ORB-93 · Find a thread from the project dashboard](../../openspec/changes/add-workspace-thread-search/proposal.md) · [Tasks](../../openspec/changes/add-workspace-thread-search/tasks.md) | [Open a waiting thread by name, project, provider, address or an allowed message tail.](../../openspec/changes/add-workspace-thread-search/specs/daily-workspace/spec.md) | ORB-92 | **Yes** (`ultra`) |
| [ORB-94 · Browse agents on a live Kanban board](../../openspec/changes/distribute-workspace-kanban/proposal.md) · [Tasks](../../openspec/changes/distribute-workspace-kanban/tasks.md) | [Navigate live cards at two widths and return from the reader to the same thread.](../../openspec/changes/distribute-workspace-kanban/specs/daily-workspace/spec.md) | ORB-93 | **No** (`default`) |
| [ORB-95 · Return to waiting work after a Wayland alert](../../openspec/changes/connect-workspace-alerts/proposal.md) · [Tasks](../../openspec/changes/connect-workspace-alerts/tasks.md) | [Receive an optional alert, switch deliberately and return to the same draft or editor pane.](../../openspec/changes/connect-workspace-alerts/specs/daily-workspace/spec.md) | ORB-93 | **Yes** (`ultra`) |
| [ORB-96 · Customize the workspace theme and keys](../../openspec/changes/customize-workspace-defaults/proposal.md) · [Tasks](../../openspec/changes/customize-workspace-defaults/tasks.md) | [Change one key or color, replace a role and keep personal choices through an update.](../../openspec/changes/customize-workspace-defaults/specs/daily-workspace/spec.md) | ORB-94 and ORB-95 | **No** (`default`) |
| [ORB-97 · Review the public APIs against daily use](../../openspec/changes/review-workspace-plugin-api/proposal.md) · [Tasks](../../openspec/changes/review-workspace-plugin-api/tasks.md) | [Reproduce any remaining limitations and distinguish release blockers from optional improvements.](../../openspec/changes/review-workspace-plugin-api/specs/daily-workspace/spec.md) | ORB-96 | **Yes** (`ultra`) |
| [ORB-98 · Verify the v0.0.1 release candidate](../../openspec/changes/verify-daily-workspace-release/proposal.md) · [Tasks](../../openspec/changes/verify-daily-workspace-release/tasks.md) | [Repeat the daily workflow from a pinned candidate and record exactly what passed.](../../openspec/changes/verify-daily-workspace-release/specs/daily-workspace/spec.md) | ORB-97 | **No** (`default`) |

ORB-92 introduces the `daily-workspace` capability. Archive it before applying later additions. ORB-94 and ORB-95 can proceed in parallel once the dashboard works. Keep their changes independently testable. Track API limitations as they appear and review them together in ORB-97.

## Release check

1. **Start standalone.** Install from a private Git remote into a clean profile. Use the host controls to create an agent session and prepare a prompt. Reopen offline after review. Repeat with an existing personal setup.
2. **Find work.** Locate a waiting agent from a different project, inspect the request, switch to the board and return. Test repeated names, changed rows, permission revocation and an empty workspace. No navigation action may send, answer or approve.
3. **Leave and return.** Test an optional alert with a fake sink and tmux with a remapped prefix. Check the original editor pane, Ctrl+G success and failure, draft recovery and deliberate discard. Repeat at 50 and 120 columns.
4. **Update and recover.** Review an upstream change, preserve personal overrides, cancel once, apply and roll back. Record the exact distribution, plugin and Orbmux revisions and the checks that ran.

Keep product code and checks for the distribution in its own repository. Use [the existing install workflow](../distribution-sharing.md), [Lua API](../plugins.md#client-api-v1) and [external watcher](../public-protocol.md#get-wayland-notifications). Here, validate the planning artifacts with `openspec validate --all --strict --no-interactive`. The [programmable Orbmux roadmap](programmable-orbmux.md#roadmap) tracks the release boundary.
