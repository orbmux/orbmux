# ORB-62 · Replace the composer

Start after ORB-58, ORB-61. Max effort **Yes** (`ultra`).

## Why

A replacement composer should be able to arrange the prompt area, add controls and offer native Vim editing while keeping the operator's external editor and draft intact.

## What Changes

- Move ordinary composer presentation to a bundled Lua plugin using a public editor region.
- Support choosing the composer independently, including configurations that disable all three bundled providers. Preserve Ctrl+G, review and delivery semantics.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `prompt-editor` — Bundled and third-party Lua composers using the shared private editor.

## Impact

Connect role selection, editor viewports, provider controls and the draft store. Retain the current bundled input behavior and the Rust-only clean path.

[Design](design.md) · [Requirements](specs/prompt-editor/spec.md) · [Tasks](tasks.md)
