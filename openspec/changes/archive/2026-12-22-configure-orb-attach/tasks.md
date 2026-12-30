# ORB-56 · Program attachment

Start after ORB-55. Max effort **Yes** (`ultra`).

- [x] 1.1 Add a private tmux test counting first attach, two successful returns, a failed handoff and a Ctrl+G return. Verify independent terminals and remapped prefixes. Max effort **Yes** (`ultra`).
- [x] 2.1 Implement the decision callback, bounded wait and validation. Test snapshot failure, missing layout, expired generation and a counterexample using `--thread` with a waiting thread elsewhere. Max effort **Yes** (`ultra`).
- [x] 3.1 Verify resume with no handler, dashboard with a waiting count and manual return to the original draft. Run `cargo test --locked --test terminal_switch --test tmux_roundtrip`. Max effort **Yes** (`ultra`).
- [x] 4.1 Document the handler, event payload and fallback behavior. Run the example with zero and one waiting agent. Max effort **No** (`default`).
- [x] 5.1 Run `cargo test --locked` and `openspec validate configure-orb-attach --strict`. Archive this change after its checks pass, update the roadmap links and validate all specs. Max effort **No** (`default`).
