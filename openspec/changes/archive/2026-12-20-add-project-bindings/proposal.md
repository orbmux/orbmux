# ORB-50 · Project and thread bindings

## Why

Editors should be able to ask the same orb which thread belongs to a checkout. Users also need a way to send one buffer to another thread without changing the project's destination for everyone else.

## What Changes

- Let the operator set or clear a shared checkout binding. Allow an authorized editor to resolve it or pin another thread in a buffer.
- Accept opt-in project and buffer selectors on conversation, compose and submit. Keep existing explicit commands, drafts, queue semantics and Ctrl+G intact.
- Check the target when resolving and again when acting. Stop on an unavailable, ambiguous or changed destination.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `public-protocol` gains checkout identity, scoped resolution and checks for bound operations.

## Impact

The CLI computes an opaque Git checkout key. The daemon stores shared bindings in catalog v13. Clients retain individual buffer pins. Issued credentials retain their current permissions.
