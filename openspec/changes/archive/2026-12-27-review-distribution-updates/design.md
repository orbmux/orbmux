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

The [update tests](../../../../tests/plug_distributions/updates.rs) cover consent, keyboard sync, terminal escaping, shared owners and stale files, locks and grants. [Publication tests](../../../../src/plugins/store/tests.rs) interrupt each write and check later revocations. [Two live clients](../../../../tests/plug_update_runtime.rs) accept and reject the same revision at different widths. The rejected draw preserves the authorized dashboard and draft, identifies the two revisions and suggests rollback. Mounted views use their actual dimensions. A new slot uses an 80 × 24 trial frame until mounted.

The locked suite passed 1,513 tests with two ignored. The final focused run passed 776 tests including the runtime, Plug and distribution suites. Interruption tests simulate process exit between writes and do not simulate hardware failure.

[Milestone design](../../../../docs/superpowers/specs/2026-12-27-community-plugins-design.md) · [Task index](../../../../docs/tasks/community-plugins.md)
