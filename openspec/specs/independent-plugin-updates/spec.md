# independent-plugin-updates Specification

## Purpose

Update Kanban on its own and deliberately return to the distribution recommendation.

## Requirements

### Requirement: Update a plugin independently

Plug SHALL preserve a user's explicit independent plugin update across restart and distribution changes and require review before returning to a recommended version.

#### Scenario: A named update advances only the board

- **WHEN** an operator updates Kanban from its upstream and approves the new revision
- **THEN** the lock records the chosen commit and independent selection without moving the distribution or unrelated plugins
- **AND** the review exposes necessary shared dependency changes and blocks incompatible requirements

#### Scenario: A general update has competing tips

- **WHEN** the distribution recommends B and the plugin's own tracking branch offers C
- **THEN** general review proposes B for a follower and C for an independent tracker
- **AND** the user's choice survives restart and personal pins or fixed refs cannot be bypassed

#### Scenario: Return to the recommendation

- **WHEN** the operator reviews `follow kanban` for an older recommended revision
- **THEN** the review shows the downgrade and cancellation retains the independent version and mode
- **AND** confirmation records the reviewed recommendation and later updates follow the distribution again

#### Scenario: The last declaration disappears

- **WHEN** an upstream edit drops an independently updated plugin
- **THEN** sync shows the proposed removal and how to keep a personal entry
- **AND** a copied standalone declaration keeps the plugin available independent of the distribution

#### Scenario: The revisions already match

- **WHEN** a user explicitly confirms independent tracking while upstream and the recommendation point to the same commit
- **THEN** Plug records the mode change even though the installed bytes are unchanged
- **AND** the next general update proposes the plugin's own upstream until the user chooses to follow the distribution again
