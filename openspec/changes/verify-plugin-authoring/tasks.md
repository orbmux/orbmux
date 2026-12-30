# ORB-80 · Run the independent author trial

Start after ORB-74 and ORB-79. Max effort **No** (`default`).

The [automated trial](../../../docs/decisions/plugin-author-trial.md) passed at both widths. The full suite and strict validation passed before acceptance. Keep 2.1 and the final archive step open until the independent trial is documented.

- [x] 1.1 Create an isolated pinned Git fixture and fresh profiles for both widths. Verify revision identity, independent approval and no reliance on personal config. Max effort **No** (`default`).
- [ ] 2.1 Run the author and installer trials with consent and an authorized published pin. Record versions, friction and actual outcomes separately from CI evidence. Max effort **No** (`default`).
- [x] 2.2 Exercise broken reload, protected markers, delayed reconnect, conflicting edits, exact pane return and draft recovery. Record each failure and check explicit discard. Max effort **No** (`default`).
- [x] 3.1 Publish a reproducible decision report with verified commands, remaining gaps and a recommendation. Confirm that missing human evidence keeps acceptance open. Run `cargo test --locked --test plug_sharing --test plugin_kanban --test interface_replacement --test terminal_switch`. Max effort **No** (`default`).
- [ ] 4.1 Run `cargo test --locked` and `openspec validate verify-plugin-authoring --strict --no-interactive`. After acceptance, archive this change, update roadmap and design links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).
