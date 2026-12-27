# ORB-89 · Restore and roll back complete selections

## Context

Reproduce exact commits in a second profile and recover a previous selection locally. A plugin-only lock cannot reconstruct the configuration that selected its versions. Recovery must preserve the user's own files and local trust decisions.

## Decisions

1. Start with personal configuration and the selected lock. Verify exact distribution snapshots first, compose the graph and check plugin sources, requested refs and exact commits. Fail on missing objects, altered bytes or incompatible active declarations. Never chase a replacement branch tip.
2. Require independent approval on another machine. History, grants, credentials, local checkout paths, drafts and storage stay outside the lock. Refuse unsupported versions and malformed lock fields before mutation.
3. Review the prior complete lock against current personal configuration. Rollback restores selections, including follow modes, and leaves personal edits intact. Reject a stale previous lock or a conflicting personal change with a repair path.
4. Protect current, previous and leased snapshots during clean. Recheck under the writer guard and release unused managed snapshots only after confirmation and the final lease ends.

## Verification

Advance all branches before restoring, then take the remotes offline and repeat from verified snapshots. Compare exact commits, follow modes and approvals. Roll back once while another process retains a lease.

[Milestone design](../../../docs/superpowers/specs/2026-12-27-community-plugins-design.md) · [Task index](../../../docs/tasks/community-plugins.md)
