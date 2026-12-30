# ORB-94 · Browse agents on a live Kanban board

## Context

While agents run, the operator needs to distinguish questions, active turns and reviewable work without opening every conversation.

## Decisions

1. Group rows using current status and reachability. Keep waiting, working and review distinct. Mark offline rows clearly. Use columns at 120 cells and a stacked view at 50. Expose clipping and a way to narrow results.
2. Use view-local `h/j/k/l` movement, `/` filtering and Enter to inspect a thread. Preserve the selected address across status changes when it still matches. Never open a replacement after a stale activation.
3. Ship a self-contained board declaration with its command and dependencies. Keep it usable when copied into a personal profile and allow separate disabling, placement and updates.

## Verification

Run synthetic transitions at both widths with repeated IDs on different hosts. Compare the original status and approval state before and after navigation. Install only the copied declaration with the distribution unreachable.

[Milestone design](../../../../docs/superpowers/specs/2026-12-28-daily-workspace-design.md) · [Task index](../../../../docs/tasks/daily-workspace.md)
