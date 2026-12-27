# ORB-89 · Restore and roll back complete selections

Start after ORB-88. Max effort **Yes** (`ultra`).

- [x] 1.1 Test reading old plugin-only locks, malformed and future versions, a mixed graph and a second profile with no approvals. Inspect the serialized fields for machine-local or private data. Max effort **Yes** (`ultra`).
- [x] 2.1 Restore exact commits in dependency order after branches move. Test unavailable objects, tampered storage, an incompatible personal ref and refused approval. Max effort **Yes** (`ultra`).
- [x] 2.2 Review and restore the previous complete lock. Race a personal edit and another rollback, check grant revocation and compare personal files and private records before and after. Max effort **Yes** (`ultra`).
- [x] 3.1 Run cleanup with two live clients and inspect retained snapshots across release and restart. Document how restore, rollback and clean differ. Run `cargo test --locked --test plug_sharing --test plug_cli --test plug_client --test plugin_preferences`. Max effort **No** (`default`).
- [x] 4.1 Run `cargo test --locked` and `openspec validate restore-plug-distributions --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
