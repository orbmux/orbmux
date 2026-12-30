# ORB-64 · Repeat the author workflow

Start after ORB-63. Max effort **No** (`default`).

## Why

The migration is successful when an author can build a complete replacement from the guide and a second user can install it without changing Rust.

## What Changes

- Provide independent dashboard, reader and composer examples plus a user configuration connecting them.
- Publish a synthetic fixture, offline instructions and a real terminal exercise covering partial replacement, full replacement, failure and recovery.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `plugin-examples` — A reproducible, public-only interface replacement exercise.

## Impact

Add public examples, agreement checks for help and LuaLS definitions, installation instructions and an authoring report. No new runtime privileges or dependencies on personal configuration.

[Design](design.md) · [Requirements](specs/plugin-examples/spec.md) · [Tasks](tasks.md)
