# ORB-52 · Open a Lua dashboard

Start after ORB-51. Max effort **Yes** (`ultra`).

- [x] 1.1 Add a private tmux regression in `tests/terminal_switch.rs` with a Lua root, duplicate thread IDs and a pending request. Assert the first frame and exact pane return. Max effort **Yes** (`ultra`).
- [x] 2.1 Separate the window services from list presentation. Add a test that fails if the native dashboard is created or polled during the custom round trip. Max effort **Yes** (`ultra`).
- [x] 3.1 Register a named root through the public runtime and user config. Test a personal script, an approved plugin, missing approval, failed reload and a clean start. Max effort **Yes** (`ultra`).
- [x] 4.1 Exercise filter, Enter, Backspace, an offline target and direct `--thread` entry. Run `cargo test --locked --test terminal_switch --test plugin_live_regions --test plug_client`. Max effort **Yes** (`ultra`).
- [x] 5.1 Document a minimal root with a fixture and LuaLS types. Verify the example offline and in a new profile. Max effort **No** (`default`).
- [x] 6.1 Run `cargo test --locked` and `openspec validate mount-lua-dashboard --strict`. Archive this change after its checks pass, update the roadmap links and validate all specs. Max effort **No** (`default`).
