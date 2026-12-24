# ORB-59 · Drive session and thread actions

Start after ORB-55. Max effort **Yes** (`ultra`).

- [x] 1.1 Build fixtures for empty, archived, offline and duplicate-ID rows. Test that hidden workspaces and draft-derived titles stay out of payloads. Max effort **Yes** (`ultra`).
- [x] 2.1 Route commands and Lua requests through shared target checks. Verify workspace membership, rename, pairing, thread creation, archive and restore with the default presenter disabled. Max effort **Yes** (`ultra`).
- [x] 3.1 Exercise deletion cancellation, background requests, a changed session and interrupted remote cleanup. Run `cargo test --locked --test workspace_chooser --test archive_session --test delete_session --test pair_threads`. Max effort **Yes** (`ultra`).
- [x] 4.1 Document each operation and the confirmation it requests. Check the user examples against offline fixtures. Max effort **No** (`default`).
- [x] 5.1 Run `cargo test --locked` and `openspec validate expose-dashboard-actions --strict`. Archive this change after its checks pass, update the roadmap links and validate all specs. Max effort **No** (`default`).
