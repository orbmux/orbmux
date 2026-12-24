# client-attachment Specification

## Purpose

Let a user choose which view appears when Orbmux takes the terminal, while preserving a safe return to the previous work.

## Requirements

### Requirement: Programmable foreground choice

The host SHALL run the selected `OrbAttached` decision once per normal foreground attachment before showing the chosen layout. The default SHALL resume available state or open the configured home when there is no state. Explicit targets, dedicated readers and clean clients SHALL bypass the policy.

#### Scenario: Return after a notification

- **WHEN** a waiting thread appears while the terminal is in tmux and the configured handler chooses the dashboard on return
- **THEN** the notification alone leaves tmux in control and the successful switch shows the configured dashboard
- **AND** the user can resume the prior window at the same unsent reply

#### Scenario: First launch and failed decision

- **WHEN** the selected handler errors, returns a missing layout or exceeds its budget
- **THEN** the client resumes the original view or opens its configured home with the validated last session
- **AND** a late reply cannot change focus

#### Scenario: Repeated events

- **WHEN** the user resizes, reloads, reconnects the daemon, returns from Ctrl+G, then completes two tmux round trips
- **THEN** only the two successful handoffs back to Orbmux generate further decisions
- **AND** no decision causes submission or approval
