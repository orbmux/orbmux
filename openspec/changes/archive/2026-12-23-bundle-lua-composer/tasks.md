# ORB-62 · Replace the composer

Start after ORB-58, ORB-61. Max effort **Yes** (`ultra`).

- [x] 1.1 Extend Ctrl+G, provider selection, paste, F3 and F5 tests to bundled and custom composers. Cover failed editor return, new prompts, replies and overlapping questions. Max effort **Yes** (`ultra`).
- [x] 2.1 Mount the private editor region, implement opt-in native editing and verify that an ungranted view cannot access draft text, keystrokes or registers. Max effort **Yes** (`ultra`).
- [x] 3.1 Exercise every reader and composer combination, including all bundled providers disabled, and verify one targeted send. Run `cargo test --locked --test plug_client --test thread_client --test terminal_switch --test plugin_buffers`. Max effort **Yes** (`ultra`).
- [x] 4.1 Publish the minimal composer and verify the example with no draft grants and with the formatter enabled. Max effort **No** (`default`).
- [x] 5.1 Run `cargo test --locked` and `openspec validate bundle-lua-composer --strict`. Archive this change after its checks pass, update the roadmap links and validate all specs. Max effort **No** (`default`).
