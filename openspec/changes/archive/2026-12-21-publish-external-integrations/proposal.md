# ORB-51 · External integration examples

## Why

A developer should be able to leave Orbmux in the background, notice a waiting agent on a Wayland desktop and prepare a reply from an editor. The existing public CLI and scoped grants can support this without running the dashboard.

## What Changes

- Publish a small event subscriber that raises a desktop notification for an online waiting thread and can print the same message in a terminal.
- Publish a portable command for piping an editor selection into a private draft on an explicit, buffer or checkout target.
- Exercise separate observer, editor and queue permissions with scripted agents, including route changes, restart, a lost reply and grant revocation.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `public-protocol` gains runnable client examples and a reproducible acceptance exercise.

## Impact

Add examples, automated checks and guide sections. Keep the v1 wire protocol, stored data, Ctrl+G, dashboard and existing grants unchanged.
