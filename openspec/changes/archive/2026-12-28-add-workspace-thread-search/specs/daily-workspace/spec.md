## Purpose

Open a waiting thread by name, project, provider, address or an allowed message tail.

## ADDED Requirements

### Requirement: Find a visible thread from a project

The distributed dashboard and picker SHALL allow an operator to locate a thread by public metadata and explicitly permitted bounded excerpts while preserving host scope and the selected identity.

#### Scenario: A different project needs attention

- **WHEN** All sessions includes a selected project and another project with a waiting request
- **THEN** the dashboard starts in the selected project, signals waiting work elsewhere and exposes all visible work in one key
- **AND** in a host-scoped pane that key cannot reveal hidden work or counts

#### Scenario: Two rows share a name

- **WHEN** the operator types a partial provider, project, public name or address and the results reorder
- **THEN** Enter opens the selected execution host and thread ID and Backspace restores the query
- **AND** if the destination loses visibility, the client leaves the other row unopened

#### Scenario: The operator changes preview access

- **WHEN** a unique word occurs only in a host-supplied message tail and a second marker occurs only in a private draft
- **THEN** the first word can match with the explicit grant and stops matching after revocation and reload
- **AND** the draft marker never matches and search by metadata still works without excerpts
