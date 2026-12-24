# ORB-68 · Run the terminal playground

Start after ORB-67. Max effort **Yes** (`ultra`).

## Why

The offline runner checks declarations, but authors need to try actual keys, focus and resizing before using a live workspace.

## What Changes

- Start with `orbmux plug playground PATH` and optional fixture and target selectors.
- Run the real renderer and input paths with an isolated backend.
- Keep production resources unreachable throughout the session.

## Capabilities

### New Capabilities

- `plugin-playground` — Open a local plugin with synthetic threads in an isolated terminal.

### Modified Capabilities

None.

## Impact

Extend `src/plugins/cli.rs`, `src/plugins/runtime/fixture.rs` and the terminal client with an isolated data source. Preserve existing `plug test` JSON and command disambiguation.

[Design](design.md) · [Requirements](specs/plugin-playground/spec.md) · [Tasks](tasks.md)
