# ORB-85 · Compose full terminal interfaces

Start after ORB-84. Max effort **Yes** (`ultra`).

## Why

A complete setup includes native terminal roles, layout and scripts. Applying a second setup must preserve user placement and avoid transferring authority across identically named entries.

## What Changes

- Compose profile-wide choices against the final plugin graph and valid window names.
- Load distribution scripts and modules under verified Git ownership and explicit routing rules.
- Keep user placement, host input handling, approval checks and recovery available through failures.

## Capabilities

### New Capabilities

- `distribution-interfaces` — Open the chosen dashboard, reader and composer while keeping scripts isolated.

### Modified Capabilities

None.

## Impact

Extend `src/plugins/config/`, plugin identity and runtime loading, then integrate with existing attachment, connection, role and layout handling in `src/ui/client/plug/`.

[Design](design.md) · [Requirements](specs/distribution-interfaces/spec.md) · [Tasks](tasks.md)
