# ORB-80 · Run the independent author trial

## Context

Build a plugin from the guide and verify a pinned install in another profile. ORB-64 exercised repository examples under scripted conditions. An independent build and second installation are needed to identify where the public workflow still relies on project knowledge.

## Decisions

- Ask an independent author to build a small board from the installed tools and public guide in an agreed trial. Record setup friction, any need for source access, recovery from a broken save, inspection, a simulated remote question and a two-client conflict.
- Verify a separate operator can review and install the approved published revision in a fresh profile. Test 50 and 120 columns, a remapped tmux prefix, exact pane return, Ctrl+G success and failure, draft recovery and explicit discard. Scan unprivileged output for a private marker.
- Run repeatable CI checks against an isolated pinned Git fixture. Keep human and published-source evidence distinct. Never automate outreach or publication. Record versions, commands, consented observations, failures, missing evidence and a recommendation before closing the milestone.

## Verification

Create an isolated pinned Git fixture and fresh profiles for both widths. Verify revision identity, independent approval and no reliance on personal config. Exercise broken reload, protected markers, delayed reconnect, conflicting edits, exact pane return and draft recovery. Record each failure and check explicit discard.

The [trial report](../../../docs/decisions/plugin-author-trial.md) records the local results and the evidence still needed from the independent author and installer.

[Milestone design](../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../docs/tasks/plugin-development.md)
