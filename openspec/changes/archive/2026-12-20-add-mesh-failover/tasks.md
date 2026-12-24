# ORB-48 · Failover and deduplication

Max effort **Yes** (`ultra`).

- [x] 1.1 Reproduce a lost reply after a remote turn starts. Check recovery over another path, one worker turn and event resumption. Max effort **Yes** (`ultra`).
- [x] 2.1 Persist prompt bindings and commit execution receipts atomically. Test catalog migration, failed writes, concurrent repeats, restart and conflicting reuse. Max effort **Yes** (`ultra`).
- [x] 2.2 Check current access and target identity on every attempt. Test revocation, changed bindings and repeated draft and submission receipts. Max effort **Yes** (`ultra`).
- [x] 2.3 Limit failover to one authorized alternate first hop. Verify denial, malformed replies, stale paths and old peers stop the request. Max effort **Yes** (`ultra`).
- [x] 2.4 Add `--operation-id` and capability checks. Verify invalid IDs, receipt matching, exit codes and unchanged requests without IDs. Max effort **No** (`default`).
- [x] 3.1 Document safe retries, check the CLI examples and update the roadmap. Max effort **No** (`default`).
- [x] 3.2 Run focused and locked Rust tests, validate the change, archive it and revalidate OpenSpec. Max effort **Yes** (`ultra`).
