# ORB-57 · Recover shared drafts

Start after ORB-54. Max effort **Yes** (`ultra`).

## Why

Two windows editing the same thread need one draft, even when the user leaves a reply open and restarts the machine. Closing a view must be safe.

## What Changes

- Share the same target's Rust buffer and in-memory undo history across windows. Persist text, target and last active caret privately on the local machine.
- **BREAKING** Esc when exiting the composer now closes that view and retains its draft. Provide a separate discard command to erase the draft across all views and recovery storage.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `prompt-editor` — Shared recoverable drafts, view closure and explicit discard.

## Impact

Update composer state, local storage and recovery UI. Preserve external editor, F5 and provider behavior. The daemon's public protocol and queues gain no draft reads.

[Design](design.md) · [Requirements](specs/prompt-editor/spec.md) · [Tasks](tasks.md)
