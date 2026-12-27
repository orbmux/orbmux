# ORB-91 · Verify portability across profiles

## Context

Repeat the copy, compose, update and recovery workflow in private tmux sessions. Unit tests do not establish that one author's ordinary repository works in a different profile or that version changes preserve the tmux workflow.

## Decisions

1. Use temporary XDG roots, local Git fixtures, isolated sockets, scripted providers and a remapped prefix. Start with one copied file and no access to the distribution. Then install two configurations and apply local edits.
2. Capture exact revisions, file comparisons, fetch and activation counts, local approvals, terminal widths and failures. Rehearse a conflicting selection, stale review, independent update, sync, restore and rollback.
3. Scan unprivileged output for private markers. Exercise Ctrl+G success and failure, pane return, close-and-keep, restart and explicit discard. Keep these records separate from any human trial or published source.

## Verification

Run the entire exercise from a clean environment twice. The fixture should produce equivalent choices, no live provider calls, no publication and no cross-profile authority. Capture failures separately from any unrun checks.

[Milestone design](../../../docs/superpowers/specs/2026-12-27-community-plugins-design.md) · [Task index](../../../docs/tasks/community-plugins.md)
