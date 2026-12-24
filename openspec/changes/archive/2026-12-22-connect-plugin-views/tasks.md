# ORB-55 · Connect plugins

Start after ORB-54. Max effort **Yes** (`ultra`).

- [x] 1.1 Exercise selection, focus, an ordinary buffer change and a custom event in fixtures. Check v1 `ThreadEnter` argument compatibility and status deduplication. Max effort **Yes** (`ultra`).
- [x] 2.1 Add named exports, scope checks and a bounded dispatch queue. Test forged events, cycles, reload, delayed disclosure and stale targets. Max effort **Yes** (`ultra`).
- [x] 3.1 Use two independent plugin sources in a private terminal. Test preview, pin, Enter and Backspace with duplicate IDs across hosts. Run `cargo test --locked --test plugin_live_regions --test plug_client --test plug_test`. Max effort **Yes** (`ultra`).
- [x] 4.1 Publish a personal wiring script and type its event context in LuaLS. Verify removing one link leaves the other working. Max effort **No** (`default`).
- [x] 5.1 Run `cargo test --locked` and `openspec validate connect-plugin-views --strict`. Archive this change after its checks pass, update the roadmap links and validate all specs. Max effort **No** (`default`).
