## ADDED Requirements

### Requirement: Preserve identity during live picker refreshes

The client SHALL follow the selected execution host and thread ID when an active picker refreshes. If the selection disappears from the results, Enter SHALL leave the other threads unopened until the operator selects a result or edits the query.

#### Scenario: Another client archives a matching thread

- **WHEN** a refresh removes the selected address and leaves a matching neighbor at that index
- **THEN** the picker clears its highlight and preview and Enter leaves the picker open
- **AND** moving to a visible row restores ordinary opening behavior

#### Scenario: The operator edits the query

- **WHEN** an operator deliberately changes the search text
- **THEN** the picker may select the first result for the new query
