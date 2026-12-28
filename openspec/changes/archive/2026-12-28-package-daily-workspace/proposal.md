# ORB-92 · Install the daily Lua workspace

Start after ORB-91. Max effort **No** (`default`).

## Why

The sharing walkthrough proves the manager works with fixtures. A new operator still has to assemble a workspace before starting an agent.

## What Changes

Prepare a separate, ordinary Git distribution with a working Lua dashboard, portable plugin declarations, tested revisions and installation instructions for fresh and existing profiles.

## Capabilities

### New Capabilities

- `daily-workspace` — Install a usable home in a fresh profile and reach the first prompt without tmux.

### Modified Capabilities

None.

## Impact

The new repository owns configuration, plugin references and its smoke tests. Keep the existing Plug resolver, bundled reader, bundled composer and Rust package version.

[Design](design.md) · [Requirements](specs/daily-workspace/spec.md) · [Tasks](tasks.md)
