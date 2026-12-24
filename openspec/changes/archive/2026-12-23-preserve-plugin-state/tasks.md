# ORB-66 · Carry state through reload

Start after ORB-65. Max effort **Yes** (`ultra`).

- [x] 1.1 Add lifecycle order tests for cold start, success, failure and disablement. Assert no duplicate teardown or duplicate callbacks. Max effort **Yes** (`ultra`).
- [x] 2.1 Implement hook registration, bounded copying and per-view restoration. Verify filters, editable text, carets and a pending composer across two tabs. Max effort **Yes** (`ultra`).
- [x] 2.2 Test stale selection, revoked access, invalid data and hook timeouts. Confirm no private marker in snapshots, diagnostics or pending jobs. Max effort **Yes** (`ultra`).
- [x] 3.1 Ship a collapsed-column example, LuaLS signatures and help. Run the example through success and a deliberately failed restore. Run `cargo test --locked --test plugin_buffers --test window_layouts --test plugin_draft_isolation --test plugin_preview_access`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate preserve-plugin-state --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
