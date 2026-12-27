# ORB-81 · Load a copied plugin declaration

Start after ORB-74 and ORB-79. Max effort **No** (`default`).

- [ ] 1.1 Add fresh XDG profiles for absent, empty, explicit and broken root files. Assert exactly one import, stable order and no file writes on discovery. Max effort **No** (`default`).
- [ ] 2.1 Route implicit discovery through the restricted reader and preserve personal script handling. Cover invalid lists, cycles, path escapes, `--clean` and failed reload. Max effort **No** (`default`).
- [ ] 2.2 Install a deferred board and library from a private Git fixture with the distribution unavailable. Check review, options, key dispatch and an unchanged copied file after a plugin update. Max effort **No** (`default`).
- [ ] 3.1 Document one-file installation and the explicit import needed with an existing root. Run the example through the client and CLI. Run `cargo test --locked --test plug_sharing --test plug_cli --test plug_client`. Max effort **No** (`default`).
- [ ] 4.1 Run `cargo test --locked` and `openspec validate load-portable-plugin-configs --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
