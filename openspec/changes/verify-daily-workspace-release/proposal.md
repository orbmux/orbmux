# ORB-98 · Verify the v0.0.1 release candidate

Start after ORB-97. Max effort **No** (`default`).

## Why

A fresh recipient must be able to reproduce the tested setup and recover from an update before relying on it for everyday work.

## What Changes

Prepare the workspace release files, installation and recovery notes, repeatable local tests and a GitHub Actions check for the distribution repository.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `daily-workspace` — Repeat the daily workflow from a pinned candidate and record exactly what passed.

## Impact

Record the tested Orbmux revision independently of the distribution version. Keep release checks local or in CI with isolated fixtures. Publication is a separate decision.

[Design](design.md) · [Requirements](specs/daily-workspace/spec.md) · [Tasks](tasks.md)
