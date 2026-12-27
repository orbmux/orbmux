# ORB-87 · Review upstream distribution changes

Start after ORB-86. Max effort **Yes** (`ultra`).

- [ ] 1.1 Stage two Git revisions with new, removed and shared declarations, one preserved local override and a changed dashboard. Assert the exact `check`, `update` and `sync` decisions. Max effort **Yes** (`ultra`).
- [ ] 2.1 Render effective changes and diffs through the existing keyboard and CLI review. Test consent boundaries, noninteractive exit, cancellation and safe terminal strings. Max effort **Yes** (`ultra`).
- [ ] 2.2 Apply only a freshly validated selection. Inject a changed file, changed lock, revoked grant and interruption between persistence steps. Check recovery and snapshot leases with a second client. Max effort **Yes** (`ultra`).
- [ ] 3.1 Exercise an incompatible interface and a failing first draw. Check the recovery message, unchanged personal files, existing draft and active runtime, then document the review actions. Run `cargo test --locked --test plug_cli --test plug_client --test plug_sharing --test plugin_reload`. Max effort **No** (`default`).
- [ ] 4.1 Run `cargo test --locked` and `openspec validate review-distribution-updates --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
