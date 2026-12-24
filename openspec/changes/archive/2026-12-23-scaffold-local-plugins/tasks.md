# ORB-73 · Generate a runnable plugin

Start after ORB-69. Max effort **No** (`default`).

- [x] 1.1 Test generation in an empty profile outside the repository. Run the exact generated commands and verify the fixture and named view. Max effort **No** (`default`).
- [x] 2.1 Bundle the templates and add the CLI subcommand. Verify stable names, module resolution and a path with spaces. Max effort **No** (`default`).
- [x] 2.2 Inject invalid names, a link collision, a concurrent creator and a write failure. Compare the destination and profile before and after each run. Max effort **No** (`default`).
- [x] 3.1 Check CLI help against the generated README and run its setup snippet in an isolated profile with normal approval. Run `cargo test --locked --test plug_cli --test plug_test --test plugin_examples`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate scaffold-local-plugins --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
