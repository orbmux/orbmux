# ORB-91 · Verify portability across profiles

Start after ORB-90. Max effort **No** (`default`).

## Why

Unit tests do not establish that one author's ordinary repository works in a different profile or that version changes preserve the tmux workflow.

## What Changes

- Exercise the installed binary with two distribution repositories, a standalone board and fresh receiving profiles.
- Record exact revisions, privacy checks and terminal outcomes at both widths. Keep the independent ORB-80 acceptance evidence separate.

## Capabilities

### New Capabilities

- `distribution-workflow` — Repeat the copy, compose, update and recovery workflow in private tmux sessions.

### Modified Capabilities

None.

## Impact

Extend `tests/plug_sharing.rs` and private Git and tmux fixtures. Record reproducible results and limitations in `docs/decisions/` without changing the product contract.

[Design](design.md) · [Requirements](specs/distribution-workflow/spec.md) · [Tasks](tasks.md)
