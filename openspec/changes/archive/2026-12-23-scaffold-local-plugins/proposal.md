# ORB-73 · Generate a runnable plugin

Start after ORB-69. Max effort **No** (`default`).

## Why

A first-time author should be able to create and run a complete local plugin using only an installed Orbmux binary and a text editor.

## What Changes

- Create a minimal project with `orbmux plug new my-board`.
- Validate the project name and destination before writing.
- Keep creation independent of personal configuration and network access.

## Capabilities

### New Capabilities

- `plugin-scaffolding` — Create a project and run its fixture and playground from the generated README.

### Modified Capabilities

None.

## Impact

Extend `src/plugins/cli.rs` with bundled template files and cover the generated project using the existing fixture runner, CLI and example tests.

[Design](design.md) · [Requirements](specs/plugin-scaffolding/spec.md) · [Tasks](tasks.md)
