# ORB-94 · Browse agents on a live Kanban board

Start after ORB-93. Max effort **No** (`default`).

- [x] 1.1 Package the board plugin and portable declaration. Exercise distribution install, standalone copy and personal disable without losing dashboard or search. Max effort **No** (`default`).
- [x] 2.1 Test movement, filtering, empty lanes, overflow, offline rows and a card moving between lanes. Confirm selection by address after resize and reader return. Max effort **No** (`default`).
- [x] 3.1 Compare the daemon state before and after navigation. Verify stale cards cannot open another thread and no board action approves, submits or mutates a status. Max effort **No** (`default`).
- [x] 4.1 Run `openspec validate distribute-workspace-kanban --strict --no-interactive`. After acceptance, archive this change, update roadmap links and run `openspec validate --all --strict --no-interactive`. Max effort **No** (`default`).

[Release evidence](../../../../docs/decisions/daily-workspace.md)
