# ORB-68 · Run the terminal playground

## Context

Open a local plugin with synthetic threads in an isolated terminal. The offline runner checks declarations, but authors need to try actual keys, focus and resizing before using a live workspace.

## Decisions

- Start with `orbmux plug playground PATH` and optional fixture and target selectors. Offer a synthetic default and keyboard selection for multiple entry points. Load only specified local sources.
- Run the real renderer and input paths with an isolated backend. Give every session a visible indicator, private temporary state and reliable exit. Simulate external edits and protected actions.
- Keep production resources unreachable throughout the session. A missing fixture or unsupported operation fails locally. No daemon fallback, inherited grants, user config, live drafts or provider processes.

## Verification

Add a private tmux test with a watched local board, a sentinel profile and a counting daemon endpoint. Assert no contact or profile writes. Simulate Ctrl+G success and failure, invalid input and a crashing draw. Verify no real action and reliable exit or reset.

[Milestone design](../../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../../docs/tasks/plugin-development.md)
