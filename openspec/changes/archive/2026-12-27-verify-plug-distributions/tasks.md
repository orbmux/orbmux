# ORB-91 · Verify portability across profiles

Start after ORB-90. Max effort **No** (`default`).

- [x] 1.1 Create private remotes, synthetic agents and fresh profiles. Reproduce the documented single-file install with the distribution unreachable and capture the fetch log. Max effort **No** (`default`).
- [x] 2.1 Automate the composed workflow, conflict repair, independent selection, cancelled and stale previews, accepted sync, fresh restore and rollback. Assert exact revisions and unchanged personal files. Check both Alice alone and Alice plus Bob as direct inputs. Max effort **No** (`default`).
- [x] 2.2 Repeat at 50 and 120 columns with remapped prefix, failed and successful Ctrl+G, exact pane return, recovery, explicit discard and marker checks. Keep sockets and credentials isolated. Max effort **No** (`default`).
- [x] 3.1 Record commands, revisions, observed outcomes and limitations in a decision report. Link the repeatable check from the roadmap and leave ORB-80 evidence independent. Run `cargo test --locked --test plug_sharing --test interface_replacement --test terminal_switch --test plugin_draft_isolation`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate verify-plug-distributions --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
