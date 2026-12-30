# ORB-31 · Vim commands for native buffers

## Why

A user editing a draft or a plugin scratchpad should be able to change a word with `cw` or remove two lines with `2dd`. The text buffer supports these edits, but each view needs a way to interpret the keys and identify the intended range.

## What Changes

- Give each view Normal, Insert and characterwise Visual modes, a cursor and cancellable command prefixes.
- Resolve motions and counted operators over logical lines and graphemes. Capture the selected text and its shape for later puts.
- Handle typed text and literal paste in memory. Return the existing reversal record for each edit.

## Capabilities

### New Capabilities

- `vim-commands` — Interpret a native subset of Vim keys against a text buffer.

### Modified Capabilities

## Impact

Only the private Rust editor and its tests change. The existing `text-buffer` contract stays intact. ORB-32 adds put and grouped history. ORB-33 connects the composer. Ctrl+G, terminal input, submission, the daemon and the Lua API keep their existing behavior. No new dependency is required.
