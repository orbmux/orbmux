# Interactive plugin views for Orbmux

Approved design · 20 December 2026 · ORB-38 through ORB-42

**A plugin author should be able to build a keyboard-driven Kanban board with the public Lua API.** After a Wayland notification, switch from tmux, find a thread by hand or by typing a few words, read it and return to the same selection. A parked reply stays private throughout.

The [ORB-37 trials](../../decisions/plugin-interfaces.md) found a gap. The picker could open a specific thread. AgentBoard could draw a custom layout, but it received only counts and its read-only buffer rejected local mappings. A board author had to send the user to a separate picker to act on a card.

## Decisions from the brainstorm

- Plugins define their layout, local keys and movement rules. A row, a multiline card or a day on a calendar can be a selectable region. Moving focus works in read-only views.
- Users choose placement and can replace the default dashboard. The notification plugin can decide how to respond on return, including leaving the current view alone.
- Orbmux owns terminal rendering, focus, view lifetime and the native editor. Keep the existing Plug manager, tmux handoff and Ctrl+G external editor behavior.
- Search should cover name, project, agent and short excerpts from the conversation, including the last message the user sent. Unsent drafts always stay private.
- Trusted plugins can automate work. Daemon plugins have persistent storage. The interactive view should work without requiring an automation plugin.

## First milestone

Start by protecting the thread summaries that Lua can already read. Then prove read-only interaction in the client with a compact Lua board. The board supports filtering in place. A separate finder example is deferred. Keep the built-in dashboard available while we test the public API.

### Protect the first line of a draft

**ORB-38 is complete.** The [new-thread composer](../../../src/ui/client.rs) derives a title from the first line before sending. Pressing F5 can leave that title on an unsent thread. Previously the [plugin summary](../../../src/ui/client/plug.rs) copied this private text into `thread_name`. The [catalog](../../../src/catalog.rs) now records names explicitly shared with plugins.

Filters, pickers and events receive the public name or a [neutral label](../../plugins.md#client-api-v1) for generated and unverified titles, including legacy records and remote hosts. The full address remains the identity. A later change of status alone cannot prove that the original first line was ever sent. The built-in reader and dashboard keep their existing titles. This trades some name matches on older threads for draft privacy.

### A board you can navigate

**ORB-42 is complete.** The [Kanban plugin](../../../examples/kanban.orbmux/plugin/kanban.lua) implements the movement rules below. Follow the [demo](../../plugins.md#navigate-the-kanban-board) or read the [internal author trial](../../decisions/kanban-authoring.md).

**ORB-41 is complete.** The [filter API](../../plugins.md#filter-a-live-view) lets each view commit or cancel a query. [Preview access](../../plugins.md#allow-conversation-excerpts) covers one loaded instance in one client. [Terminal tests](../../../tests/plugin_preview_access.rs) exercise grants, stale responses, cross-pane revocation and reload.

**ORB-40 is complete.** The [live view API](../../plugins.md#open-a-thread-from-a-region) adds workspace-scoped summaries and reader navigation. [Terminal tests](../../../tests/plugin_live_regions.rs) cover selection across changes, cancellation and restoring the original draft.

**ORB-39 is complete.** The [region API](../../plugins.md#select-rows-and-cards) supports plugin-defined movement on synthetic rows and cards. [Terminal tests](../../../tests/plugin_regions.rs) exercise a two-column layout, a shorter destination column and a stacked layout.

At 120 columns, the example groups threads into columns. At 50 columns, it stacks the groups. A card can occupy two lines. The plugin decides which card a key selects, including after the layout changes.

| Key in the example | Lua behavior |
| --- | --- |
| `j` / `k` | Select the next or previous card in the group. |
| `h` / `l` | Select the same ordinal in the previous or next nonempty group. Use its last card if the group is shorter. Stay put at an outer edge. |
| `/` | Edit a filter in a view-local prompt. Keep printable keys and paste in the prompt. Enter applies the filter and Esc restores the previous filter and selection. |
| Enter on a card | Request the reader for the selected thread. |

For example, pressing `l` on the third Working card selects the second Review card when Review has only two cards. The threads retain their statuses. Changing an agent's state would be a separate action. A tree plugin could instead bind `l` to select the first child.

Backspace in reader navigation mode returns to the board with the filter, selection and scroll restored where possible. Closing the board with `q` returns to the originating pane and its untouched draft. Preserve `:`, prefix navigation and a reliable close path even if a callback fails. Keep existing [placement rules](../../plugins.md#choose-where-a-plugin-opens).

### Contract between Lua and Rust

1. **Declare the view.** Opt in when opening a read-only buffer. Region mode uses the full drawing area and has one selection cursor. The native document remains available as a fallback if the plugin detaches. Plain buffers, editable Vim mappings and existing [canvas callbacks](../../../openspec/specs/plugin-canvas/spec.md) keep their current behavior. Each view has its own selection, filter, scroll and local bindings, even when two panes show the same document.
2. **Describe the content.** Lua receives the available dimensions, current query, selection and a snapshot of the pane's visible threads. It returns an ordered collection of regions with unique stable IDs, rectangles in logical terminal cells, drawing instructions and optional thread references. One region can cover several lines. Headings and separators can be ordinary drawing. A calendar can omit thread references entirely.
3. **Navigate.** A local mapping receives the selected region's ID, the layout and the same snapshot used to draw it. Lua chooses a destination by region ID. Rust validates the result, scrolls the viewport to reveal it and renders the selection. Lua can style the selected region. Rendering alone cannot move focus or trigger an action. No raw terminal access is needed.
4. **Open.** Bind a thread region to an entry in the supplied snapshot. Rust resolves that entry to the pair `(execution_host, thread_id)` at layout time. On activation, verify the view and selection are current and the same thread is visible and online. An action can open the reader. It cannot answer an approval, submit a prompt or edit the read-only buffer.
5. **Protect input.** Dispatch local mappings only to the focused view in idle Normal mode. An active prompt consumes its own input. Paste never runs a mapping. Unhandled keys cannot reach the reader underneath. Existing editing, yank and undo behavior in other buffers stays intact.

Refresh on changes to visible summaries, permitted previews, layout, filter or selection, even if status totals stay constant. Keep the selected ID across reordering and resizing. For threads, use the full host and thread identity independent of column or label. On initial open choose the first item. If the selection disappears during a live update, clear it and require a new selection before Enter can act. An intentional new filter can select its first match. An empty view has no active item.

Discard late replies after changes to the view, snapshot, focus, workspace or plugin. Never replay a pending Enter against a new target. Reject duplicate IDs, overlapping interactive regions and invalid targets. Keep the view closable, report failures in `:Plug health` and preserve normal [buffer recovery](../../../openspec/specs/plugin-buffers/spec.md). Bound the layout and callback work. Clip drawing at grapheme boundaries.

### Thread search and privacy

Start with the [picker's thread summaries](../../plugins.md#interactive-thread-pickers). Use workspace and session names for project searches and provider for agent searches where available. Let Lua choose matching, ordering and presentation. Include both host and thread ID when distinguishing otherwise identical results.

Require separate, explicit permission for each loaded plugin instance, including personal scripts. The grant covers picker and interactive view callbacks for threads visible in the invoking pane, across this client's workspaces. Explain that scope and the plugin's ability to remember excerpts before granting access. Other clients require their own grants. On revocation, unload the instance, discard its pending work and clear its preview displays immediately. A fresh instance, reload or client restart starts without preview access. Metadata search works without excerpts.

Provide two optional plain-text excerpts per visible online thread. Take the tail of the last user prompt that started a turn and the last ordinary agent message from a completed turn. Cap each at 256 Unicode code points and clip at a grapheme boundary. Queued work becomes eligible only when its turn starts. Follow the [reader's message boundaries](../../../src/ui/live.rs), including removal of streamed question prefixes. Omit an excerpt if its origin is ambiguous. Exclude tools, questions and answers, approvals, submitted results, private reasoning and peer or scheduled inputs.

Keep unsent prompts, private composer contents and composer keystrokes out of plugin data. Never use a draft as a fallback. Keep sensitive callback input out of diagnostics and use synthetic text in fixtures.

## How to verify the design

- Use the [sample pane](../../../examples/fixtures/pane.json) with `laptop/review` and `devbox/review`. Move between groups, open the waiting thread directly and return. Reorder the cards while counts stay constant, then disconnect the selected host while Enter is pending. The other review must never open by accident.
- Test two views with different filters at 50 and 120 columns in a private tmux server. Resize with a multiline selection, exercise empty groups, scroll beyond the first screen and try a broken mapping. Check the original draft and Ctrl+G afterward.
- Park a new prompt with a unique marker on line one. Check existing Lua callbacks before and after reload, rename and remote refresh. Change the draft before sending and verify the original marker never reaches Lua, even after the status changes.
- Put distinct synthetic markers in a submitted message, a reply and an unsent draft. Search with and without preview access and after revocation. Verify the draft marker never reaches Lua. Test truncation with wide and combining characters.
- Ship a working Lua Kanban example, LuaLS definitions, offline help and fixture output that shows regions and selected targets. Ask an author to change horizontal movement without modifying Rust.

## Delivery order

Use one OpenSpec change per task, following the [roadmap](../../tasks/programmable-orbmux.md#interactive-plugin-views).

| Task | First observable result | Max effort |
| --- | --- | --- |
| ORB-38 · Complete | Keep unsent text out of existing Lua thread names, including parked and legacy threads. | **Yes** (`ultra`) |
| ORB-39 · Complete | Navigate read-only rows and multiline regions with plugin-defined keys using synthetic data. | **Yes** (`ultra`) |
| ORB-40 · Complete | Open a thread from a live board and return to the same selection across refreshes. | **Yes** (`ultra`) |
| ORB-41 · Complete | Filter in place by metadata and permitted conversation excerpts while keeping drafts private. | **Yes** (`ultra`) |
| ORB-42 · Complete | Publish and try the Kanban board with public documentation, fixtures and real tmux. | **No** (`default`) |

Leave Lua method names, the internal representation of layouts, the scrolling algorithm and the preview transport to the individual OpenSpec designs. Keep the movement rules in the example plugin so authors can change them independently.

## Further projects

**Dashboard replacement and notifications.** Let users make a plugin view their dashboard and configure how a notification plugin reacts on return. Preserve a built-in fallback, `--clean` and a way to resume the previous view. Design how one plugin invokes another across today's separate Lua states. The first milestone only needs a command to open the view.

**Autonomous daemon plugins.** Let a trusted plugin hand completed work to a reviewer while clients are away. Give each plugin persistent storage scoped to its orb and identity. Design the grants for actions, restart recovery, duplicate event handling and how clients observe changes together. A board should be able to show that workflow without starting a second copy in each client. The current [team preview](../../plugins.md#preview-a-team) continues to create no agents.
