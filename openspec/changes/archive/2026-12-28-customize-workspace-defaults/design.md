# ORB-96 · Customize the workspace theme and keys

## Context

The workspace should be comfortable immediately while letting a user change only the details they care about.

## Decisions

1. Use semantic labels and selection markers alongside color. Test `NO_COLOR` and narrow panes. Use documented highlight groups on supported roles and keep status lines short.
2. Register descriptions for commands and mappings. Explain the difference between dashboard keys, picker text input, board movement and prefix shortcuts. Do not override confirmation, paste, exit or editor controls.
3. Demonstrate an individual dashboard key remap, a highlight change, a separately chosen reader and a board placement. Use compatible role-level styles so replacing a role or disabling a plugin leaves a working setup.

## Verification

Compare the baseline with a personal profile at 50 and 120 columns, with and without color. Review an update and rollback. Compare personal files byte for byte and inspect active mappings and their owners.

[Milestone design](../../../../docs/superpowers/specs/2026-12-28-daily-workspace-design.md) · [Task index](../../../../docs/tasks/daily-workspace.md)
