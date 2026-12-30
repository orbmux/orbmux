# ORB-71 · Evaluate Lua interactively

Start after ORB-70. Max effort **Yes** (`ultra`).

- [x] 1.1 Add command parser and terminal tests for case, expression results, literal paste and selection evaluation. Assert exact executed text. Max effort **Yes** (`ultra`).
- [x] 2.1 Implement the isolated evaluator, editable buffer and reset. Verify public queries and separate history across client sessions. Max effort **Yes** (`ultra`).
- [x] 2.2 Exercise loops, allocation and output floods and denied calls. Check input responsiveness, draft contents and zero daemon actions. Max effort **Yes** (`ultra`).
- [x] 3.1 Document command conflicts, limits and scratch examples. Check offline help and run each example in a fresh profile. Run `cargo test --locked --test plug_client --test plugin_buffers --test composer_modes --test terminal_switch`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate evaluate-client-lua --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
