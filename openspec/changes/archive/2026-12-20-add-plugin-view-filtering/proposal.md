# ORB-41 · Search a live plugin view

## Why

A user returning from tmux needs to find a thread by its name, workspace, agent or a few remembered words. Unsent drafts must stay private.

## What Changes

- Let a live region view opt into a local filter. Lua controls matching and ordering.
- Allow a user to grant one loaded plugin access to two bounded excerpts for visible online threads in this client.
- Protect pending work, diagnostics and the fallback metadata-only workflow through reloads and revocation.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `plugin-regions` gains filtering and optional excerpt access shared with thread pickers.

## Impact

Client input, Lua worker, offline fixtures, operator thread reads, plugin documentation and tests. Preserve Ctrl+G, placement and the existing plugin manager. Publish the board in ORB-42.
