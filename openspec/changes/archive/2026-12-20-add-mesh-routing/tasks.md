# ORB-47 · Mesh discovery and routing

Max effort **Yes** (`ultra`).

- [x] 1.1 Test two authorized paths to one destination, conflicting identities, scoped access and explicit direct access with temporary loopback orbs. Max effort **Yes** (`ultra`).
- [x] 2.1 Validate optional mesh IDs, pinned links and grant files. Test invalid configurations and verify that existing grants and presets retain their permissions. Max effort **Yes** (`ultra`).
- [x] 2.2 Implement scoped discovery, route inspection and deterministic selection. Test loops, hop limits, tie breaking, expiry, revocation and one row per thread in lists and event snapshots. Max effort **Yes** (`ultra`).
- [x] 2.3 Relay typed conversation and prompt requests. Verify path, session, scope and operation checks at each hop and no retry after failure or denial. Max effort **Yes** (`ultra`).
- [x] 2.4 Add `routes` and direct profiles to the CLI. Test filtering, identity mismatch, private error output and local defaults. Max effort **Yes** (`ultra`).
- [x] 3.1 Document and smoke-test the local and direct workflows and update the roadmap. Max effort **No** (`default`).
- [x] 3.2 Run the focused and locked Rust tests, validate the change, archive it and revalidate OpenSpec. Max effort **Yes** (`ultra`).
