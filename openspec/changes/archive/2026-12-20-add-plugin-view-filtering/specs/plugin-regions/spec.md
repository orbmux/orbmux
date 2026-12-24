## ADDED Requirements

### Requirement: View-local filtering

Live region views MAY opt into a client-edited filter. Each view SHALL own its query, selection and scroll. Lua SHALL receive the committed query and determine matches and order using the original snapshot. A changed filter MAY select its first result. Other refreshes SHALL preserve stable selection where possible.

#### Scenario: Edit and cancel

- **WHEN** a user types or pastes into the filter then presses Esc
- **THEN** the committed query, selection and scroll survive
- **AND** no movement mapping, reader action or draft edit runs

#### Scenario: Apply and open

- **WHEN** the user applies a new query with Enter
- **THEN** the view redraws with the new query without opening a thread
- **AND** subsequent movement and reader return retain the query in this view alone

### Requirement: Consent for conversation excerpts

A separate explicit grant SHALL cover only one loaded plugin instance in one client, including personal scripts. Explain the scope and ability to remember text before confirmation. Only picker and live view callbacks for a granted instance MAY receive optional excerpts of visible online threads in the invoking pane. Ordinary metadata search SHALL remain available without permission. Diagnostics SHALL protect private inputs.

#### Scenario: Deny or revoke access

- **WHEN** a user declines, reloads or restarts
- **THEN** no grant survives for the resulting instance
- **WHEN** the user revokes access
- **THEN** the client immediately clears that instance's preview displays and discards pending work, and the worker unloads the instance

#### Scenario: Change workspace or connection

- **WHEN** a thread leaves the visible online set or a pending response belongs to a previous view
- **THEN** its excerpts cannot enter the new snapshot

### Requirement: Bounded conversation sources

Each excerpt SHALL be the plain-text tail of at most 256 Unicode code points clipped at a grapheme boundary. Only a user prompt that started a turn and an ordinary agent message from a completed turn are eligible. Omit ambiguous content. Never include drafts, queued work, peer or scheduled inputs, provider commands, tools, questions, answers, approvals, submitted results or reasoning.

#### Scenario: A draft and a submitted prompt differ

- **WHEN** only the edited prompt has started a turn
- **THEN** only the submitted version can appear in the user excerpt
- **AND** no composer text or keystrokes are visible to the plugin
