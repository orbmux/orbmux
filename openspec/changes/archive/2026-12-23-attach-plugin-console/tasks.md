# ORB-72 · Debug a live plugin

Start after ORB-71. Max effort **Yes** (`ultra`).

- [x] 1.1 Test two boards with separate exposed state and a third without exports. Verify identity and refusal of ambiguous targets. Max effort **Yes** (`ultra`).
- [x] 2.1 Implement exposure, explicit attach and generation checks. Verify table mutation and bounded function calls on one instance only. Max effort **Yes** (`ultra`).
- [x] 2.2 Test a nested protected action, timeout, reload, stop, revocation and first private read. Confirm stale handles fail and logs stay clean. Max effort **Yes** (`ultra`).
- [x] 3.1 Add help and LuaLS for exposure and attachment. Exercise an example, then reload to remove a live edit. Run `cargo test --locked --test plug_client --test plugin_connections --test plugin_draft_isolation --test plugin_preview_access`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate attach-plugin-console --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
