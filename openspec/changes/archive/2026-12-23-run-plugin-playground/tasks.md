# ORB-68 · Run the terminal playground

Start after ORB-67. Max effort **Yes** (`ultra`).

- [x] 1.1 Add a private tmux test with a watched local board, a sentinel profile and a counting daemon endpoint. Assert no contact or profile writes. Max effort **Yes** (`ultra`).
- [x] 2.1 Implement target selection, synthetic default data, isolated state and real terminal rendering. Exercise commands, dashboard, reader and composer at both widths. Max effort **Yes** (`ultra`).
- [x] 2.2 Simulate Ctrl+G success and failure, invalid input and a crashing draw. Verify no real action and reliable exit or reset. Max effort **Yes** (`ultra`).
- [x] 3.1 Document CLI help and a Kanban launch against synthetic data. Compare existing fixture reports before and after the change. Run `cargo test --locked --test plug_test --test plugin_kanban --test interface_replacement --test bundled_composer`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate run-plugin-playground --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
