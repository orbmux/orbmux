## MODIFIED Requirements

### Requirement: Review before submission

The composer SHALL offer Ctrl+G to open the current draft in the external editor. Saving and closing the editor SHALL return the edited draft to the composer without sending or parking it. F3 SHALL remain unbound. The bundled composer SHALL omit Vim mode hints. A custom composer MAY opt into native Vim editing.

#### Scenario: Edit and review a new prompt

- **WHEN** a user types a prompt, opens it with Ctrl+G, adds a second line and saves and closes the editor
- **THEN** the composer shows both lines for review and no thread has started

#### Scenario: Continue typing after F3

- **WHEN** a user presses F3 while composing a prompt, reply or answer with the standard input behavior and types more text
- **THEN** the text is appended to the same draft and Ctrl+G remains available

#### Scenario: Answer a particular question

- **WHEN** another question arrives while a user edits an answer with Ctrl+G and the user returns and submits
- **THEN** ordinary validation and delivery apply once to the question originally being answered

## ADDED Requirements

### Requirement: Independent composer presentation

The default Lua composer and any selected replacement SHALL be able to place a private native editor and invoke standard user controls with the same public APIs. Presentation alone SHALL confer no draft access. Replacing all three interfaces SHALL leave no bundled role running.

#### Scenario: Compose without a text grant

- **WHEN** an ungranted custom composer displays a shared draft, the user edits with Ctrl+G and exits the composer with Esc
- **THEN** the edited text remains recoverable for the user and is absent from callbacks
- **AND** no prompt was sent or parked

#### Scenario: Use entirely custom roles

- **WHEN** the user disables every bundled interface, chooses a host and agent provider, writes a new prompt and explicitly submits it once
- **THEN** one turn starts on the confirmed host and no bundled interface is initialized

#### Scenario: Replace only the composer

- **WHEN** the user opts into Vim editing in a replacement composer and then reloads the standard one
- **THEN** the same draft remains available with standard input and unchanged external editing
