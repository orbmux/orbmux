# ORB-75 · Persist local plugin data

Start after ORB-72. Max effort **Yes** (`ultra`).

- [x] 1.1 Add two-client tests for durable acknowledgement, crash recovery, false values, deletion and stale writers. Verify exact revisions. Max effort **Yes** (`ultra`).
- [x] 2.1 Implement source-bound storage, worker notifications and cancellation. Verify approved upgrades preserve data and name reuse does not. Max effort **Yes** (`ultra`).
- [x] 2.2 Inject corruption, quota pressure, concurrent writes and private reads. Check intact records, no marker on disk and no callback after retirement. Max effort **Yes** (`ultra`).
- [x] 3.1 Publish the local API, limits and LuaLS definitions. Run a preferences example across two restarts and a playground reset. Run `cargo test --locked --test plug_client --test plug_sharing --test plugin_draft_isolation`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate persist-local-plugin-data --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
