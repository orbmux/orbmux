# ORB-97 · Review the public APIs against daily use

Start after ORB-96. Max effort **Yes** (`ultra`).

## Why

A distribution can appear usable in the source checkout while relying on privileged internals. The first release should reveal which workflows another plugin author can reproduce.

## What Changes

Run the workspace from installed tools and document each required behavior, public entry point, observed result and remaining limitation.

Fix a reproduced blocker in the host picker. When a refresh drops the selected address, require a deliberate selection before Enter can open another result. Leave the Lua callback signature and query editing behavior intact.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `daily-workspace` — Reproduce any remaining limitations and distinguish release blockers from optional improvements.
- `plugin-thread-summaries` — Preserve identity on live picker refreshes and clear a vanished selection.

## Impact

Record evidence in a decision report. Route any demonstrated release blocker to a narrowly scoped public API proposal. No general expansion of plugin authority is planned.

[Design](design.md) · [Requirements](specs/daily-workspace/spec.md) · [Tasks](tasks.md)
