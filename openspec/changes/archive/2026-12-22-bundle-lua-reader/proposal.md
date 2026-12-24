# ORB-61 · Replace the reader

Start after ORB-60. Max effort **Yes** (`ultra`).

## Why

Readers should present streams and pending decisions in their own layout while keeping the original request, result and draft protected.

## What Changes

- Bundle a Lua reader and let users independently select another reader for an opened thread.
- Expose stable entry handles, live host rendering and separately authorized transcript text. Keep decision input and target checks in the client.

## Capabilities

### New Capabilities

- `conversation-reader` — Replaceable Lua readers and a scoped conversation model.

### Modified Capabilities

None.

## Impact

Separate client conversation data and actions from presentation. Keep existing picker excerpt limits, public v1 responses and preview grants unchanged.

[Design](design.md) · [Requirements](specs/conversation-reader/spec.md) · [Tasks](tasks.md)
