# ORB-49 · Offline queues

Max effort **Yes** (`ultra`).

- [x] 1.1 Reproduce an offline submission across origin restart and reconnection with temporary mesh orbs. Verify that the default policy holds it until explicit release. Max effort **Yes** (`ultra`).
- [x] 2.1 Store the queue in catalog v12. Test migration, durable identity and deadline checks, failed checkpoints and interrupted delivery recovery. Max effort **Yes** (`ultra`).
- [x] 2.2 Enforce scoped queue access and operator review. Test grant revocation and replacement, owner isolation, text privacy and conflicting operation IDs. Max effort **Yes** (`ultra`).
- [x] 2.3 Implement review, automatic delivery and rejection with per-host overrides. Test cancellation, expiry, blocked delivery, destination changes and reconciliation of a lost reply without a second turn. Max effort **Yes** (`ultra`).
- [x] 2.4 Add queue commands and response validation. Test argument limits, capability checks, pinned profiles, exit codes and redaction. Max effort **No** (`default`).
- [x] 3.1 Document and smoke-test the CLI workflow and policies, explain the upgrade and update the roadmap. Max effort **No** (`default`).
- [x] 3.2 Run focused and locked Rust tests, validate the change, archive it and revalidate OpenSpec. Max effort **Yes** (`ultra`).
