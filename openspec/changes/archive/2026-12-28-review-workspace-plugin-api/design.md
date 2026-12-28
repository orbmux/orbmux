# ORB-97 · Review the public APIs against daily use

## Context

A distribution can appear usable in the source checkout while relying on privileged internals. The first release should reveal which workflows another plugin author can reproduce.

## Decisions

1. Exercise the documented workflows from a fresh profile without source-tree imports or private daemon state. Map each step to a public command, Lua callback, native control or explicitly granted external integration.
2. Distinguish a local dashboard filter from host workspace selection. Reproduce the attachment hook's limited choices. For v0.0.1 keep manual selection of a completed thread and the host chooser for changing scope.
3. Treat a required workflow that depends on a private interface, leaked draft or implied grant as a blocker. Record the smallest reproducer, affected version and expected behavior. Keep named client sessions and collaboration outside this review.

## Live picker selection

When two matching threads remain open and the selected thread is archived elsewhere, the existing client reuses its index. This can open a different thread with Enter. Lua cannot distinguish a refresh from a deliberate selection. In the client, reuse the existing suspended-tab guard for the active picker. Suppress the selection marker and preview until the operator moves or edits the query. A deliberate query edit already clears the previous result addresses. Keep selections that merely move during a refresh.

## Verification

Repeat the exercise with previews disabled, granted and revoked, then with the watcher absent. Demonstrate public fallbacks for both known limitations and link every blocker to a failing check or reproducible command.

[Milestone design](../../../../docs/superpowers/specs/2026-12-28-daily-workspace-design.md) · [Task index](../../../../docs/tasks/daily-workspace.md)
