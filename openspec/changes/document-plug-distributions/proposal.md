# ORB-90 · Guide authors and recipients through sharing

Start after ORB-89. Max effort **No** (`default`).

## Why

One person wants a full dashboard and another wants a single board. Authors need a working example that lets both recipients start from the same configuration.

## What Changes

- Ship a small example distribution built from ordinary configuration and a portable plugin declaration.
- Explain source choices, local ownership, precedence, updates, compatibility and recovery using installed help and public examples.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `plugin-authoring` — Publish a shareable configuration using ordinary files and the installed help.

## Impact

Extend the author guide, `docs/plugins.md`, `docs/lua/plug.lua`, installed Plug help and example tests. Keep all examples usable without a hosted registry.

[Design](design.md) · [Requirements](specs/plugin-authoring/spec.md) · [Tasks](tasks.md)
