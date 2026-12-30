# ORB-45 · Universal CLI

## Context

An editor can pass a selected range on stdin. The daemon owns the durable thread and the user may already have a private draft or an unanswered request.

## Decisions

- A scoped client supplies a loopback address and a private grant JSON file together. Read the token only from that file. Require an explicit execution address for targeted integration calls. Local operators may use the configured thread for reads and composition. Always require an explicit target for submission.
- Discover operations on v1 before sending content. Check each response version, preserve additive fields, filter statuses locally and never retry a write through another route. A transport failure can leave delivery uncertain.
- List the existing tree. Serve conversation and prompt requests only on the granting execution orb until authenticated forwarding is defined. Match the current owning session and workspace on the server. Return the same error for unknown, hidden, archived and remote targets.
- Project submitted user prompts, completed assistant text and results from verified turns. Exclude requests, tool events, private drafts and queued input. Keep the existing plugin excerpt limits.
- Composition stores a durable draft for operator review. Submission queues only the supplied text. Check the target and conflicts under the same runtime lock as the edit. Preserve existing drafts, pending requests and results awaiting review.
- Keep each grant's persisted operation list authoritative. A new reader gains conversation access. A new editor can compose and submit. Combine permissions explicitly with a custom grant.

## Verification

Exercise independent CLI processes against temporary orbs, including old grants, real worker claims, denied writes, malformed input, revocation and failure exits. Check direct HTTP behavior, run the locked Rust suite and validate the archived specification.
