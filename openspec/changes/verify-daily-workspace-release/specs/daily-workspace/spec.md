## Purpose

Repeat the daily workflow from a pinned candidate and record exactly what passed.

## ADDED Requirements

### Requirement: Verify the single-operator release candidate

The v0.0.1 candidate SHALL demonstrate the everyday workflow from isolated profiles using the tested public interfaces without requiring persistent client layouts, shared navigation or remote collaboration.

#### Scenario: Install outside a checkout

- **WHEN** a clean profile installs the candidate through reviewed sources and restarts offline
- **THEN** the declared revisions and working home match the report
- **AND** the operator can reach a first prompt, search and inspect cards without tmux or a desktop service

#### Scenario: Return to an unsent reply

- **WHEN** the operator closes a view, restarts the client and reopens the original thread
- **THEN** the private text and caret are recoverable until explicit discard
- **AND** successful and failed Ctrl+G checks preserve their existing behavior and unprivileged outputs contain no private markers

#### Scenario: Repeat the release exercise

- **WHEN** two isolated runs complete at both terminal widths
- **THEN** the report compares revisions and workflow outcomes, distinguishes simulated integrations and names failures or skipped checks
- **AND** the checks do not publish artifacts or claim completion of the independent ORB-80 trial
