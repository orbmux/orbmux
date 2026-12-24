# ORB-65 · Reload one local plugin

## Context

Reload a changed board without resetting an unrelated plugin. Changing one local module currently risks rebuilding unrelated views. A manual reload provides a repeatable operation for the later file watcher.

## Decisions

- Target an approved local plugin with `:Plug reload NAME`. Read the current source graph, include loaded transitive consumers of changed modules and leave inactive registrations deferred.
- Stage registrations, active factories and visible draws before switching the affected group. Track owner revisions so unrelated pending calls and panels survive. Discard old replies from replaced owners.
- Rebuild mounted roles and named ordinary views by factory and window identity. Let commands open a registered factory with `orb.view.show`. Keep legacy open calls usable and report a close-and-retry path for an active view without a factory. Never replay a command, key or event during reload.
- Recheck source identity and trust at commit. A changed root or dependency declaration needs normal review. Keep an eligible previous group on failure and detach revoked owners even if validation fails.

## Verification

Add an integration test with two consumers, a deferred consumer and an unrelated counter. Change a shared module and assert only the loaded consumers adopt it. Inject a failed factory, a late navigation reply and a root swap. Check rollback, revocation and draft retention with two windows open.

[Milestone design](../../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../../docs/tasks/plugin-development.md)
