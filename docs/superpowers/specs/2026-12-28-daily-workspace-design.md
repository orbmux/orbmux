# A daily Lua workspace for one operator

**Verified v0.0.1 candidate · Phase 10 only.** [ORB-92 through ORB-98](../../tasks/daily-workspace.md) cover the workspace distribution. Phases 11 and 12 have no release dependencies, implementation tasks or acceptance checks in this milestone.

## What makes the release useful

An agent asks for approval while I am writing code. I finish the edit, bring Orbmux forward, find the thread by project or a few letters of its name, read the request and decide what to do. I can leave a half-written reply, check another agent on the board and come back to my draft. I can do all of this in an ordinary terminal. On Wayland I can opt into a desktop alert. In tmux I can switch with my prefix and `a` and return to the exact pane I left.

The same installation should work before I have any threads. I can choose a workspace, create an agent session, select a provider and prepare a prompt using Orbmux's own controls. Opening a form, navigating or receiving a notification never sends anything.

## Decisions from the discussion

- Ship a usable set of defaults. Plugins own their terminal interfaces and the choice of where to land. Personal Lua takes precedence over distribution defaults, including placement and mappings. Keep the existing Plug review and recovery workflow.
- Orbmux owns first launch, project discovery and selection, agent sessions, provider choice, confirmations, terminal rendering and lifecycle. A dashboard can request a host action. Neither the distribution nor a tmux pane chooses a project from a working directory.
- Start with a project view and keep a global view close at hand. Search by public name, project and agent. Conversation tails require permission. Unsent drafts stay private. Closing a view keeps the draft. Explicit discard erases it across views. Keep Ctrl+G unchanged.
- Target one person's daily use in v0.0.1. Existing remote agents, client tabs, private drafts and daemon state keep working. None of these requires synchronizing the user interface between clients.

## Defaults and trade-offs

The [Daily kit](../../../examples/daily/README.md) provides the configuration below. The [release report](../../decisions/daily-workspace.md) records the compatible host, verified workflows and limits.

### Installation and ownership · ORB-92

Use v0.0.1 for the workspace distribution and record the compatible Orbmux revision separately. The [Rust package](../../../Cargo.toml) has its own version. Keep the distribution in a separate Git repository following the [sharing guide](../../distribution-sharing.md). Orbmux keeps the roadmap and public API contracts. The distribution owns its Lua configuration, installation guide and end-to-end checks. A local Git remote is enough during development.

Use `init.lua`, portable declarations under `lua/plugins/`, a tested `plug-lock.json` for dependencies and a small `plugin/` attachment script in the same repository as its policy. Keep the dashboard, picker and board independently installable. A copied declaration needs only its own declared sources. Reuse the bundled reader and composer unless the user selects others. No mandatory account, desktop service, tmux integration, draft access or extra daemon.

Start with a working home that can reach the native workspace chooser, session and composer forms. Document both the fresh-profile shortcut and adding the distribution to an existing profile. Demonstrate a personal override surviving a reviewed update. A declined install must leave the previous setup usable.

### Dashboard and search · ORB-93

Use the [dashboard snapshot and requests](../../plugins.md#manage-sessions-from-a-lua-dashboard). A project is an Orbmux workspace. Respect an explicitly scoped pane. In All sessions, start with the visible selected session's workspace when available, otherwise show all visible work. Label Unassigned and empty sessions. One dashboard key clears the local project filter or restores it. A pane restricted to one workspace uses the host chooser to change scope. Clearing a presentation filter never expands host access.

Show waiting questions and approvals first, then results for review and other activity. Keep a visible count of waiting work outside a local filter within the authorized snapshot. Identify sessions by owner and ID, threads by execution host and ID. Resolve actions against current rows. Provide a clear path to the host's creation controls from an empty view.

Offer a Telescope-style `:Find` using the [thread picker](../../plugins.md#interactive-thread-pickers). Rank matches as the user types across visible active threads, including public thread name, workspace, session, provider and address. Display the scope so a notification from another project is easy to find. Enter opens the selected reader. Backspace returns to the same query. Esc cancels. Search works with no preview grant. With [explicit access](../../plugins.md#allow-conversation-excerpts), also match the bounded last user or agent message supplied by the host. Never persist excerpts or index private titles, drafts or unseen rows.

### Board and customization · ORB-94 and ORB-96

Adapt the [Kanban example](../../../examples/kanban.orbmux/plugin/kanban.lua) into an independently selectable plugin. Group live threads by status. Use local `h/j/k/l` movement, `/` to filter and Enter to inspect a card. Preserve the selected address across refreshes and reader return when possible. Moving the cursor changes no agent state. Stack lanes on narrow terminals and make truncation visible.

Supply a small terminal palette, text labels that work with `NO_COLOR`, discoverable commands and remappable keys. Use [Plug style](../../plugins.md#customize-a-view) and ordinary plugin options. A user can replace the dashboard, change one key or disable Kanban without forking the distribution. Keep host escape, editor and confirmation controls available.

### Attention and return · ORB-95

Reuse the [Wayland watcher](../../public-protocol.md#get-wayland-notifications) as an optional, separately started helper with scoped `events.subscribe` access. Provide a reviewed copy or pinned download alongside the distribution so a user needs no Orbmux source tree. Alerts contain an address and fixed wording. No attention event takes focus. When a notified thread is outside the current workspace, the operator chooses whether to switch.

Use [OrbAttached](../../plugins.md#choose-what-opens-on-attachment) for foreground decisions. The default opens the dashboard for waiting work and otherwise resumes the prior view if available. A fresh client falls back to the configured home. Preserve explicit targets, clean startup and `:Tab resume` in the same client. Switching to tmux is optional and has no effect on project membership.

### Public API review and release · ORB-97 and ORB-98

Record gaps against the installed public API as they appear. Two distinctions matter today. A scoped pane requires the workspace chooser to reach All sessions. Also, `OrbAttached` receives a waiting count and can select a layout, dashboard or resume. It cannot target a specific completed thread. For v0.0.1, offer manual result selection from the dashboard or picker. Keep direct landing on a completed thread as a follow-up for plugins that want it. Avoid private Rust hooks and hidden access to daemon files.

Verify a pinned candidate from outside the source tree with fresh and existing profiles, synthetic agents and isolated Git sources. Repeat the daily workflow standalone and with the optional integrations at 50 and 120 columns. Include declined review, offline startup after install, personal overrides through update and rollback, stale selections, preview revocation, exact pane return, Ctrl+G success and failure, draft recovery and explicit discard. Record versions, commands, observed outcomes and unrun checks. Keep release preparation separate from publication and from the independent ORB-80 trial.

Repository names, visual details, key choices, ranking weights, fixture organization and packaging mechanics are left to the implementer. Every required workflow must work through documented interfaces. A reproduced blocker gets a focused public API proposal before release.

## Deferred beyond v0.0.1

- **Phase 11 · Client sessions.** Restore named client layouts across restarts. Allow separate clients to navigate independently or opt into shared tabs, selection and follow modes. Keep these distinct from the existing agent sessions. No saved layout may contain private drafts or grants.
- **Phase 12 · Remote collaboration.** Attach to a shared client session through trusted routes with host-run plugins and local rendering. Enforce viewer, navigator and operator presets with project, agent and plugin restrictions. A follower stays in a permitted view when the driver opens private work.

Neither phase has a target version. Revisit both after using the daily workspace.
