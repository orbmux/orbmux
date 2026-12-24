# ORB-69 · Replay agent scenarios

## Context

Repeat the same question, disconnection and recovery interactively and in CI. A question arriving during a reconnect is hard to reproduce by hand. A shared scenario should exercise the same simulation in a terminal and a test job.

## Decisions

- Add `:Play agent start`, `question`, `finish`, `:Play host disconnect`, `reconnect` and `:Play reset`. Operate on a complete selected synthetic address. Reject missing or ambiguous targets.
- Use one ordered scenario format with a virtual clock for live and headless replay. Let restricted Lua declare events and assertions with bounded steps. Give failures a step index and safe expected and observed summaries.
- Make reset repeatable. Restore seed data, watches and temporary state, invalidate queued replies and reject scenario commands outside the playground.

## Verification

Write a two-host fixture and a restricted Lua scenario. Compare checkpoints for two replays at each supported test width. Test reset during a delayed response, an invalid transition and a nonterminating script. Verify stable failures and no live-mode registration.

[Milestone design](../../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../../docs/tasks/plugin-development.md)
