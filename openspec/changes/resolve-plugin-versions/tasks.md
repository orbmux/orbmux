# ORB-83 · Resolve source and version conflicts explicitly

Start after ORB-82. Max effort **Yes** (`ultra`).

- [ ] 1.1 Build resolver fixtures for equivalent source spellings, different repositories under one name, aliased libraries, fixed refs, competing recommended commits and reversed order. Max effort **Yes** (`ultra`).
- [ ] 2.1 Parse and validate personal `resolve` and optional `api` fields. Test missing choices, an untrusted resolution, an unsupported major and a legacy declaration. Max effort **Yes** (`ultra`).
- [ ] 2.2 Validate selected dependencies before activation. Assert that an incompatible consumer blocks the change and a source replacement still needs fresh review. Max effort **Yes** (`ultra`).
- [ ] 3.1 Expose both safe origins and a repair path in diagnostics and help. Verify preserved lock, previous eligible runtime and unchanged grants after a conflict. Run `cargo test --locked --bin orbmux plugins::` and `cargo test --locked --test plug_cli --test plug_client`. Max effort **No** (`default`).
- [ ] 4.1 Run `cargo test --locked` and `openspec validate resolve-plugin-versions --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
