## Purpose

Build a plugin from the guide and verify a pinned install in another profile.

## ADDED Requirements

### Requirement: Run the independent author trial

The authoring milestone SHALL distinguish repeatable automated checks from evidence of an independent author and second operator using a published, pinned plugin.

#### Scenario: An independent author starts clean

- **WHEN** a consenting author follows the guide with the released tools outside the Orbmux checkout
- **THEN** the trial records the board’s creation, failed and repaired reload, preserved selection, scenario, debugging and offline conflict
- **AND** the report identifies any step needing private instructions, source access or intervention

#### Scenario: A second operator installs the pin

- **WHEN** another operator installs the same authorized repository revision in an isolated profile
- **THEN** the recorded revision matches, approvals are independent and both terminal widths preserve pane return and Ctrl+G behavior
- **AND** the draft survives close and restart until explicit discard and the private marker stays out of unprivileged output

#### Scenario: Only automated evidence exists

- **WHEN** CI passes with a local Git fixture but either independent or published-source evidence is missing
- **THEN** the report lists the missing trial and the corresponding acceptance item stays open
- **AND** automation neither contacts another person nor publishes a repository
