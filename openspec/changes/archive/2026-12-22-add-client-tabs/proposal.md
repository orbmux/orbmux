# ORB-54 · Switch tabs

Start after ORB-53. Max effort **Yes** (`ultra`).

## Why

Comparing two conversations should leave the first layout and its filters intact. Existing workspaces already control session visibility.

## What Changes

- Allow creating, naming, selecting, cycling and closing tabs through public commands and user Lua.
- Preserve window focus, workspace filters, plugin instances and local mappings per tab across a tmux switch.

## Capabilities

### New Capabilities

- `client-tabs` — Client-local tab pages with independent views.

### Modified Capabilities

None.

## Impact

Wrap the existing window tree in a client tab collection. Session membership, tmux windows and agent lifetime remain independent.

[Design](design.md) · [Requirements](specs/client-tabs/spec.md) · [Tasks](tasks.md)
