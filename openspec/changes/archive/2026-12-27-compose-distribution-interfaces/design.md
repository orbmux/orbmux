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

### Results on 2026-12-27

The [composition tests](../../../../src/plugins/config/distribution_tests.rs) cover two configurations and personal overrides. The [interface guide](../../../../docs/plugins.md#combine-interfaces-from-distributions) and `:help distributions` describe whole policies, placement and style precedence. The explicit role choice `"bundled"` restores a built-in provider. Passing `false` still disables the role.

The [script tests](../../../../src/plugins/runtime/tests/distributions.rs) exercise owner collisions, module isolation and revoked callbacks. [Storage tests](../../../../src/plugins/runtime/storage/view/scripts.rs) check separate local and shared identities, including withdrawal of an importing publisher’s approval. The existing shared storage protocol uses an opaque per-profile identifier for each source and entry path. Lock format version 2 already names the exact approved Git revision.

The [private Git and tmux tests](../../../../tests/distribution_interfaces.rs) install two configurations and override the reader. At 50 and 120 columns, they check a remapped prefix, foreground return, both Ctrl+G exit paths, preservation of a parked draft, a rejected layout, recovery with `--clean` and repair. They also check allowed and denied relays and reject a script that tries to import a personal module.

[Milestone design](../../../../docs/superpowers/specs/2026-12-27-community-plugins-design.md) · [Task index](../../../../docs/tasks/community-plugins.md)
