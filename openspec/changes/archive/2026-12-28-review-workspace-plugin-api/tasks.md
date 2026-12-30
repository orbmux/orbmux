# ORB-97 · Review the public APIs against daily use

Start after ORB-96. Max effort **Yes** (`ultra`).

- [x] 1.1 Run the candidate from installed tools only. Trace the required launch, navigation, customization, alert and draft workflows to the documented interfaces. Max effort **Yes** (`ultra`).
- [x] 2.1 Record a minimal example of project filtering versus workspace switching and manual result selection versus `OrbAttached`. Verify cold start works without restoring any client layout. Max effort **Yes** (`ultra`).
- [x] 3.1 Record versions, outcomes and reproducible failures in a decision report. Classify API gaps, open a focused proposal for any blocker and verify the required workflow before clearing it for ORB-98. Max effort **Yes** (`ultra`).
- [x] 3.2 Reproduce the disappearing picker selection in a real client. Require explicit reselection and run `cargo test --locked --test plug_client` plus the distribution check with two same-name rows at both widths. Max effort **Yes** (`ultra`).
- [x] 4.1 Run `openspec validate review-workspace-plugin-api --strict --no-interactive`. After acceptance, archive this change, update roadmap links and run `openspec validate --all --strict --no-interactive`. Max effort **Yes** (`ultra`).

[Release evidence](../../../../docs/decisions/daily-workspace.md)
