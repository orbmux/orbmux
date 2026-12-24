# ORB-61 · Replace the reader

Start after ORB-60. Max effort **Yes** (`ultra`).

- [x] 1.1 Test a simulated stream, two independent anchors, a direct reader and Backspace from a filtered live view. Max effort **Yes** (`ultra`).
- [x] 2.1 Add scoped entry handles and host-rendered regions. Verify the transcript allowlist, a revoked grant, a changed workspace and no private text in event or fixture output. Max effort **Yes** (`ultra`).
- [x] 3.1 Ship and replace the bundled reader. Exercise simultaneous questions, stale results, approval, interruption, provider commands and archive. Run `cargo test --locked --test thread_client --test manual_review --test plugin_excerpts --test plugin_live_regions`. Max effort **Yes** (`ultra`).
- [x] 4.1 Document reader grants and render-only operation. Reproduce both using the public reader source and synthetic history. Max effort **No** (`default`).
- [x] 5.1 Run `cargo test --locked` and `openspec validate bundle-lua-reader --strict`. Archive this change after its checks pass, update the roadmap links and validate all specs. Max effort **No** (`default`).
