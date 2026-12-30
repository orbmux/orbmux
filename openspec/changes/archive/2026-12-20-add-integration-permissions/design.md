# ORB-44 · Scoped access to public reads

## Context

The [protocol design](../../../../docs/superpowers/specs/2026-12-20-public-protocol-design.md) separates operator duties from integration access. ORB-43 publishes only two operations. The dashboard already records workspace membership by full owning session address.

## Goals / Non-Goals

An operator can issue a credential while the daemon is running or stopped. Each request uses current permissions and saved membership. Existing operators retain the same response and error contract. No public admin, conversation, decision, prompt, event or relay endpoints are added.

## Decisions

Use `orbmux integration grant NAME --scope SCOPE`, `integration list` and `integration revoke NAME` on the granting machine. Require an explicit scope. Use the existing directory lock and atomic private snapshots for grant edits. Keep the token out of command arguments and saved state. Return it once in the grant JSON. Issue random credentials in a distinct format and reject that format for configured operator, reviewer, peer and host-link tokens. Match the digest against the current local registry. Do not send integration credentials through host links.

Store an explicit set of granted operations. Discovery is implicit. The four named presets currently grant exactly `capabilities.read` and `threads.list`. The custom preset accepts individual supported reads. Future grants for readers can include conversation and result reads, editors can create threads and submit prompts, and orchestrators can delegate or control execution. These roles confer no future rights on existing tokens. Decisions require separate authorization tied to the exact thread, turn and request when implemented.

A thread matches its full execution address. A session matches the full owning address. A host matches execution host only. An orb includes all visible descendants. A named workspace must exist when granted. Resolve it from the granting orb's saved sessions on each list, independent of pane selection, archive filters and route. Missing membership matches nothing. Reject ambiguous membership. Apply the same rules to offline rows.

## Risks / Trade-offs

The registry and workspace files are small, so read them on demand outside the async executor. A completed revoke applies to subsequent requests. A read already authorized can finish. No long-running stream exists yet. Future stream delivery must recheck grants. An invalid registry must fail closed for integrations while the operator can still inspect the daemon. A grant follows its named scope if the same name or address is reused. Revoke before repurposing it.

## Rollout

An absent registry means there are no grants. Existing clients continue using their current credentials. Preserve the private registry across normal restarts. Restoring an old registry can restore revoked grants.
