# ORB-76 · Authorize shared storage

Start after ORB-75. Max effort **Yes** (`ultra`).

- [x] 1.1 Create two daemons with same-named workspaces and two plugin checkouts. Test migration, read-only access and separate namespace binding. Max effort **Yes** (`ultra`).
- [x] 2.1 Implement discovery, grant review and server-side checks for each shared operation. Verify denial for older peers, expired grants and write-only requests. Max effort **Yes** (`ultra`).
- [x] 2.2 Revoke access during a read and recreate a workspace with the old name. Check retained closures, old handles, pending writes and pinned views for leakage or redirection. Max effort **Yes** (`ultra`).
- [x] 3.1 Document identity, migration and grant review in public protocol and plugin help. Verify LuaLS scope definitions and exercise grant and revoke from two profiles. Run `cargo test --locked --test public_protocol --test workspace_chooser --test plugin_preview_access`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate authorize-shared-plugin-data --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
