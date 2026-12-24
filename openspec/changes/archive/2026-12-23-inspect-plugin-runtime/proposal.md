# ORB-70 · Inspect views and logs

Start after ORB-69. Max effort **Yes** (`ultra`).

## Why

An author debugging a board needs to see which mapping won, where it came from and why a callback failed without printing sensitive arguments.

## What Changes

- Show the focused window and effective registrations in `:Inspect`.
- Open verified locations only on an explicit editor jump.
- Filter bounded client-local `:Messages` by owner, severity and source.

## Capabilities

### New Capabilities

- `plugin-diagnostics` — Trace a key to its source and filter messages without exposing private data.

### Modified Capabilities

None.

## Impact

Extend `src/ui/client/command_line.rs`, `src/plugins/config.rs` and the runtime diagnostics, source and payload modules. Reuse the configured editor and preserve existing Plug health reports.

[Design](design.md) · [Requirements](specs/plugin-diagnostics/spec.md) · [Tasks](tasks.md)
