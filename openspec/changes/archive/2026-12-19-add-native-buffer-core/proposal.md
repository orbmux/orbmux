# ORB-30 · Native text buffers

## Why

Editing a multiline prompt and editing a plugin scratchpad both require predictable cursor movement through Unicode text. A shared buffer gives both the same behavior and keeps native editing available on hosts without Neovim.

## What Changes

- Add a native, in-memory Rust buffer with logical lines, grapheme-aware movement and multiline range edits.
- Record each change so later Vim operators can undo it exactly, including edits that join adjacent characters.
- Exercise the engine independently of terminal input, rendering and plugin callbacks.

## Capabilities

### New Capabilities

- `text-buffer` — Store and edit multiline text, move a caret by grapheme or display column, and reverse a change.

### Modified Capabilities

## Impact

The Rust client gains a private editor module and unit tests. Existing prompt bindings, external editing, the daemon, persisted data and public Lua API stay unchanged. Reuse the Unicode libraries already in the crate.

The [native editing roadmap](../../../../docs/superpowers/specs/2026-12-19-native-editing-design.md) places Vim commands, the built-in composer and plugin buffers in later changes. This change ends when the document operations pass their tests.
