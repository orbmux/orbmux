# conversation-reader Specification

## Purpose

Let users choose how to follow a conversation while keeping sensitive content and decisions bound to the correct thread.

## Requirements

### Requirement: Independent conversation presentation

A reader chosen separately from the dashboard SHALL be able to show a live conversation, maintain a scroll anchor, reach pending requests and results and return to the original view. The default reader SHALL be a Lua plugin with the same public access.

#### Scenario: Read during streaming

- **WHEN** a reply grows while one window follows the tail and another is scrolled up
- **THEN** the first window follows updates and the second retains its reading position
- **AND** Backspace in navigation mode restores the invoking view and its selection

### Requirement: Reader privacy and decisions

The host SHALL support displaying protected content without returning that text to Lua. Plaintext access SHALL require a scoped reader grant and stay limited to verified started prompts, completed agent messages and submitted results. Decisions SHALL require host input bound to the exact visible target.

#### Scenario: Use a restricted reader

- **WHEN** a plugin with only an excerpt grant opens a conversation and requests transcript text
- **THEN** the host can display the conversation but the separate plaintext request is denied

#### Scenario: Revoke text access

- **WHEN** a reader has transcript access and then loses its grant during an update
- **THEN** no subsequent text reaches the old instance and no ungranted content appears in its event history

#### Scenario: Receive a newer request

- **WHEN** a new question or result appears while a prior action waits for confirmation
- **THEN** the original action applies only if the original target is still valid
- **AND** no approval, answer or acceptance is redirected to a later item
