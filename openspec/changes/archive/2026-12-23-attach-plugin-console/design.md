# ORB-72 · Debug a live plugin

## Context

Inspect an exposed table and call a live function on the intended instance. A scratch expression cannot explain why a particular live board has stale state. Authors need a deliberate way to inspect their own running code.

## Decisions

- Let a plugin opt in with `orb.dev.expose` and attach explicitly with `:Lua NAME`. Require an approved local development instance or an isolated playground instance. Identify the target and reject ambiguity.
- Allow inspection and mutation of exposed tables and calls to exposed functions under normal limits. Keep closure locals, debug facilities, unrelated plugins and restricted host actions unreachable, including through nested calls.
- Invalidate the attachment on a private read, revocation, reload or stop. Drop references and instance history, suppress any in-flight private result and require a fresh eligible instance for reattachment. Leaving development mode retires the debug instance.

## Implementation

The [runtime](../../../../src/plugins/runtime/debug.rs) resolves a single loaded local plugin with an active development watch, or the selected entry in a playground. It checks the source and dependency approvals before and after each run. Each attachment carries a generation, a unique instance number, a shared revocation flag and the current preview grant state. Reusing the same plugin name cannot revive an earlier attachment.

The [evaluator](../../../../src/plugins/runtime/exposed.rs) creates a fresh restricted VM per chunk. Only named plain tables and wrappers for exported functions enter the chunk. A bounded copy of table changes synchronizes before calls and at successful completion. The plugin worker calls the real function under a host operation guard. Edits made before a function fails can persist. The client refreshes affected views on completion, even if the operator has closed the console.

Each client keeps up to eight live editors with 32 results each. The editor, pending reply and history disappear when access ends. Evaluated instances suppress later log text and skip reload snapshots. Leaving development mode unloads a debugged instance. The operator can restore it with a full reload.

See the [guide](../../../../docs/plugins.md#debug-a-live-plugin) and [Counter example](../../../../examples/debug.orbmux/plugin/debug.lua).

## Verification

The [terminal tests](../../../../tests/plugin_debugging.rs) exercise identity, ambiguity, opt-in, history and redraws. [Worker tests](../../../../src/plugins/runtime/debug/tests.rs) cover stale targets, private input, mid-call permission changes and deferred diagnostics. [Evaluator tests](../../../../src/plugins/runtime/exposed/tests.rs) cover nested calls, plain data limits and recovery after timeouts.

[Milestone design](../../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../../docs/tasks/plugin-development.md)
