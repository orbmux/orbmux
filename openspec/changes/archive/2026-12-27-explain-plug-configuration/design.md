# ORB-86 · Explain the effective configuration

## Context

Trace a setting or conflict to the file that supplied it without loading the plugin. A setting can come from several distributions and personal Lua. Users need to find the winning file and understand why an update is blocked.

## Decisions

1. Use one report model for shell and terminal. Identify current disk selections, an active client still using older code and unresolved proposals distinctly. Show safe source and relative file names, field paths and selection reasons.
2. Explain a copied entry, disabled plugin, replaced configuration, API mismatch or version conflict even if it never activated. Include both sides and the next repair action when known.
3. Use the existing keyboard view with bounded wrapping and exact focus return. Never fetch, evaluate runtime modules, trigger lazy activation or echo arbitrary values. Sanitize hostile names and suppress credential material and private payloads.

## Verification

At 50 and 120 columns trace three fields, diagnose a failed selection and close the report. Compare the active command count, files and private marker scan with the pre-inspection state.

### Results on 2026-12-27

The [shared report](../../../../src/plugins/manager/explain.rs) reads the profile and approved snapshots offline. It borrows the resolver’s competing declarations and walks the recorded field origins. The client supplies its selection at the time of the request. The shell reports disk state only. The report hides unsafe labels, SSH login names and absolute paths, skips option values and stops after 512 lines plus an omission notice. A profile that cannot be read gets a recovery hint.

The [Git and tmux tests](../../../../tests/plug_distributions.rs) compare the shell output with 50- and 120-column clients. They check Alice’s columns, Bob’s sorting, a personal preview override, replaced fields, source conflicts and competing publisher locks. They compare registered commands, load counts, Git requests, configuration files, approvals and the lock before and after inspection. Separate cases change the plugin commit and the distribution commit while a client stays open.

The [inspection tests](../../../../tests/plug_explain.rs) cover startup with an incompatible API, disabled dependencies, a failed full or named reload, recovery after repair, private markers, large option maps, clean mode and returning to the selected plugin. The [guide](../../../../docs/plugins.md#explain-plugin-settings) and `:help explain` describe the commands and recovery steps.

[Milestone design](../../../../docs/superpowers/specs/2026-12-27-community-plugins-design.md) · [Task index](../../../../docs/tasks/community-plugins.md)
