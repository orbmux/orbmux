# ORB-51 · External integration examples

## Context

An editor selection and a desktop notification have different privacy requirements. The desktop needs only enough information to find the waiting thread. The editor needs a way to prepare exact text without starting a turn or replacing its buffer.

## Decisions

- Run both examples as ordinary clients of the installed CLI. Each requires an explicit loopback address and grant file. The examples never read operator configuration or request an approval.
- The Python subscriber starts with a snapshot, tracks waiting addresses and owning sessions in memory and follows full row changes. Alert once while the thread stays waiting. A title, route or connectivity change alone does not rearm the alert. Forget removed threads and rearm after leaving the waiting state.
- Only a validated thread address and fixed wording based on the request kind reach `notify-send` or the terminal. Use an argument vector without a shell. A successful notification leaves focus and routing to the operator.
- Resume a broken subscription from its last applied cursor, refresh on expiry and stop on denial or revocation. No persistent desktop history is written by the client. A fresh process alerts for currently waiting threads.
- The editor command passes stdin directly to `compose` using a separate grant. It accepts a single explicit selector. Keep selection and error handling in the editor. A retry or submission requires a separate user action.

## Verification

Run the examples against temporary orbs. Capture desktop arguments in automation. Exercise the notification client through an authorized relay switch and test replay denial. Disconnect a destination, queue work with a separate sender, restart the origin, review, drop an accepted reply and confirm one execution through two paths. Check the guide with a real editor and an isolated notification service.
