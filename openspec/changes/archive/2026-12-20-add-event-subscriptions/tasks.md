# ORB-46 · Event subscriptions

Max effort **Yes** (`ultra`).

- [x] 1.1 Test all three subscription modes, expiry, scoped replay, redaction and revocation against the existing API and CLI. Max effort **Yes** (`ultra`).
- [x] 2.1 Capture committed local and observed remote transitions. Verify stable event IDs, bounded history, atomic snapshot continuation and conflict recovery. Max effort **Yes** (`ultra`).
- [x] 2.2 Enforce explicit permissions, recheck on delivery and test idle revocation and workspace edits. Max effort **Yes** (`ultra`).
- [x] 2.3 Implement and test JSON Lines streaming, mode validation, split frames, terminal errors and process exits. Max effort **Yes** (`ultra`).
- [x] 3.1 Document and smoke-test subscriptions and update the roadmap. Max effort **No** (`default`).
- [x] 3.2 Run the focused and locked Rust tests, validate the change, archive it and revalidate OpenSpec. Max effort **Yes** (`ultra`).
