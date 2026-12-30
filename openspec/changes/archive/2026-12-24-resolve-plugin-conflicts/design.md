# ORB-79 · Resolve competing edits

## Context

Review both versions or apply a bounded custom Lua merge. A silent retry can overwrite somebody else’s work. Authors need a safe default and a way to merge a particular record according to its meaning.

## Decisions

- Default to host-owned manual review with the base, pending sequence and remote value available to an authorized operator even without a functioning plugin. Permit `manual`, `local`, `remote` or `custom` per key or namespace with the key taking precedence.
- Resolve the complete unconfirmed sequence for a key after reconciling receipts. A remote choice retires that sequence. A local or merged choice durably replaces it with one conditional write. Recheck permissions, pending identity and remote revision before applying any choice.
- Run `on_conflict` on the originating client in a bounded context without side effects. Provide immutable copies of the key, base, `local_value`, `remote_value`, revisions and deletion flags. Distinguish an explicit delete result from `nil`, which defers to the operator. Preserve both sides on any failure.

## Implementation

- [Review and resolve](../../../../src/plugins/runtime/storage/offline/cli.rs) authenticate the original direct profile and saved source without loading the plugin. Listing keeps keys and values private. An explicit review identifies the complete sequence, binding and current daemon snapshot. Its token cannot grant access. A changed permission invalidates the review. Releasing a confirmed conflict to a renewed grant for the same destination leaves the sequence blocked.
- [Resolution](../../../../src/plugins/runtime/storage/offline/conflict.rs) reconciles a lost head receipt before presenting the base. It checks the complete local row under the private queue lock and revalidates local permission before publication. Choosing remote leaves the daemon untouched. Other decisions publish one replacement with a new operation ID and the remote base. A definitive rejection restores the original sequence for manual review. A missing reply retains the same replacement and receipt identity across restart.
- [Client policies](../../../../src/plugins/runtime/storage/resolver.rs) use a namespace default and up to 256 explicit key overrides. The worker claims one conflict per turn. The [isolated interpreter](../../../../src/plugins/runtime/storage/resolver/sandbox.rs) runs a self-contained Lua function with read-only inputs, a 100 ms budget and 16 MiB of memory. Failure and deferral leave the conflict for the operator. Storage daemons use the existing receipt protocol.

## Verification

[Terminal tests](../../../../tests/plugin_storage_views/conflicts.rs) cover A to B to C against D, including a lost receipt for B, deletion, missing source, stale decisions, revocation, reauthorization and loss of the replacement reply. [Queue tests](../../../../src/plugins/runtime/storage/offline/tests.rs) check changed tails, rollback, access loss during publication and restart before and after sending. [Resolver tests](../../../../src/plugins/runtime/storage/resolver/tests.rs) exercise immutable inputs, memory and time limits, invalid results and forbidden actions.

The [runnable example](../../../../docs/plugins.md#compare-a-three-way-merge-with-manual-review) starts two records at 0/0. One client edits the left counter offline and a peer edits the right counter. The [comparison test](../../../../tests/plugin_storage_views/policies.rs) verifies that automatic replay and a manual merge both store 1/1 at revision 3. The daemon-wide test checks policy precedence, explicit deletion and independent progress when another resolver fails.

On 2026-12-24 the three required integration suites passed all 50 tests. The full `cargo test --locked` run passed 1,404 tests across 91 suites. The two live Codex tests requiring local authentication remained ignored. Strict change validation, Lua syntax checks and formatting checks passed.

[Milestone design](../../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../../docs/tasks/plugin-development.md)
