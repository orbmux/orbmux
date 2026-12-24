# ORB-49 · Offline queues

## Context

ORB-48 lets a sender repeat an operation after a lost reply. An offline submission also needs a durable home before its first attempt. Only the originating orb manages the queue. Delivery uses the existing authorized mesh submission path and the original operation ID.

## Decisions

- Queue only new text explicitly supplied through `queue add`. Require a previously known remote thread, its owning session and the execution orb UUID. A remembered address can identify queued work. Delivery always requires a live, authorized route to that exact target.
- Resolve `offline.hosts` by execution host before `offline.default`. The default is `review`. Save review work as `held` and automatic work as `pending`. Reject additions under `reject`. Changing policy cannot promote a held item to automatic delivery.
- Require the operator or a custom `queue.manage` grant. Check `prompts.submit` for addition and release. Bind integration work to the issuing credential digest and apply current scope. An operator can inspect or cancel work across owners. Operator release still requires the original sender's authority.
- Reserve a non-nil UUID for each submission. Prevent ordinary writes from bypassing the queue with its ID. Recheck the target, sender, policy, cancellation and deadline before dispatch. Commit `sending` before a submission can leave the orb.
- Recognize delivery only from a matching execution receipt. A definitive refusal can leave work `blocked`. A lost acknowledgement or interrupted send leaves it `uncertain`. Only an explicit release can reconcile an unexpired uncertain item using the original ID. Never automatically resend it or claim it was cancelled.
- Store deadlines as absolute times. Discard text on delivery, cancellation or expiry and retain the metadata required to recognize an existing ID. An expired uncertain item still records the unknown outcome.

## Storage and upgrades

Catalog v12 stores queue records in the originating orb's private snapshot, including the text needed to deliver pending work. Back up the stopped orb before upgrading. Keep the snapshot and journal together. A restored older backup can lack recent queue decisions. Check the execution orb before resubmitting work after a rollback.

The private `mesh-targets.json` retains up to 4,096 observed thread addresses, execution UUIDs and owning sessions for the configured origin. It allows offline admission after route expiry. It cannot publish a route or authorize delivery. With no valid record or current observation, the origin refuses the addition.

## Verification

Run the CLI against a loopback listener and exercise real mesh orbs with scripted workers. Disconnect the destination, enqueue through a scoped grant, restart the origin and reconnect. Verify review, release, automatic delivery, rejection, expiry and cancellation. Revoke a grant, replace an execution identity and lose a reply after acceptance. Confirm no unintended turn and one execution when the same ID is reconciled.
