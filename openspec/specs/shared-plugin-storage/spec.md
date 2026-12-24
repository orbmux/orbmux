# shared-plugin-storage Specification

## Purpose

Change a card on one machine and see the other board redraw in place.

## Requirements

### Requirement: Synchronize connected clients

Connected clients SHALL converge on the latest authorized revision of each watched key without blocking rendering or delivering stale or unauthorized updates.

#### Scenario: A second board is open

- **WHEN** one client changes a card while another subscribes and filters its board
- **THEN** the second client sees the initial snapshot and converges on the committed revision without a missed change
- **AND** the cursor, filter, private draft and selected thread remain intact

#### Scenario: Updates arrive out of order

- **WHEN** the subscription receives a burst, duplicates and a gap followed by a deletion
- **THEN** the client resnapshots, labels stale data and ends at the newest deletion without reverting
- **AND** a slow or recursive subscriber cannot stall other keys or terminal input

#### Scenario: A watch outlives its view

- **WHEN** a callback is pending while its owner closes, reloads or loses permission
- **THEN** late results cannot update the replacement view or leak through general event streams
- **AND** a callback attempting to answer a question or move focus has no effect
