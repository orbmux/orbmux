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

The [profile recovery tests](../../../../tests/plug_distributions/recovery.rs) move all three tips, decline a fresh approval, restore the recorded commits and open a deferred board offline. The rollback case replaces a library with a board and its prior tracking mode, races personal files, grants and history, and leaves private markers intact. Two clients keep a superseded revision alive until both reload. The [store tests](../../../../src/plugins/store/tests.rs) check malformed names, held leases and late history changes.

The locked suite passed 1,537 tests with two ignored. The final focused run passed 794 tests, including a new case for a personal pin and disclosure of inactive lock entries. Inactive entries never authorize a fetch or grant.

[Milestone design](../../../../docs/superpowers/specs/2026-12-27-community-plugins-design.md) · [Task index](../../../../docs/tasks/community-plugins.md)
