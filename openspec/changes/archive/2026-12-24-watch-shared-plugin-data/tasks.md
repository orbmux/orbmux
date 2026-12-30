# ORB-77 · Synchronize connected clients

Start after ORB-76. Max effort **Yes** (`ultra`).

- [x] 1.1 Test two connected clients with concurrent subscription and mutation. Compare observed revisions and exact selection before and after the edit. Max effort **Yes** (`ultra`).
- [x] 2.1 Implement asynchronous reads, conditional writes and scoped watches. Verify deletion, cancellation, freshness and redraw from another profile. Max effort **Yes** (`ultra`).
- [x] 2.2 Inject duplicate, missing, delayed and recursive events and revoke a subscription mid-flight. Assert bounded recovery with no protected action. Max effort **Yes** (`ultra`).
- [x] 3.1 Update protocol examples, LuaLS and offline help. Run the two-board example against a private daemon and verify local filter retention. Run `cargo test --locked --test public_protocol --test plugin_connections --test plugin_live_regions`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate watch-shared-plugin-data --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
