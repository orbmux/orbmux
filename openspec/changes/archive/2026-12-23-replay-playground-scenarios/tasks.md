# ORB-69 · Replay agent scenarios

Start after ORB-68. Max effort **Yes** (`ultra`).

- [x] 1.1 Write a two-host fixture and a restricted Lua scenario. Compare checkpoints for two replays at each supported test width. Max effort **Yes** (`ultra`).
- [x] 2.1 Implement the Play commands, deterministic event dispatch and a headless entry point. Check that events reach the intended address only. Max effort **Yes** (`ultra`).
- [x] 2.2 Test reset during a delayed response, an invalid transition and a nonterminating script. Verify stable failures and no live-mode registration. Max effort **Yes** (`ultra`).
- [x] 3.1 Publish the scenario, LuaLS declarations and CI command. Run one passing case and one failing assertion from the guide. Run `cargo test --locked --test plug_test --test plugin_live_regions --test plugin_dashboard_safety`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate replay-playground-scenarios --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
