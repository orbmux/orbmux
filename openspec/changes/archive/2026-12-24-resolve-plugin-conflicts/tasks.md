# ORB-79 · Resolve competing edits

Start after ORB-78. Max effort **Yes** (`ultra`).

- [x] 1.1 Test A to B to C against D, including an already acknowledged B and deletion. Check whole-sequence resolution and recovery without a plugin. Max effort **Yes** (`ultra`).
- [x] 2.1 Implement manual review and policy precedence with a restricted Lua resolver. Verify all four policies, explicit deletion and deferral. Max effort **Yes** (`ultra`).
- [x] 2.2 Race edits, revocation and restart against a resolution. Assert no duplicate writes, lost versions or externally visible resolver effects. Max effort **Yes** (`ultra`).
- [x] 3.1 Add LuaLS types, help and a runnable three-way merge scenario. Compare manual review with the recorded result after replay. Run `cargo test --locked --test offline_cli --test public_protocol --test plug_test`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate resolve-plugin-conflicts --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
