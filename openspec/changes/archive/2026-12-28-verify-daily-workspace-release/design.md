# ORB-98 · Verify the v0.0.1 release candidate

## Context

A fresh recipient must be able to reproduce the tested setup and recover from an update before relying on it for everyday work.

## Decisions

1. Use the candidate Git commit and tested dependency lock, private Git fixtures, isolated profiles, synthetic agents and disposable sockets. Provide one documented command used locally and in CI. Require no provider account, personal configuration or real desktop in CI.
2. Run standalone first. Separately test tmux with a remapped prefix and the external watcher with a fake notification sink. At 50 and 120 columns exercise keyboard navigation, draft recovery and explicit discard. Test successful and failed Ctrl+G returns.
3. Record exact revisions, steps, pass, fail and skipped outcomes. Distinguish an emulated notification from a live desktop test. Include fresh review, update, rollback and offline recovery instructions. Keep ORB-80 evidence independent.

## Verification

Run the documented command twice in clean roots and compare the selected revisions and outcomes. Verify the archive and install instructions without source paths, local secrets or a remote publication step.

[Milestone design](../../../../docs/superpowers/specs/2026-12-28-daily-workspace-design.md) · [Task index](../../../../docs/tasks/daily-workspace.md)
