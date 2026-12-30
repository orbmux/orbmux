# ORB-94 · Browse agents on a live Kanban board

Start after ORB-93. Max effort **No** (`default`).

## Why

While agents run, the operator needs to distinguish questions, active turns and reviewable work without opening every conversation.

## What Changes

Package the live board as an independent plugin with a portable declaration, `:Kanban`, local motion, filtering and reader return.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `daily-workspace` — Navigate live cards at two widths and return from the reader to the same thread.

## Impact

Adapt the public Kanban example and live regions. Preserve user placement and existing daemon statuses. This board needs no writable task store.

[Design](design.md) · [Requirements](specs/daily-workspace/spec.md) · [Tasks](tasks.md)
