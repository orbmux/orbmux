# ORB-43 · Public protocol v1

Max effort **Yes** (`ultra`). Keep this change open until the behavior and compatibility checks pass.

## 1. Specify the wire contract

- [x] 1.1 Add synthetic JSON examples and an independent consumer to `tests/public_protocol.rs`. Check required fields, unknown extra fields and operations, nullable fields, the eight initial statuses and unsupported majors. Max effort **Yes** (`ultra`).
- [x] 1.2 Start a private test orb, request both proposed routes and confirm the new tests fail against the current daemon. Record the legacy shapes of `list`, `hosts` and `status` for regression checks. Max effort **No** (`default`).

## 2. Serve read-only operator requests

- [x] 2.1 Mount the versioned router and serve capabilities with the existing operator credential. Verify 401 for missing, invalid, reviewer, peer and parent credentials before discovery. Check bad queries, unsupported versions and mutation attempts. Max effort **Yes** (`ultra`).
- [x] 2.2 Implement the public thread projection and error mapping. Test the exact allowlist, neutral labels, explicit renames, pending request kinds, archived sessions, deterministic order and an empty catalog view. Search serialized responses for synthetic private markers. Max effort **Yes** (`ultra`).
- [x] 2.3 Test a cold cache and missing or imported sessions with controlled snapshots. Verify that reads cause no polling, cache writes or session reconciliation. Exercise two hops, duplicate local IDs, distinct owners and stale names. Max effort **Yes** (`ultra`).
- [x] 2.4 Test a disconnected relay, malformed reply, downstream conflict and recovery. Distinguish cached offline rows from a conflict visible at the serving orb (409). Test the generic local error mapping (500) with a synthetic private marker. Max effort **Yes** (`ultra`).

## 3. Publish and verify

- [x] 3.1 Publish the operator-only contract in `docs/public-protocol.md`, link it from the README and test its examples with the independent consumer. Label scoped grants and upcoming operations as future work. Max effort **No** (`default`).
- [x] 3.2 Run `cargo test --locked --test public_protocol --test host_tree --test reviewer_plugin --test plug_client`, then `cargo test --locked`. Confirm existing clients still work without v1 changes. Max effort **Yes** (`ultra`).
- [x] 3.3 Update the roadmap, run `openspec validate define-public-protocol-v1 --strict`, archive the completed change, update links and run `openspec validate --all --strict`. Max effort **No** (`default`).
