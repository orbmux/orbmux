# ORB-74 · Ship the authoring guide and checks

## Context

Diagnose missing approval and use help and LuaLS from an installed binary. The ORB-64 trial left a new user at an unavailable dashboard with no visible approval step. Authoring support should work without cloning Orbmux.

## Decisions

- Guide the author from project creation through reload, scenario replay, inspection and a pinned test installation. Make version-matched LuaLS files available offline from the installed binary and check all tutorial calls against help and types.
- Add `:checkhealth` while retaining `:Plug health`. Report source ownership, approval status, registrations, conflicts and optional tool availability. Provide the next safe action for each failure.
- Show `:Plug install` beside an unapproved local role and distinguish missing sources and invalid factories. Keep every diagnostic read-only and free of private payloads. Opening health must never activate deferred plugins.

## Verification

Reproduce the ORB-64 first-launch failure in each role. Assert actionable recovery text at 50 and 120 columns. Exercise conflicting commands, missing optional tools and a deferred plugin. Check activation counts, permissions and private markers.

### Installed binary trial on 2026-12-24

The [walkthrough](../../../../docs/plugin-authoring.md) ran in a fresh temporary home outside the checkout. The author had only the copied Orbmux binary on PATH. The test harness drove a private tmux server and edited files from outside the author session.

```sh
orbmux plug guide
orbmux plug types orb > orb.lua
orbmux plug types plug > plug.lua
orbmux plug new my-board
cd my-board
orbmux plug test . --fixture fixture.json --command MyBoard
orbmux plug playground . --fixture fixture.json --command MyBoard
```

In the playground, `j` selected **Run tests**. `:help authoring`, `:help orb.view.define`, `:help canvas:thread` and `:Inspect` all returned to that selection. Editing the heading and using `:Plug reload` preserved it. A syntax error kept the previous board visible. Saving the repaired file updated the heading. `:checkhealth` showed the command owner and missing tools. Ctrl+C exited without creating a live profile.

The guide’s `question.lua` produced three successful checkpoints at both widths. The synthetic build thread asked a question, disconnected and reconnected.

```sh
orbmux plug playground . --fixture fixture.json --command MyBoard --scenario question.lua --headless --width 50
orbmux plug playground . --fixture fixture.json --command MyBoard --scenario question.lua --headless --width 120
```

For the sharing step, the harness enabled Git and served the generated project through a local Git upload-pack fixture. A second home ran `orbmux plug health`, reviewed the full commit with `orbmux plug install` and confirmed with `y`. The lock matched the commit and a second health check reported approval. The [sharing test](../../../../tests/plug_sharing.rs) also moved the branch forward and opened the pinned board in a client. The independent author trial remains ORB-80.

[Milestone design](../../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../../docs/tasks/plugin-development.md)
