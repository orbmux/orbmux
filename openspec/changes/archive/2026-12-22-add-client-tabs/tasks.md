# ORB-54 · Switch tabs

Start after ORB-53. Max effort **Yes** (`ultra`).

- [x] 1.1 Test a second tab using the same view with a different workspace, selection, mapping and zoom. Include another attached terminal. Max effort **Yes** (`ultra`).
- [x] 2.1 Add tab commands, factories and per-tab focus. Verify v1 named buffer sharing and a single status transition when two windows see the same thread. Max effort **Yes** (`ultra`).
- [x] 3.1 Test close during refresh, last-tab handling and hiding a stale selection. Run `cargo test --locked --test terminal_switch --test plugin_buffers --test plug_client`. Max effort **Yes** (`ultra`).
- [x] 4.1 Document tab commands, local vs client state and the difference between tabs, workspaces and tmux windows. Exercise them through help. Max effort **No** (`default`).
- [x] 5.1 Run `cargo test --locked` and `openspec validate add-client-tabs --strict`. Archive this change after its checks pass, update the roadmap links and validate all specs. Max effort **No** (`default`).
