# ORB-87 · Review upstream distribution changes

## Context

Preview what an update changes after local overrides and apply one reviewed selection. An upstream edit can replace the dashboard, change settings and introduce repositories. Reviewing only a Git diff hides the effect on a personal configuration.

## Decisions

1. Preview both upstream diffs and effective changes after composition. Highlight local overrides, additions, removals, role switches, changed dependencies, version choices and required consent. Never fetch newly introduced repositories before consent.
2. Keep `check` preview-only. `update` reviews eligible installed entries. If a new or removed entry is needed, require the combined `sync` review before switching the distribution. A still-declared dependency or personal entry survives removal upstream.
3. Check current config inputs, lock, approvals, snapshot identities and dependency graph under the write guard. Commit one coherent selection with recovery across interruption. The current client switches at a safe boundary. Other clients retain their leases until reload.
4. Reject stale or incompatible candidates. A runtime-only failure after a disk change must keep eligible prior views, identify the active and disk versions and offer recovery. Never reinstate revoked access.

## Verification

Compare the selected graph and personal file hashes before preview, after cancellation, after accepted sync and after an interrupted commit. Reload the other client and verify both use the same reviewed revisions.

[Milestone design](../../../docs/superpowers/specs/2026-12-27-community-plugins-design.md) · [Task index](../../../docs/tasks/community-plugins.md)
