# ORB-90 · Guide authors and recipients through sharing

Start after ORB-89. Max effort **No** (`default`).

- [ ] 1.1 Build an ordinary example repository and a portable board declaration with isolated fixture sources. Execute both the one-file path and the full setup outside the source checkout. Max effort **No** (`default`).
- [ ] 2.1 Write the author and recipient walkthroughs, including exclusions, review, local overrides and complete ownership. Check every command with an installed binary. Max effort **No** (`default`).
- [ ] 2.2 Align offline help, CLI usage and LuaLS definitions with the examples. Test completion, `explain`, conflict recovery and distribution rollback. Max effort **No** (`default`).
- [ ] 3.1 Run documentation consistency tests and verify that the guide requires no public upload, personal credentials or private APIs. Run `cargo test --locked --test plugin_authoring --test plugin_examples --test plug_sharing`. Max effort **No** (`default`).
- [ ] 4.1 Run `cargo test --locked` and `openspec validate document-plug-distributions --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
