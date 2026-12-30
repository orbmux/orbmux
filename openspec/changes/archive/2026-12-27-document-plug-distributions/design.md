# ORB-90 · Guide authors and recipients through sharing

## Context

Publish a shareable configuration using ordinary files and the installed help. One person wants a full dashboard and another wants a single board. Authors need a working example that lets both recipients start from the same configuration.

## Decisions

1. Provide a small ordinary repository layout and one self-contained board file using the real list format. Include dependencies, a working mapping and supported options. Show a fresh profile and an existing explicit setup.
2. Show how to publish only portable files, inspect a lock for credentials and replace machine-specific paths. Explain that executable scripts and local approvals have different handling. Use fictional sources in prose and isolated Git fixtures in runnable tests.
3. Use installed help to demonstrate both install paths, composition, personal ownership and disabling, conflict repair, independent updates, follow, restore and rollback. Identify which operations need Git, consent or a running client.

## Verification

Start in an empty directory with the binary and a temporary home. Retrieve the guide and types, then follow each path using only the supplied fixtures. Compare every public field and command with the installed help.

The [offline walkthrough](../../../../docs/distribution-sharing.md) and [ordinary example repository](../../../../examples/distribution/init.lua) ship in the binary. The [guide tests](../../../../tests/plug_distributions/guide.rs) export both paths from a temporary working directory, verify LuaLS fields, open the command and prefix mapping and trace a personal conflict repair. The [demo test](../../../../tests/plug_distributions/demo.rs) installs both configurations through a local Git shim. A binary copied to a fresh bin directory produced a two-file Git commit without a checkout. The board and configuration parse with luac. No Lua language server was installed for a live editor check.

The locked suite passed 1,542 tests with two ignored. All 114 targeted checks passed after keeping the resolution fields visible in the first screen of offline help. The additional sharing help and completion checks passed in a 46-test rerun.

[Milestone design](../../../../docs/superpowers/specs/2026-12-27-community-plugins-design.md) · [Task index](../../../../docs/tasks/community-plugins.md)
