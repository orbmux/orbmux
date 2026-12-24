# ORB-47 · Mesh discovery and routing

## Why

A developer working on a laptop can reach a build host through two trusted relays. Their dashboard should show one thread, explain which route Orbmux selected and let them act on that thread without moving its session or sharing operator access.

## What Changes

- Allow an orb to opt into discovery with a stable UUID and individually authorized loopback links.
- Add scoped route inspection and merge validated mesh summaries into the existing public list and event stream.
- Route conversation reads, composition and submission through the local orb by default. Allow an explicit direct profile pinned to the intended orb.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `public-protocol` gains mesh discovery, deterministic route selection, per-hop permission checks and direct CLI profiles.

## Impact

The v1 daemon, public CLI, configuration and grant model change. Existing grants, the operator host tree and private interfaces retain their behavior. ORB-48 covers retries and failover. ORB-49 covers offline delivery.
