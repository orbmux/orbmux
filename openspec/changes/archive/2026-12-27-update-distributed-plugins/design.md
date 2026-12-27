# ORB-88 · Update a plugin independently

## Context

Update Kanban on its own and deliberately return to the distribution recommendation. A user may need a board fix before the distribution author adopts it. The next general update must respect that independent choice.

## Decisions

1. Use a matching distribution recommendation by default. A confirmed named update of a recommended plugin follows its own tracking ref thereafter. General updates review later upstream commits for that selection. Never follow a branch on startup.
2. Limit the named operation to the selected source and required dependency changes. Show shared consumers and reject an incompatible requirement. Honor explicit pins, tags and fixed commits. Keep other plugins and the distribution revision unchanged.
3. Record the selected mode and exact installed commit together. `follow NAME` previews returning to the current recommendation, including a downgrade, or ordinary tracking if none exists. Cancellation keeps both fields unchanged.
4. Version choice never creates a hidden declaration. Review removal of the final declaration through sync and show how to retain the plugin in a personal file.

## Verification

Move the plugin and distribution independently. Compare the candidate and applied commits for a follower and an independent tracker, then repeat after restart and after returning to the recommended version.

[Tracking tests](../../../../tests/plug_distributions/tracking.rs) reproduce A installed, B recommended and C upstream. They verify mode-only review and history, cancellation, stale input, restart, personal pins, shared dependencies, return to a recommendation via Tab completion and removal with or without a personal declaration. A publisher's independent mode never becomes the recipient's choice. [Lock tests](../../../../src/plugins/store/tests.rs) check older formats and interruption during both mode changes. Because snapshots use shallow fetches, review flags a different recommendation as a possible downgrade and shows both exact revisions.

The locked suite passed 1,526 tests with two ignored. The final focused run passed 787 tests.

[Milestone design](../../../../docs/superpowers/specs/2026-12-27-community-plugins-design.md) · [Task index](../../../../docs/tasks/community-plugins.md)
