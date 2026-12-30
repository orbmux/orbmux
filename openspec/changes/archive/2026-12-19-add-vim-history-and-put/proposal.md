# ORB-32 · Grouped history and Vim put

## Why

A single word change can produce several text edits. Users need one undo command to recover the original draft and a way to reuse text captured by delete, change or yank.

## What Changes

- Group Insert sessions and changing operators into undo steps. Keep bracketed paste and put independent.
- Add Normal `u` and Ctrl+R with counts and a bounded history for each buffer.
- Put the unnamed register before or after a character or line. Support Visual replacement and counts.

## Capabilities

### New Capabilities

### Modified Capabilities

- `vim-commands` — Extend the native editor with history traversal and register puts.

## Impact

Only the private Rust editor is affected. The text buffer keeps its byte-exact reversal contract. The terminal, external editor shortcut Ctrl+G, prompt submission, Lua and daemon remain unchanged.
