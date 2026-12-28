## Purpose

Receive an optional alert, switch deliberately and return to the same draft or editor pane.

## ADDED Requirements

### Requirement: Notify without moving focus

The workspace SHALL remain usable standalone and allow an operator to opt into scoped notifications and a replaceable foreground attachment policy.

#### Scenario: An agent asks a question

- **WHEN** a running watcher sees an online thread enter waiting and sees it again on reconnect
- **THEN** the notification sink receives one address and fixed wording without titles or content
- **AND** focus stays in the editor and no request is answered

#### Scenario: The operator deliberately returns

- **WHEN** the operator switches back from tmux with a waiting request in the focused workspace and a reply suspended
- **THEN** the default policy opens the dashboard and the user can resume the same reply and caret
- **AND** the reverse switch returns to the exact editor pane without changing projects

#### Scenario: The optional integrations are absent

- **WHEN** the operator launches in a plain terminal with no watcher, desktop service or tmux
- **THEN** the configured home, picker, board and native controls work without a notification grant
- **AND** an explicit reader target bypasses the distribution policy
