# ORB-93 · Find a thread from the project dashboard

Start after ORB-92. Max effort **Yes** (`ultra`).

## Why

A notification can identify a thread by address while the operator remembers its subject or the agent. Both routes should reach the same reader.

## What Changes

Extend the home with project and global views plus a separately installable, ranked `:Find` picker that searches as the user types.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `daily-workspace` — Open a waiting thread by name, project, provider, address or an allowed message tail.

## Impact

Use the public dashboard and thread picker callbacks. Keep host visibility, identity checks, native forms and private title rendering.

[Design](design.md) · [Requirements](specs/daily-workspace/spec.md) · [Tasks](tasks.md)
