# ORB-74 · Ship the authoring guide and checks

Start after ORB-72 and ORB-73. Max effort **No** (`default`).

- [x] 1.1 Reproduce the ORB-64 first-launch failure in each role. Assert actionable recovery text at 50 and 120 columns. Max effort **No** (`default`).
- [x] 2.1 Implement health and offline definition access. Compare documented sample calls with help topics and LuaLS declarations. Max effort **No** (`default`).
- [x] 2.2 Exercise conflicting commands, missing optional tools and a deferred plugin. Check activation counts, permissions and private markers. Max effort **No** (`default`).
- [x] 3.1 Run the author guide with an installed binary outside the source tree and record the successful commands. Run `cargo test --locked --test plug_cli --test plug_client --test plugin_examples --test interface_replacement`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate guide-plugin-authors --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
