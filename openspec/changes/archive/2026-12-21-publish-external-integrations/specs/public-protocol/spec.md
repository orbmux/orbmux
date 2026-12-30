## ADDED Requirements

### Requirement: Desktop notification example

The public guide SHALL provide a runnable Wayland notification client using only an explicit scoped event subscription. It SHALL show a validated thread address and fixed attention wording, omit titles, content and credentials, and leave the operator in control of focus and actions.

#### Scenario: Find and follow waiting threads

- **WHEN** an online thread is waiting in the initial snapshot or enters that state later
- **THEN** the example issues one notification for that waiting interval
- **AND** repeated rows and a route change to the same thread do not produce a duplicate
- **AND** offline observations alone do not trigger a notification

#### Scenario: Resume with the same grant

- **WHEN** the subscription disconnects
- **THEN** the client resumes after its last applied cursor or takes a snapshot if the cursor expired
- **AND** revocation terminates the client and prevents replay of restricted records

### Requirement: Portable editor example

The guide SHALL provide a runnable editor command using a separate scoped grant to compose selected text from stdin. It SHALL preserve the original input and allow an explicit thread, a buffer pin or a checkout binding.

#### Scenario: Prepare a selection for review

- **WHEN** an editor pipes a multiline selection to the example
- **THEN** the exact input becomes a private draft on the selected idle thread without starting a turn
- **AND** a missing credential or failed selection cannot fall back to another target or operator access

### Requirement: External integration acceptance exercise

The repository SHALL provide a repeatable headless exercise with private scripted orbs, a scoped observer and a separate authorized queue sender.

#### Scenario: Switch paths and recover one submission

- **WHEN** the observer sees a waiting thread through a relay and the path changes
- **THEN** the observer receives one alert and cannot read conversation text or submit an approval
- **AND** a submission queued during an outage stays held across origin restart and reconnection
- **AND** release with a lost reply and recovery through another relay starts one turn
- **AND** the revoked observer cannot resume its subscription
