# ORB-82 · Merge settings across configurations

Start after ORB-81. Max effort **Yes** (`ultra`).

- [x] 1.1 Write resolver tests with two isolated roots and one personal root. Vary order, omitted versus false, nested lists, empty tables and an explicit local import before distribution entries. Max effort **Yes** (`ultra`).
- [x] 2.1 Collect field presence and file origins before applying defaults. Verify existing duplicate diagnostics and bare aliased dependencies within one root. Max effort **Yes** (`ultra`).
- [x] 2.2 Implement ordered composition, replacement and disable semantics. Exercise dependency pruning, cycles, the loading order and a disabled library with an unaffected sibling. Max effort **Yes** (`ultra`).
- [x] 3.1 Compare effective fields and their origins before and after a simulated upstream update. Document the precedence table and type `inherit` in the Plug LuaLS declarations. Run `cargo test --locked --bin orbmux plugins::`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate compose-plugin-settings --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
