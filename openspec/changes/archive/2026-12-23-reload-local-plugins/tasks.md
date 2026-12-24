# ORB-65 · Reload one local plugin

Start after ORB-64. Max effort **Yes** (`ultra`).

- [x] 1.1 Add an integration test with two consumers, a deferred consumer and an unrelated counter. Change a shared module and assert only the loaded consumers adopt it. Max effort **Yes** (`ultra`).
- [x] 2.1 Implement source validation, group staging and atomic activation for named local reload. Add named view factories and migrate the Kanban example. Verify that only new mappings respond after commit and the opening command ran once. Max effort **Yes** (`ultra`).
- [x] 2.2 Inject a failed factory, a late navigation reply and a root swap. Check rollback, revocation and draft retention with two windows open. Max effort **Yes** (`ultra`).
- [x] 3.1 Document named versus full reload, factory migration and LuaLS declarations. Verify both reload paths against a local checkout. Run `cargo test --locked --test plug_client --test plugin_connections --test plugin_dashboard --test interface_style --test plugin_kanban --test plugin_reload --test client_drafts`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate reload-local-plugins --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
