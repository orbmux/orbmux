# ORB-60 · Ship the Lua dashboard

Start after ORB-56, ORB-59. Max effort **Yes** (`ultra`).

- [x] 1.1 Capture current launch, session restoration, host, archive, navigation and key behavior in terminal tests. Include explicit `--thread`, `--clean` and a remapped prefix. Max effort **Yes** (`ultra`).
- [x] 2.1 Ship the dashboard source and route normal startup through role resolution. Load the same source as an ordinary approved plugin to detect private hooks. Max effort **Yes** (`ultra`).
- [x] 3.1 Test disabling the default, startup failure, invalid reload and recovery. Run `cargo test --locked --test dashboard_rows --test thread_client --test plug_client --test terminal_switch`. Max effort **Yes** (`ultra`).
- [x] 4.1 Show how to copy and modify the bundled dashboard using offline help. Verify operation without Git or network on a fresh profile. Max effort **No** (`default`).
- [x] 5.1 Run `cargo test --locked` and `openspec validate bundle-lua-dashboard --strict`. Archive this change after its checks pass, update the roadmap links and validate all specs. Max effort **No** (`default`).
