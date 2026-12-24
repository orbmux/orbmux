# ORB-78 · Queue offline data edits

Start after ORB-77. Max effort **Yes** (`ultra`).

- [x] 1.1 Simulate offline edits, deletion, restart and reconnect in two profiles. Assert the exact server revision and retained order for each key. Max effort **Yes** (`ultra`).
- [x] 2.1 Implement admission, durable queueing, receipt reconciliation and blocked-work controls. Verify restart at every acknowledgement boundary. Max effort **Yes** (`ultra`).
- [x] 2.2 Exercise quota exhaustion, identity replacement, revoked grants and expired receipts. Check pending records survive and no prompt or credential reaches the queue. Max effort **Yes** (`ultra`).
- [x] 3.1 Document pending indicators, expiry and recovery. Replay a lost receipt and an explicit blocked-work discard using the published steps. Run `cargo test --locked --test offline_cli --test public_protocol --test plugin_draft_isolation`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate sync-offline-plugin-data --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
