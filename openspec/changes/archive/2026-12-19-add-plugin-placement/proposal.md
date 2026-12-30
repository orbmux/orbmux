# ORB-36 · User-controlled plugin placement

## Why

A notebook can share a screen with the current conversation or open briefly above it. Authors should write one interface and users should choose where to put it.

## What Changes

- Allow an optional placement table in the user's Plug configuration for personal and installed plugin names.
- Open the same buffer or canvas in the current pane, in a split below or to the right, or in a centered popup.
- Keep layout, focus, callbacks, recovery and terminal clipping inside the client.

## Capabilities

### New Capabilities

- `plugin-placement` — Configuring and managing the location of buffer views.

### Modified Capabilities

## Impact

Extends the configuration reader, interactive client and Lua worker routing. Existing scripts, external tmux layout, daemon data and Ctrl+G keep their behavior. The author API and fixture reports stay independent of user preferences.
