# ORB-92 · Install the daily Lua workspace

## Context

The sharing walkthrough proves the manager works with fixtures. A new operator still has to assemble a workspace before starting an agent.

## Decisions

1. Develop against isolated Git remotes. Keep each reusable plugin installable from its own declaration. Ship ordinary `init.lua`, `lua/plugins/` and a portable tested lock. Exclude machine paths, development watches, grants, credentials and user data.
2. Select a minimal dashboard that exposes native creation and selection actions even with zero threads. Use the existing host chooser and composer for project, session, provider and destination decisions. Leave the first prompt unsent.
3. Document `orbmux plug install-distribution SOURCE` for fresh profiles and a `plug.setup` entry for existing profiles. Use a tag or exact commit in the declaration for pinned installs. Preserve local imports and access to `orbmux --clean`.

## Verification

Use a clean binary, two temporary profiles and private Git sources. Decline a review, approve the tested revisions, disconnect the remotes and launch again without tmux. Compare the user's files before and after each operation.

[Milestone design](../../../../docs/superpowers/specs/2026-12-28-daily-workspace-design.md) · [Task index](../../../../docs/tasks/daily-workspace.md)
