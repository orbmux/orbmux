# ORB-84 · Install ordinary configuration repositories

Start after ORB-83. Max effort **Yes** (`ultra`).

- [ ] 1.1 Build an isolated Git fixture with a plain setup, nested imports and a shared distribution. Trace every fetch and assert no code activation during preview. Max effort **Yes** (`ultra`).
- [ ] 2.1 Add distribution parsing, per-root restriction, deterministic expansion and consent for newly discovered repositories. Test cycles, limits, unsafe trees, cancelled and unattended reviews. Max effort **Yes** (`ultra`).
- [ ] 2.2 Introduce a compatible lock reader and distinct approved distribution snapshots. Test missing and changed cached bytes, v1 reading, offline startup and lack of inherited approvals. Verify Alice's tested commit wins over Bob's nested advice, then add Bob directly and expect a conflict. Max effort **Yes** (`ultra`).
- [ ] 3.1 Wire both install paths through the same review. Race a personal edit against confirmation, inject a write failure and check that exclusive bootstrap, rollback and recovery preserve the original profile. Update CLI help. Run `cargo test --locked --test plug_cli --test plug_sharing --test plug_client`. Max effort **No** (`default`).
- [ ] 4.1 Run `cargo test --locked` and `openspec validate install-plug-distributions --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
