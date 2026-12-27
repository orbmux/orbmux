# ORB-88 · Update a plugin independently

Start after ORB-87. Max effort **Yes** (`ultra`).

- [ ] 1.1 Test with A installed, B recommended by the distribution and C available upstream. Compare ordinary tracking, a named update, a pin, a fixed ref and shared dependency changes. Max effort **Yes** (`ultra`).
- [ ] 2.1 Persist independent selection with the exact installed revision. Verify named update scope, compatibility, restart and the next general update. Include a mode-only change with identical commits. Max effort **Yes** (`ultra`).
- [ ] 2.2 Add reviewed `follow NAME` to client, CLI, completion and help. Test cancellation, downgrade, missing recommendation and stale confirmation. Max effort **Yes** (`ultra`).
- [ ] 3.1 Exercise a dropped upstream entry with and without a personal declaration and check `explain`, lock and activation results. Run `cargo test --locked --test plug_cli --test plug_client --test plug_sharing`. Max effort **No** (`default`).
- [ ] 4.1 Run `cargo test --locked` and `openspec validate update-distributed-plugins --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
