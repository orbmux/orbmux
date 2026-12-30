# Daily workspace implementation plan

**Goal** — One operator can install a reviewed Lua workspace and reach a waiting thread from a normal terminal.

**Architecture** — Keep the [approved design](../specs/2026-12-28-daily-workspace-design.md) and [OpenSpec checklists](../../tasks/daily-workspace.md) here. Export the release sources under `examples/daily/` as an independent distribution Git repository plus three standalone plugin repositories. Use the same portable declarations, public APIs and review prompts as a published setup. The checkout doubles as an offline release kit while publication is pending.

**Tools** — Lua API v1, Plug, Git, Python 3 standard library, terminal PTYs, private tmux sockets and synthetic agents.

## Global constraints

Personal Lua wins. The operator owns the project and any submission. Keep drafts, grants and provider credentials out of Lua, alerts and Git. Preserve Ctrl+G, explicit thread targets and native first launch. No new client session or collaboration support.

## Review focus

- Starting with no sessions must leave host creation actions accessible.
- Sorting repeated IDs on different hosts must preserve address identity.
- Bounds and width changes must leave narrow boards navigable.
- Replayed notifications must leave an editor focused and avoid duplicates.
- A failed editor or declined update must preserve the previous selection and draft.

## Implementation and checks

Each step uses its matching OpenSpec scenarios as the test contract. See the [public API review and verified revisions](../../decisions/daily-workspace.md) for results.

- [x] **ORB-92 · default** — Test installation from an empty directory in `tests/verify.py`. Export private Git origins with `release.py`, pin the plugin lock, select `home/home` from `init.lua` and reach the host composer without sending.
- [x] **ORB-93 · ultra** — Use `home.orbmux/plugin/home.lua` and `find.orbmux/plugin/find.lua`. Run each plugin's `python3 tests/check.py` against empty, scoped, repeated, Unicode and preview fixtures. Confirm `:Find` and reader return in a client.
- [x] **ORB-94 · default** — Adapt `kanban.orbmux/plugin/kanban.lua` and its fixture test. Check `:Kanban` from a copied declaration and the complete distribution. Exercise filtering and selection at both widths.
- [x] **ORB-95 · ultra** — Test the opt-in watcher with synthetic events and a fake notification sink. Bind `plugin/daily-attach.lua` with `plug.attach`. Verify explicit return and resume on a private tmux server.
- [x] **ORB-96 · default** — Add role highlights and prefix bindings in `init.lua` and `lua/plugins/`. Check plain mode, personal overrides and an incompatible key through reload, update and rollback.
- [x] **ORB-97 · ultra** — Document the supported paths and failed alternatives in `docs/decisions/daily-workspace.md`. Reproduce the workflow with installed tools. Cover the disappearing picker selection in the host and the distribution.
- [x] **ORB-98 · default** — Run `python3 tests/verify.py` twice on fresh roots and compare the pinned commits and outcomes. Add the same command to the distribution workflow. Record actual results, archive accepted changes in order and validate all specs.
