# ORB-71 · Evaluate Lua interactively

## Context

Evaluate a line or selection in an isolated Vim-editable scratch buffer. Small API experiments should be possible from inside a terminal without changing an installed plugin or sharing a composer’s private state.

## Decisions

- Distinguish `:lua` chunks and `:lua =expression` from the case-sensitive `:Lua` scratch buffer. Report conflicting registrations and show both spellings in help and completion. Display return values, printed output and safe errors.
- Use native Vim editing with explicit line and selection evaluation. Keep paste literal, preserve the current draft and return focus on close. Reset clears scratch globals and ephemeral history.
- Expose only public context queries for visible windows and thread summaries. Enforce time, memory, output and history bounds. Deny plugin handles, private content, storage, navigation, process access and protected actions.

## Implementation

The client owns one scratch document and up to 32 runs across its windows. A dedicated worker receives source and a copy of public fields. It has no client route or plugin registry. The playground creates a separate session from its synthetic data. Reset drops the worker and its reply channel, so a late result cannot repopulate history. The scratch document survives reset.

Enter runs the current logical line or exact Visual selection. Insert mode retains ordinary newlines. The command line rejects multiline or oversized pastes to avoid running a modified prefix. The document and evaluated source each have a 16 KiB limit. Runs get 100 ms, a 16 MiB Lua heap and at most 4 KiB or 64 output lines. Heap exhaustion resets the interpreter.

See the [console guide](../../../../docs/plugins.md#try-lua-in-the-client) for controls and [context.lua](../../../../examples/console/context.lua) for the example embedded in offline help.

## Verification

The [client tests](../../../../tests/plugin_console.rs) cover command conflicts, two independent clients, literal paste, exact selection, public data, resource failures and an intact composer. The [playground tests](../../../../tests/plugin_playground.rs) exercise a synthetic reader with an isolated profile. Unit tests cover the editor, interpreter, history eviction, small windows and late results.

[Milestone design](../../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../../docs/tasks/plugin-development.md)
