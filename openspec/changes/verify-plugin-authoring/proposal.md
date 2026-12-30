# ORB-80 · Run the independent author trial

Start after ORB-74 and ORB-79. Max effort **No** (`default`).

## Why

ORB-64 exercised repository examples under scripted conditions. An independent build and second installation are needed to identify where the public workflow still relies on project knowledge.

## What Changes

- Ask an independent author to build a small board from the installed tools and public guide in an agreed trial.
- Verify a separate operator can review and install the approved published revision in a fresh profile.
- Run repeatable CI checks against an isolated pinned Git fixture.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `plugin-examples` — Build a plugin from the guide and verify a pinned install in another profile.

## Impact

Extend the public example checks, private tmux exercises and `docs/decisions` reports. Use the existing Plug review and pinning flow. Keep all personal configuration, live credentials and production agents outside automated tests.

[Design](design.md) · [Requirements](specs/plugin-examples/spec.md) · [Tasks](tasks.md)
