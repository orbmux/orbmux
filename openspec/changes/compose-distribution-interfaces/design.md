# ORB-85 · Compose full terminal interfaces

## Context

Open the chosen dashboard, reader and composer while keeping scripts isolated. A complete setup includes native terminal roles, layout and scripts. Applying a second setup must preserve user placement and avoid transferring authority across identically named entries.

## Decisions

1. Select dashboard or layout together as one home declaration. Replace reader, composer, tabs, attachment policy and connections as separate whole declarations. Merge placements by target and style maps by field. Validate references after personal choices and keep explicit built-in selections.
2. Key each downloaded script by its canonical distribution source and relative entry path. Bind code review to the immutable revision and modules. Keep per-script runtime instances, storage and sensitive grants distinct. A personal filename collision cannot grant personal authority.
3. Resolve distribution routing scripts only in their own root and show their scope at review. Preserve foreground-only selection, allowed connections and host checks. Refuse ambiguous executable owners and report how to rename or remove the collision.
4. Keep the authorized live layout when a proposed change fails. On cold start with no usable layout expose host recovery. Revocation still retires affected code. Never submit, discard a draft or trigger another attachment as a reload side effect.

## Verification

Use private tmux sockets at 50 and 120 columns. Open a thread from a composed dashboard, return to its pane and compare preserved reader state and draft markers after a rejected layout change.

[Milestone design](../../../docs/superpowers/specs/2026-12-27-community-plugins-design.md) · [Task index](../../../docs/tasks/community-plugins.md)
