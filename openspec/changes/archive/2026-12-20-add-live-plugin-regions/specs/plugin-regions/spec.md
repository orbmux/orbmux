## ADDED Requirements

### Requirement: Live thread regions

Read-only views MAY opt into the pane’s visible active threads. Drawing and movement SHALL receive separate copies of the same picker metadata with private titles protected. Rust SHALL resolve one-based indices against the original snapshot, preserve selection by full host and thread ID, and reject invalid or duplicate bindings. Fixtures SHALL report resolved IDs and indices without opening a reader.

#### Scenario: Two hosts use the same local ID

- **WHEN** a plugin binds two regions to different hosts' review threads and the order or labels change without a change in status totals
- **THEN** the view redraws and selection follows the same host and thread
- **AND** changing the Lua copy cannot redirect a binding

#### Scenario: Selected thread disappears

- **WHEN** a selected thread leaves the visible set
- **THEN** selection clears and Enter cannot activate another card

### Requirement: Verified activation and reader return

Enter SHALL open only the current, bound, visible and online selection. The client SHALL discard stale activation after selection, snapshot, scope, dimensions, focus or lifecycle changes. Opening SHALL neither submit work nor answer a request. Backspace in reader navigation mode SHALL restore the same view and its selection and scroll where possible. Closing the view SHALL preserve the origin, including its private draft and placement.

#### Scenario: Navigation from a parked reply

- **WHEN** a user opens a waiting thread from a live view above a parked reply and presses Backspace in reader navigation mode
- **THEN** the same view resumes with the waiting card selected if still present
- **AND** closing the view returns to the parked reply without answering the request

#### Scenario: A target goes offline or the user moves away

- **WHEN** the selected host disconnects or the view loses focus while activation is pending
- **THEN** no reader opens and the pending input is never replayed
- **AND** the user can still move or close the view
