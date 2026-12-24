# ORB-57 · Recover shared drafts

Start after ORB-54. Max effort **Yes** (`ultra`).

- [x] 1.1 Cover first prompts, replies, independent unsaved prompts and simultaneous questions in two tabs. Verify shared undo and Unicode cursor mapping across edits. Max effort **Yes** (`ultra`).
- [x] 2.1 Add owner-private persistence and conflict recovery. Test clean process restart from persisted files, interrupted writes, permission failures and two clients with stale revisions. Max effort **Yes** (`ultra`).
- [x] 3.1 Implement Esc, `:Drafts` and `:DraftDiscard`. Reopen a new prompt after restart. Test cancellation, stale confirmation and confirmed discard across views, late saves and restart. Max effort **Yes** (`ultra`).
- [x] 4.1 Test Ctrl+G success and failure, host selection, F3, F5, stale answers, external compose, late acknowledgements and uncertain sends. Run `cargo test --locked --test thread_client --test terminal_switch --test plug_client`. Max effort **Yes** (`ultra`).
- [x] 5.1 Publish recovery and discard instructions, including the Esc change. Repeat the two-window exercise after restarting both processes. Max effort **No** (`default`).
- [x] 6.1 Run `cargo test --locked` and `openspec validate persist-private-drafts --strict`. Archive this change after its checks pass, update the roadmap links and validate all specs. Max effort **No** (`default`).
