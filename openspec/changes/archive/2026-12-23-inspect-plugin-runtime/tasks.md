# ORB-70 · Inspect views and logs

Start after ORB-69. Max effort **Yes** (`ultra`).

- [x] 1.1 Add two views with colliding mappings and a recording editor. Check the winning source before and after reload. Max effort **Yes** (`ultra`).
- [x] 2.1 Implement both commands and the logging API. Verify filtering, eviction and command conflict diagnostics in a narrow pane. Max effort **Yes** (`ultra`).
- [x] 2.2 Exercise a retargeted file, malformed line, private read and log flood. Check editor invocations and scan output for private markers. Max effort **Yes** (`ultra`).
- [x] 3.1 Update offline help, completion and LuaLS. Trace an example mapping through a successful jump and a failed reload. Run `cargo test --locked --test plug_client --test plugin_placement --test interface_style --test plugin_draft_isolation`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate inspect-plugin-runtime --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
