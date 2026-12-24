# ORB-56 · Program attachment

Start after ORB-55. Max effort **Yes** (`ultra`).

## Why

After a notification, some users want to see the waiting list immediately. Others want to resume editing and decide when to switch.

## What Changes

- Dispatch `OrbAttached` on first normal attachment and successful returns from tmux.
- Let a user-selected Lua handler choose resume or a named dashboard layout. Default to resume when possible.

## Capabilities

### New Capabilities

- `client-attachment` — One user policy for the foreground view on attachment.

### Modified Capabilities

None.

## Impact

Connect user configuration and lifecycle events to terminal handoff. Preserve explicit thread targets, standalone use, clean recovery and optional dedicated tmux readers.

[Design](design.md) · [Requirements](specs/client-attachment/spec.md) · [Tasks](tasks.md)
