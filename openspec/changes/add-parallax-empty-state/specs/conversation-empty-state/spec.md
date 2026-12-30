# Parallax in empty conversations

## Purpose

Let people recognize an untouched conversation at a glance while keeping the first prompt ready for input.

## ADDED Requirements

### Requirement: Show Parallax before the first prompt

On the first eligible frame, the client SHALL show one faint Parallax symbol in each empty new-thread composer or unarchived reader waiting for its first prompt. It SHALL apply the same rules in standalone, tmux and `--clean` sessions regardless of provider. The dashboard, lists, forms and plugin views SHALL retain their current appearance.

#### Scenario: Open a new conversation

- **GIVEN** a selected session and enough space for the mark
- **WHEN** the user opens a new thread with `n`, the configured new-thread shortcut or `:ThreadNew`
- **THEN** the mark appears between the workspace information and the prompt
- **AND** the cursor is ready for typing without creating a thread or launching a provider

#### Scenario: Open a saved thread with no turns

- **WHEN** the user opens an untouched parked thread directly or creates one with `/cd`
- **THEN** the mark appears above the first prompt, including while the reader shows its “Write a prompt…” placeholder
- **AND** the thread title, working-directory notice, status and hints remain visible in their usual positions

### Requirement: Yield to input and conversation history

The mark SHALL disappear on the same frame as the first draft character, including a space, newline or paste. Clearing all unsent text SHALL restore it if the conversation is still fresh. Any transcript entry, saved or parked draft, submitted prompt, active turn, pending request, result, activity or Autopilot goal SHALL disqualify the reader even if no message is currently visible.

#### Scenario: Type and clear

- **WHEN** the user types a space, clears it, pastes several lines and clears them
- **THEN** the mark is hidden, visible, hidden and visible in that order
- **AND** neither the draft nor the editor undo history contains logo characters

#### Scenario: Save or submit

- **WHEN** the user saves a draft with F5 or sends the first prompt
- **THEN** no mark flashes while the input clears or while the client awaits a fresh snapshot
- **AND** reopening that conversation, scrolling to blank space or resizing does not bring it back

#### Scenario: Receive content from elsewhere

- **GIVEN** an empty reader with a cached frame
- **WHEN** another client or agent adds a message, tool event or approval request
- **THEN** the next frame shows the updated conversation without the mark
- **AND** the new content wins even if it arrived behind another view

### Requirement: Respect the active view and pane boundaries

The client SHALL draw only in unused conversation rows. Editors, pickers, command entry, command output, help, connection errors and other views that take over input SHALL suppress the mark. On return the client SHALL recheck the current draft and conversation. Decoration SHALL leave cursor position, focus, scroll anchors, page height and all existing text unchanged.

#### Scenario: Edit outside the ordinary composer

- **WHEN** the user opens the external editor with Ctrl+G or selects a provider over a fresh prompt
- **THEN** the other view owns the pane without the logo
- **AND** returning to an empty prompt restores it, while returning with edited text keeps it hidden

#### Scenario: Resize a split

- **GIVEN** one empty conversation and one active conversation in adjacent panes
- **WHEN** the user resizes or zooms either pane
- **THEN** only the empty conversation can show a centered, complete logo
- **AND** below 30 free columns or 11 free rows it vanishes without clipping, wrapping, stale cells or changes to the adjacent pane

### Requirement: Render a quiet terminal-native mark

The client SHALL rasterize the Parallax symbol as one-column Unicode Braille characters, with each cell representing two columns by four rows of dots. It SHALL preserve the tilted ring, central dot and open gaps. The mark SHALL be stationary on first paint and SHALL require no mouse handling, image protocol or separate process.

#### Scenario: Adapt to the pane palette

- **WHEN** the mark is static and foreground and background colors are known
- **THEN** each painted cell uses 18% of its shaded ink color and 82% of the pane background, mapped to the available color depth
- **AND** the background, blank cells and all following text keep their original styling

#### Scenario: Fall back safely

- **WHEN** the static palette is unknown or limited to 16 colors
- **THEN** the client uses the terminal's default foreground with dim intensity
- **AND** with `NO_COLOR` set, a dumb terminal, or known incompatible character widths, it leaves the area blank

#### Scenario: Wait for the animation

- **WHEN** successive refreshes report the same empty conversation, dimensions and theme during the first 10 seconds
- **THEN** the logo rows stay byte-identical without extra animation redraws
- **AND** no logo data reaches conversation history, a provider request, stored drafts or noninteractive output

### Requirement: Loop Orbit in the focused empty conversation

The client SHALL transform the mark into Orbit after 10 seconds of uninterrupted focus and inactivity. It SHALL loop only the orbital motion and lighting, keep data refresh independent of animation frames and stop scheduling frames when the mark is hidden or unfocused.

#### Scenario: Complete more than one orbit

- **GIVEN** an empty composer or untouched first-prompt reader with room for the mark
- **WHEN** it remains focused and idle for 10 seconds
- **THEN** the shell opens into a ringed planet and the central dot becomes a moon
- **AND** the moon continues circling without a pause, fade to the static logo or repeated entrance
- **AND** the cursor, prompt and other panes retain their layout

#### Scenario: Cancel and restart

- **WHEN** the user types, pastes, opens an overlay, switches panes or the terminal reports focus loss
- **THEN** motion stops and the usual draft and visibility rules apply on the next frame
- **AND** returning to a focused, eligible mark starts a new 10-second wait

#### Scenario: Receive content or lose space during motion

- **WHEN** an incoming turn, a disconnect or a smaller pane removes eligibility
- **THEN** the client clears all animated cells and cancels the animation deadline
- **AND** resizing within eligible dimensions keeps the current phase and refits the art
