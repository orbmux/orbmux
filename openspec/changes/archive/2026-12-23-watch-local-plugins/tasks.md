# ORB-67 · Watch approved local sources

Start after ORB-66. Max effort **Yes** (`ultra`).

- [x] 1.1 Test save-in-place, temporary rename, create, delete and rapid saves with a controllable clock. Assert one activation for a stable edit. Max effort **Yes** (`ultra`).
- [x] 2.1 Add the commands and config flag. Verify opt-in, per-client stop and restart behavior in private tmux. Max effort **Yes** (`ultra`).
- [x] 2.2 Exercise a broken save, a newer edit during staging and a lost approval. Confirm the latest safe view and no automatic trust change. Max effort **Yes** (`ultra`).
- [x] 3.1 Document the editor-independent workflow and LuaLS flag. Verify save and repair with a real directory and two open views. Run `cargo test --locked --test plug_client --test plug_sharing --test plugin_kanban --test terminal_switch`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate watch-local-plugins --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
