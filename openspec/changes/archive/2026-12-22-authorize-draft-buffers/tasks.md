# ORB-58 · Grant draft access

Start after ORB-55, ORB-57. Max effort **Yes** (`ultra`).

- [x] 1.1 Test a matrix of ungranted, read-only, write-only and submit-only instances with a second thread, personal script, dependency, view and client. Max effort **Yes** (`ultra`).
- [x] 2.1 Add independently revocable permissions and range operations. Verify one undo step, invalid Unicode boundaries, stale revisions and handle invalidation during Ctrl+G and reload. Max effort **Yes** (`ultra`).
- [x] 3.1 Test a user-triggered send, a forged event, indirect calls and approvals. Search captured errors, custom messages, notifications and fixture output for a unique private marker. Max effort **Yes** (`ultra`).
- [x] 4.1 Run `cargo test --locked --test plugin_buffers --test plugin_preview_access --test plug_client --test thread_client`. Demonstrate a formatter losing access immediately after revocation. Max effort **Yes** (`ultra`).
- [x] 5.1 Document the grant review and APIs with a formatter that can edit but cannot send. Check its LuaLS annotations. Max effort **No** (`default`).
- [x] 6.1 Run `cargo test --locked` and `openspec validate authorize-draft-buffers --strict`. Archive this change after its checks pass, update the roadmap links and validate all specs. Max effort **No** (`default`).
