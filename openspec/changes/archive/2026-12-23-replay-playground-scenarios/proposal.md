# ORB-69 · Replay agent scenarios

Start after ORB-68. Max effort **Yes** (`ultra`).

## Why

A question arriving during a reconnect is hard to reproduce by hand. A shared scenario should exercise the same simulation in a terminal and a test job.

## What Changes

- Add `:Play agent start`, `question`, `finish`, `:Play host disconnect`, `reconnect` and `:Play reset`.
- Use one ordered scenario format with a virtual clock for live and headless replay.
- Make reset repeatable.

## Capabilities

### New Capabilities

- `playground-scenarios` — Repeat the same question, disconnection and recovery interactively and in CI.

### Modified Capabilities

None.

## Impact

Extend playground dispatch, the restricted Lua loader and fixture reporting. Keep scenarios separate from user configuration and real client recordings.

[Design](design.md) · [Requirements](specs/playground-scenarios/spec.md) · [Tasks](tasks.md)
