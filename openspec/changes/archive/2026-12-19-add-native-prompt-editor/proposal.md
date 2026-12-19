# ORB-33 · Edit prompts and replies with Vim keys

## Why

A long prompt often needs a small correction several lines back. Users should be able to make that edit inside the pane and review it before sending.

## What Changes

- F3 opens the native editor on the active draft and returns to ordinary composition.
- Show a wrapped viewport with a caret, selection, mode and return hint.
- Keep host selection, parking, delivery and the Ctrl+G external editor in the composer.

## Capabilities

### New Capabilities

- `prompt-editor` — Safe editing of new prompts, replies and answers inside their pane.

### Modified Capabilities

## Impact

The Rust terminal client uses the existing text buffer and Vim command engine. The daemon protocol, Lua API, dependencies and external editor invocation stay unchanged.
