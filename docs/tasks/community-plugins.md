# Community plugins and distributions

**ORB-81 through ORB-91 are complete.** [Install from one copied Lua file](../plugins.md#install-from-one-copied-lua-file) or open `:help portable` in the client. The resolver [merges settings](../plugins.md#how-plug-combines-settings) and [checks source, version and API conflicts](../plugins.md#resolve-plugin-source-and-version-conflicts). You can [install a Git configuration](../plugins.md#install-a-git-configuration), [combine interfaces](../plugins.md#combine-interfaces-from-distributions) and keep overrides in your own Lua files. Use `:Plug explain NAME` to [trace each setting and compare revisions](../plugins.md#explain-plugin-settings). The [Phase 9 design](../superpowers/specs/2026-12-27-community-plugins-design.md) extends that workflow to a complete, updatable configuration.

Each row links to the proposal, checklist and acceptance scenarios. **Yes** recommends maximum reasoning effort (`ultra`). **No** recommends the usual effort (`default`). Individual checklist steps also carry an effort recommendation.

[ORB-74 and ORB-79](plugin-development.md) provide the authoring and storage foundations. The ORB-80 independent trial remains open and can proceed separately. The [programmable Orbmux roadmap](programmable-orbmux.md#roadmap) tracks both milestones.

## Portable declarations and composition

| Task | Acceptance scenarios | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-81 · Load a copied plugin declaration · Complete](../../openspec/changes/archive/2026-12-27-load-portable-plugin-configs/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-27-load-portable-plugin-configs/tasks.md) | [Open Kanban from one copied Lua file in a fresh profile.](../../openspec/changes/archive/2026-12-27-load-portable-plugin-configs/specs/portable-plugin-config/spec.md) | ORB-74 and ORB-79 | **No** (`default`) |
| [ORB-82 · Merge settings across configurations · Complete](../../openspec/changes/archive/2026-12-27-compose-plugin-settings/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-27-compose-plugin-settings/tasks.md) | [Keep two distributions' compatible settings and give personal Lua final precedence.](../../openspec/changes/archive/2026-12-27-compose-plugin-settings/specs/plugin-settings-composition/spec.md) | ORB-81 | **Yes** (`ultra`) |
| [ORB-83 · Resolve source and version conflicts explicitly · Complete](../../openspec/changes/archive/2026-12-27-resolve-plugin-versions/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-27-resolve-plugin-versions/tasks.md) | [Select a repository or version deliberately and catch incompatible API requirements.](../../openspec/changes/archive/2026-12-27-resolve-plugin-versions/specs/plugin-source-selection/spec.md) | ORB-82 | **Yes** (`ultra`) |

ORB-84 applies the same merge and selection rules to reviewed Git configurations. Run `:help distributions` for the install and review steps.

## Installation and inspection

| Task | Acceptance scenarios | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-84 · Install ordinary configuration repositories · Complete](../../openspec/changes/archive/2026-12-27-install-plug-distributions/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-27-install-plug-distributions/tasks.md) | [Review and install a Git configuration without overwriting personal files.](../../openspec/changes/archive/2026-12-27-install-plug-distributions/specs/distribution-installation/spec.md) | ORB-83 | **Yes** (`ultra`) |
| [ORB-85 · Compose full terminal interfaces · Complete](../../openspec/changes/archive/2026-12-27-compose-distribution-interfaces/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-27-compose-distribution-interfaces/tasks.md) | [Open the chosen dashboard, reader and composer while keeping scripts isolated.](../../openspec/changes/archive/2026-12-27-compose-distribution-interfaces/specs/distribution-interfaces/spec.md) | ORB-84 | **Yes** (`ultra`) |
| [ORB-86 · Explain the effective configuration · Complete](../../openspec/changes/archive/2026-12-27-explain-plug-configuration/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-27-explain-plug-configuration/tasks.md) | [Trace a setting or conflict to the file that supplied it without loading the plugin.](../../openspec/changes/archive/2026-12-27-explain-plug-configuration/specs/plug-configuration-inspection/spec.md) | ORB-85 | **No** (`default`) |

## Updates and recovery

[Review the effective changes](../plugins.md#review-distribution-updates) with `:Plug check`. To [update one plugin independently](../plugins.md#update-one-plugin-independently), run `:Plug update kanban`. Use `:Plug follow kanban` to return to the recommendation, or [recover a complete selection](../plugins.md#recover-a-complete-selection) with `:Plug restore` or `:Plug rollback`.

| Task | Acceptance scenarios | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-87 · Review upstream distribution changes · Complete](../../openspec/changes/archive/2026-12-27-review-distribution-updates/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-27-review-distribution-updates/tasks.md) | [Preview what an update changes after local overrides and apply one reviewed selection.](../../openspec/changes/archive/2026-12-27-review-distribution-updates/specs/distribution-updates/spec.md) | ORB-86 | **Yes** (`ultra`) |
| [ORB-88 · Update a plugin independently · Complete](../../openspec/changes/archive/2026-12-27-update-distributed-plugins/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-27-update-distributed-plugins/tasks.md) | [Update Kanban on its own and deliberately return to the distribution recommendation.](../../openspec/changes/archive/2026-12-27-update-distributed-plugins/specs/independent-plugin-updates/spec.md) | ORB-87 | **Yes** (`ultra`) |
| [ORB-89 · Restore and roll back complete selections · Complete](../../openspec/changes/archive/2026-12-27-restore-plug-distributions/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-27-restore-plug-distributions/tasks.md) | [Reproduce exact commits in a second profile and recover a previous selection locally.](../../openspec/changes/archive/2026-12-27-restore-plug-distributions/specs/distribution-recovery/spec.md) | ORB-88 | **Yes** (`ultra`) |

## Sharing and acceptance

Run `orbmux plug distribution-guide` or [read the sharing walkthrough](../distribution-sharing.md) to try both paths with local Git repositories.

| Task | Acceptance scenarios | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-90 · Guide authors and recipients through sharing · Complete](../../openspec/changes/archive/2026-12-27-document-plug-distributions/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-27-document-plug-distributions/tasks.md) | [Publish a shareable configuration using ordinary files and the installed help.](../../openspec/changes/archive/2026-12-27-document-plug-distributions/specs/plugin-authoring/spec.md) | ORB-89 | **No** (`default`) |
| [ORB-91 · Verify portability across profiles · Complete](../../openspec/changes/archive/2026-12-27-verify-plug-distributions/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-27-verify-plug-distributions/tasks.md) | [Repeat the copy, compose, update and recovery workflow in private tmux sessions.](../../openspec/changes/archive/2026-12-27-verify-plug-distributions/specs/distribution-workflow/spec.md) | ORB-90 | **No** (`default`) |

## Verification

[Read the two-run workflow report and repeat the exercise](../decisions/distribution-workflow.md).

OpenSpec status tracks planning artifacts. Checklists track implementation and acceptance. Run these from the repository root.

```sh
cargo test --locked --test plug_sharing portable_board
cargo test --locked --bin orbmux plugins::graph::composition_tests
cargo test --locked --bin orbmux plugins::graph::selection_tests
cargo test --locked --test plug_sharing source_conflict_keeps
cargo test --locked --test plug_distributions
cargo test --locked --test distribution_interfaces
cargo test --locked --test plug_explain
cargo test --locked --test plug_update_runtime
cargo test --locked --test plug_distributions tracking::
cargo test --locked --test plug_distributions recovery::
cargo test --locked --test plug_distributions guide::
python3 tests/verify_distributions.py
cargo test --locked --test plug_distributions workflow::
openspec validate --all --strict --no-interactive
```

The final workflow uses private Git and tmux fixtures. Preserve personal Lua, approval boundaries, unsent drafts, exact pane return and the existing Ctrl+G editor behavior. Keep the results separate from the independent author trial.
