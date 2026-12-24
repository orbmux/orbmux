# ORB-45 · Universal CLI

## Why

Editors and scripts need to find a thread, inspect its conversation or prepare an unsent prompt without running a dashboard or reading the operator configuration.

## What Changes

- Expose v1 discovery, filtered thread listing, conversation reads, composition and explicit submission through the CLI. Accept multiline stdin, return JSON and document process exit codes.
- Authorize each new operation separately on the execution orb. Preserve existing grant permissions, private drafts, operator commands and Ctrl+G.
- Keep remote forwarding, subscriptions and checkout bindings for their own changes.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `public-protocol` adds a CLI client and scoped conversation and prompt operations.

## Impact

The Rust CLI, existing loopback daemon, grant presets, public guide and tests change. No new listener, storage migration or editor dependency is required.
