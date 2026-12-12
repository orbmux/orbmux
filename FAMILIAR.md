# Herdr TUI feature inventory

Herdr is a Rust terminal multiplexer whose background server runs agents, shells, editors, and other programs. One client can show agents from several machines, tell you which one needs an answer, and take you directly to its terminal. This inventory covers the public features of **v0.9.5**. [Release][release] · [Documentation at the release tag][tagged-docs]

## Workspaces, panes, and Git

- A session contains project workspaces, each with tabs and terminal panes. Create, name, reorder, focus, and close workspaces and tabs. Choose the starting directory, pass environment variables, and open a workspace, tab, or split in the background. Named sessions have independent servers, sockets, panes, and saved state. The CLI can list, attach, stop, and delete them. [Concepts][concepts] · [CLI reference][cli]
- Split a pane right or down, resize by dragging or by keyboard, zoom, swap panes, and move a running pane into another tab or workspace. Multiple clients can view different tabs on the same server. Scripts can create panes on a headless server with a configurable terminal size. [Pane controls][panes] · [Client and server][clients] · [Headless sizing][headless]
- Export a tab’s split layout or apply a saved layout to a new or replacement tab. A layout can specify split ratios, pane labels, working directories, environment variables, and commands such as an editor beside a test watcher. [Layout API][api]
- Create a Git worktree from a base revision or an existing local branch, open an existing checkout, and group the resulting workspaces under their repository. The sidebar can show the branch and upstream ahead/behind counts. Closing a workspace keeps its checkout. Removing a checkout preserves the branch and asks for confirmation before forcing removal of a dirty tree. [Worktree commands][worktrees] · [Sidebar fields][sidebar]

## Navigation and terminal interaction

- Use tmux-style prefix keys, direct shortcuts, or the mouse. Click to focus, drag borders or scrollbars, and right-click for context menus. A pane can forward right-click gestures to its application. Keyboard actions include directional focus, returning to the last pane, cycling agents, and jumping to a numbered workspace, tab, or agent. The searchable help shows the active bindings. [Quick start][quick] · [Keyboard][keyboard] · [Settings reference][settings]
- The **Go To** picker searches agents and terminals by name, agent kind, tab, workspace, branch, or path. Filter for blocked, working, idle, or finished agents and jump to the matching pane. Narrow terminals switch to a single-column layout with workspace and agent navigation, including on phones connected over SSH. [Go To][keyboard] · [Phone workflow][phone]
- Scroll through live output, drag or double-click to select text, and copy to the clipboard. Keyboard copy mode supports visual selection, word and paragraph movement, and forward or backward search. Open a pane’s scrollback in an editor, configure its retention limit, or clear a shell’s screen and history while keeping its prompt. [Copy mode][copy] · [Settings reference][settings]
- Pane applications can use true color, enhanced keyboard input, bracketed paste, and Kitty graphics in compatible terminals. Ctrl-click opens URLs and OSC 8 hyperlinks, with plugin handlers for custom links. Mouse capture can be switched off for the outer terminal’s own gestures. [Terminal controls][quick] · [Graphics][graphics] · [CLI reference][cli]

## Agents, status, and notifications

Herdr recognizes agents launched in ordinary panes. It identifies the foreground process and reads the live bottom of the terminal, or accepts lifecycle reports from an integration. An agent can also publish its own state and resume command. The integration settings suggest adapters for installed tools, and the CLI can install, remove, and check their versions. [Agents][agents] · [Integrations][integrations] · [Agent-side support][self-report]

| Support in v0.9.5 | Agents |
| --- | --- |
| Herdr provides a native session-resume integration | Antigravity CLI, Claude Code, Codex, Cursor Agent CLI, Devin CLI, Droid, GitHub Copilot CLI, Grok CLI, Hermes Agent, Kilo Code CLI, Kimi Code CLI, Letta Code, MastraCode, OMP, OpenCode, Pi, Qoder CLI, Qwen Code |
| Herdr provides state detection without a resume integration | Amp, Cline, Gemini CLI, Kiro CLI, Maki. Herdr labels Cline and Gemini detection as less tested. |
| The agent can report its own state | Command Code, Crush, Kiro CLI, Muse Code, Prime Agent. Kiro also appears in Herdr’s detection list. |

OMP and MastraCode require their integrations for state reporting. Letta’s integration is installed from the CLI. The support table and restore guide document the provider-specific requirements. [Agent support table][agents] · [Native session restore][restore]

- The sidebar summarizes pane state at the tab and workspace level using colors or distinct symbols. `blocked` marks a recognized question or approval, `working` marks activity, `done` marks an unseen completion, `idle` marks a settled agent, and `unknown` indicates an unclassified state. Each client tracks the completions it has seen. [Agent states][concepts] · [Status detection][agents] · [Display options][settings]
- Background completions and requests for input can trigger in-app, outer-terminal, or OS notifications. Configure delay, position, separate sounds for completion and input requests, and per-agent muting. A shortcut focuses the notification’s pane. Scripts can also post notifications. [Notifications and sounds][notifications] · [Notification command][cli]
- Give agents unique names and publish custom titles, status text, and metadata. Detection rules can update independently of the binary, accept local overrides, and be reloaded. Use a wrapper hint for agents hidden behind a launcher and `herdr agent explain` to inspect the rule that matched a live pane or saved screen. [Agent detection and diagnostics][agents]

## SSH and multiple machines

- Run Herdr inside an ordinary SSH session, or use `herdr --remote` to draw the remote session on a local client. Direct remote access supports SSH aliases, explicit hosts and ports, named sessions, and local or server keybindings. Pasting a clipboard image transfers it to a temporary file on the host and inserts the remote path. Windows clients also support image-file drops. [Remote access][remote] · [Windows capabilities][windows]
- Save SSH machines alongside Local, label them, and browse a combined agent list. The selected machine streams its pane, while the others continue reporting agent states and notifications. Each machine reconnects independently and shows its last known state while offline. Profiles can be renamed, disabled, re-enabled, or removed. [Connecting machines][machines]
- Interactive setup discovers remote sessions, checks compatibility, and can install or update Herdr with confirmation. OpenSSH handles authentication. Herdr supports keepalives, connection reuse on Unix, SSH-agent forwarding across reconnects, reachability checks, and interactive reauthentication on supported clients. [Machine setup and recovery][machines] · [Remote bootstrap][remote]
- Use `herdr --machine <label>` to inspect or control a saved machine from a script with the TUI closed. For example, list its agents, prompt a named agent, or create a worktree there. Pane IDs and agent names belong to the selected server. [Remote CLI commands][remote-cli]

## Persistence and recovery

| Event | What Herdr provides |
| --- | --- |
| Client closes or SSH disconnects | The server keeps shells, agents, and jobs running. Reattaching returns to their live terminals. [Live persistence][restore] |
| Server or machine restarts | A snapshot restores workspaces, tabs, splits, focus, and working directories. Ordinary panes start fresh shells. Supported agents can reopen their native conversations from a saved session reference or an agent-reported resume command. Starts can be staggered. [Session restore][restore] |
| Previous layout or screen is needed | Herdr retains recent layout snapshots for manual recovery and backs up unreadable session files. Opt-in pane history can replay recent screen contents after restart. [Snapshot and history recovery][restore] |
| Herdr is updated | An updated client can reconnect to a compatible running server. On supported Unix servers, experimental `--handoff` can transfer live terminal processes during server replacement. [Update and handoff][restore] |

## Automation and extension interfaces

- **Terminal control.** Inspect a pane’s foreground process, directory, split geometry, neighbors, and scroll position. Send text or key chords, run a command, and wait for literal text or a regular expression. Read the visible screen, wrapped or unwrapped history, or the screen used by detection. Supported reads can preserve ANSI formatting or retrieve an idle full-screen agent’s transcript by scrolling it and restoring its position. [Agent automation][automation] · [Pane commands][panes]
- **Agent coordination.** Start a named agent in an existing shell pane, prompt it, read its output, focus it, or wait for a chosen lifecycle state with a timeout. A script or another agent can start several helpers and collect their results. For example, `herdr agent wait reviewer --until blocked` waits for a question or approval. An ordinary prompt stops at a blocked agent so the caller can inspect the dialog and respond with explicit keystrokes. The bundled `herdr --skill` guide teaches these operations to agents. [Automation][automation] · [Agent skill][skill]
- **Direct terminal access.** On Linux and macOS, attach directly to an agent or ordinary terminal with scrollback and optional input takeover. For tools that consume live terminal frames, Herdr exposes read-only observer streams and a writable controller for input, mouse events, resizing, and scrolling. [Terminal attach and streams][attach] · [Windows support][windows]
- **Socket API.** Tools can send newline-delimited JSON over a Unix socket or Windows named pipe. Export the bundled JSON Schema, take a session snapshot, subscribe to lifecycle or output events, or wait for a matching event. Public methods cover workspaces, worktrees, tabs, panes, layouts, agents, notifications, integrations, and plugins. A custom agent view can filter and sort the sidebar by status, current workspace, or reported metadata. [Socket API][api]
- **Plugins.** Executable plugins can declare actions, build commands, startup and event hooks, keybindings, and link handlers. For example, a plugin can initialize each newly created worktree. Plugins can open terminal splits, tabs, zoomed panes, overlays, or popups. Herdr supplies invocation context, config and state directories, and command logs. Link a local checkout for development or preview and install a GitHub plugin pinned with `--ref`. Managed plugins can be updated individually or together, enabled, disabled, and uninstalled. [Plugin authoring and management][plugins]
- **Marketplace.** Search community plugins by repository or metadata and sort by popularity, activity, or recency. Authors publish a manifest and tag their GitHub repository with `herdr-plugin` for automatic discovery. [Marketplace][marketplace]

## Configuration, installation, and operations

- Configure Herdr in TOML or change common options in the settings UI. First-run onboarding opens integration setup. Print the commented defaults, validate a configuration, reload live settings, or reset custom keybindings with a backup. Bind multiple prefixes or shortcuts and launch a popup, temporary pane, detached command, or plugin action from a key. [Configuration][configuration] · [Config commands][config-commands]
- Choose a theme, inherit the terminal palette, or switch automatically between light and dark. Customize borders, gaps, scrollbars, sidebar width and collapse behavior, tab-bar position, and the outer window title. Sidebar rows support per-agent fields, conditional styling, and custom metadata. The tab bar can show host, time, zoom state, text, or output from a periodic command. [Themes and presentation][configuration] · [Settings reference][settings]
- Set the default shell, login behavior, starting directory, and per-launch environment. Experimental options include nested Herdr sessions, a macOS cursor anchor for CJK input methods, and temporary ASCII input in prefix mode on macOS and supported Korean IMEs on Windows. [Terminal defaults and input methods][configuration] · [Settings reference][settings]
- Install release builds on Linux and macOS (x86-64 or ARM64) or native Windows (x86-64, with bundled ConPTY). Distribution includes shell and Windows installers, manual downloads, Homebrew, mise, a Nix flake, and source builds. Herdr shows update notices and release notes in the TUI. Direct installs can switch between stable and preview. Windows plugins are marked preview. [Installation and updates][install] · [Release history][changelog] · [Windows capabilities][windows]
- Inspect client and server versions, protocol compatibility, socket paths, and restart requirements. Diagnostic logs rotate automatically. Shell completions are available for Bash, Elvish, Fish, PowerShell, and Zsh. [CLI reference][cli] · [Troubleshooting][troubleshooting]

## Orbmux today

Orbmux already runs a configurable worker per orb, delivers messages between paired threads with offline retries, and schedules bounded Autopilot turns. The prototype exposes these through the CLI and starts a fresh Codex process for each turn. Its design assigns pane management to tmux and calls for additional provider integrations and plugins. The proposed dashboard shows background activity, including approval requests and failures, in rows that update silently. Herdr’s worktree manager and API for reading and waiting on live terminal output are additional capabilities to compare. [Orbmux prototype](README.md#worker-and-delivery-behavior) · [Dashboard design](docs/superpowers/specs/2026-11-27-orbmux-design.md#what-the-dashboard-shows) · [Milestone backlog](docs/tasks/first-agent-thread.md)

[release]: https://github.com/herdrdev/herdr/releases/tag/v0.9.5
[changelog]: https://github.com/herdrdev/herdr/blob/v0.9.5/CHANGELOG.md
[tagged-docs]: https://github.com/herdrdev/herdr/tree/v0.9.5/docs/next/website/src/content/docs
[concepts]: https://herdr.dev/tui/docs/concepts/
[clients]: https://herdr.dev/tui/docs/concepts/#client-and-server
[cli]: https://herdr.dev/tui/docs/cli-reference/
[panes]: https://herdr.dev/tui/docs/cli-reference/#panes
[headless]: https://herdr.dev/tui/docs/configuration/#headless-terminal-size
[worktrees]: https://herdr.dev/tui/docs/cli-reference/#worktrees
[sidebar]: https://herdr.dev/tui/docs/configuration/#sidebar-row-layouts
[quick]: https://herdr.dev/tui/docs/quick-start/
[keyboard]: https://herdr.dev/tui/docs/keyboard/
[copy]: https://herdr.dev/tui/docs/keyboard/#copy-mode
[phone]: https://herdr.dev/tui/docs/how-to-work/#work-from-your-phone
[graphics]: https://herdr.dev/tui/docs/configuration/#kitty-graphics
[agents]: https://herdr.dev/tui/docs/agents/
[integrations]: https://herdr.dev/tui/docs/integrations/
[self-report]: https://herdr.dev/tui/docs/add-herdr-support/
[notifications]: https://herdr.dev/tui/docs/configuration/#notifications
[machines]: https://herdr.dev/tui/docs/connecting-machines/
[remote]: https://herdr.dev/tui/docs/persistence-remote/
[remote-cli]: https://herdr.dev/tui/docs/cli-reference/#saved-ssh-machines
[restore]: https://herdr.dev/tui/docs/session-state/
[automation]: https://herdr.dev/tui/docs/agent-automation/
[skill]: https://herdr.dev/tui/docs/agent-skill/
[attach]: https://herdr.dev/tui/docs/cli-reference/#direct-terminal-attach
[api]: https://herdr.dev/tui/docs/socket-api/
[plugins]: https://herdr.dev/tui/docs/plugins/
[marketplace]: https://herdr.dev/tui/docs/marketplace/
[configuration]: https://herdr.dev/tui/docs/configuration/
[config-commands]: https://github.com/herdrdev/herdr/blob/v0.9.5/src/cli.rs#L1029-L1035
[settings]: https://herdr.dev/tui/docs/config-reference/
[install]: https://herdr.dev/tui/docs/install/
[windows]: https://herdr.dev/tui/docs/windows-beta/
[troubleshooting]: https://herdr.dev/tui/docs/troubleshooting/

# Orca feature inventory

Orca can take a request from a GitHub issue or Slack thread, give several agents separate Git branches, and bring their changes back for review. The agents run on the user's own computers or cloud accounts with their existing provider subscriptions. This inventory covers Orca's public product features as of **3 December 2026**, including the 1.4.287 release. [Orca 1.4.287 feature list](https://github.com/stablyai/orca/blob/v1.4.287/README.md#features) · [User guide](https://orca.dev/docs) · [Release notes](https://orca.dev/changelog/1-4-287)

## Where Orbmux overlaps

| Area | Orbmux status | What that covers |
| --- | --- | --- |
| Cross-host agents | Implemented for a pair | One thread per orb exchanges questions and findings with one configured peer over an SSH tunnel. Messages queue offline, survive a restart and are deduplicated on receipt. [Two-host prototype](README.md#run-on-two-machines) |
| Live agent status | In the design | Every agent in a feature session automatically receives its teammates’ current activity over Agent2Agent (A2A), including across hosts. A joining agent receives the latest reports immediately. [Peer status design](docs/superpowers/specs/2026-11-27-orbmux-design.md#live-peer-status-over-a2a) |
| Teammate testing | In the design | A feature teammate can request a test directly by supplying the required artifacts and testing context. The tester reports the outcome for the exact revision or build. On failure, the requester automatically fixes the code and requests a retest within the available turns. [Teammate test design](docs/superpowers/specs/2026-11-27-orbmux-design.md#asking-a-teammate-to-run-a-test) · [Automatic repair](docs/superpowers/specs/2026-11-27-orbmux-design.md#fixing-a-failed-teammate-test) |
| Scheduled work and human input | Implemented for a thread | Autopilot takes a goal, interval, turn limit and standing instructions. A person can pause, answer and resume. An interruption or repeated lack of progress returns control for review. [Autopilot and delivery](README.md#worker-and-delivery-behavior) |
| Providers and history | Implemented in part | Any local executable can implement the JSON worker protocol. The included Codex adapter starts a fresh process each turn with recent events. The CLI exposes status and history. [Worker protocol](README.md#worker-and-delivery-behavior) · [Codex adapter](examples/codex_worker.py) |
| Git worktrees | In the design | Agents on the same feature and execution host share a worktree by default. A thread can use a separate worktree for an independent attempt. Across hosts, agents exchange committed revisions through Git. [Git worktree design](docs/superpowers/specs/2026-11-27-orbmux-design.md#git-worktrees) |
| Task review | In the design | Submitted work is ready for review until the user accepts it. An independent reviewer plugin can run tests and attach findings to the result. [Task review design](docs/superpowers/specs/2026-11-27-orbmux-design.md#accepting-a-task-result) |
| Interactive sessions, projects and plugins | In the design | Named projects group tmux sessions. The design includes a host picker, a multi-thread dashboard, streamed replies, model and context readings, inline approvals, reconnecting to a live provider session, additional providers and dashboard plugins. [Product design](docs/superpowers/specs/2026-11-27-orbmux-design.md) · [Milestone status](docs/tasks/first-agent-thread.md) |

The largest gaps in both the prototype and the written design are agents spawning workers in fresh Git worktrees, coordinating dependent tasks, accepting jobs from external services, reviewing PRs and CI in the workspace, and controlling that work from a phone.

## Parallel work and project management

- **Git worktrees** give each task a branch and checkout. Choose a base branch or commit, or start from a linked issue or PR. Launch several agents on parallel approaches, nest child workspaces, or link several issues and reviews to one workspace. [Worktrees](https://orca.dev/docs/model/worktrees) · [Parallel-agent example](https://orca.dev/docs/recipes/parallel-agents)
- **Project organization** supports existing checkouts, multi-repository project groups and plain folder workspaces. Pin, rename, filter, sleep, archive or delete workspaces. The Workspace Board groups worktree cards by status. Conductor users can bring over existing worktrees, setup scripts and eligible agent conversations. [Workspace lifecycle](https://orca.dev/docs/model/worktrees) · [Worktree status](https://orca.dev/docs/cli/worktree-checkpoints) · [Conductor migration](https://orca.dev/docs/migrate-from-conductor)
- **Workspace setup** can run repository hooks, share dependency directories and copy gitignored files into new worktrees. The explorer follows sparse-checkout directories. Resource Manager shows processes and workspace disk use. Cleanup rules can preview candidates, run by project and report which branches were kept. [Worktree configuration](https://orca.dev/docs/model/worktrees) · [File explorer](https://orca.dev/docs/editing/file-explorer) · [Resource Manager](https://orca.dev/docs/settings)
- **Supervised orchestration** is experimental. A coordinator creates a run, breaks it into tasks with dependencies, assigns attempts to workers on local or paired hosts, and collects results. Workers can start helpers, report heartbeats and escalate questions. The coordinator can block a task on a decision, inspect output and retry an attempt. [Orchestration](https://orca.dev/docs/cli/orchestration)
- **Agent communication** includes a coordinator inbox, direct and group messages, acknowledged deliveries and completion reports tied to the assigned attempt. Workers can also leave a short progress note or status on the worktree card. [Orchestration messages](https://orca.dev/docs/cli/orchestration) · [Worktree checkpoints](https://orca.dev/docs/cli/worktree-checkpoints)

## Agents, conversations and accounts

- **Agent launchers** detect installed CLIs and let the user choose a host, agent, model, reasoning effort, permission mode and chat or terminal where supported. Custom CLIs can run in a terminal. Users can set commands, arguments, environment and repository trust per host, and keep an existing agent's hooks and project instructions. [Supported agents](https://orca.dev/docs/agents/supported) · [Launch settings](https://orca.dev/docs/settings) · [Hooks and memory](https://orca.dev/docs/agents/hooks-memory)
- **Interactive chat** streams replies and tool activity, displays changed files and inline diffs, and lets the user answer questions or approve individual requests. Attach files and images, mention a file or folder, quote selected text from the editor or terminal, and view diagrams and other visuals inside a reply. [Native chat](https://orca.dev/docs/agents/native-chat)
- **Conversation controls** include switching between chat and the raw CLI with context on supported providers, planning, asking a side question in a fork, rewinding a turn and compacting context. Queue, edit or reorder follow-ups, steer an active turn, stop work, inspect a subagent or hand a conversation to another agent. [Chat controls](https://orca.dev/docs/agents/native-chat) · [Subagents and handoff](https://orca.dev/docs/agents/codex)
- **Session history and recovery** let users search provider transcripts across enabled hosts, resume an earlier conversation and reopen a worktree with its layout, focused tab and scrollback. A surviving terminal daemon can reattach the same process after the app closes. Experimental hibernation releases idle agent terminals and resumes eligible sessions on demand. [Session history](https://orca.dev/docs/agents/session-history) · [Session restore](https://orca.dev/docs/model/session-restore) · [Hibernation](https://orca.dev/docs/agents/hibernation)
- **Accounts and usage** show provider quotas, reset times, available credits, token usage and estimated costs where supported. Users can switch Claude or Codex accounts for new launches, share Codex history across accounts, and let eligible chats continue when a usage limit resets. [Account switching](https://orca.dev/docs/agents/codex-hot-swap) · [Usage and costs](https://orca.dev/docs/agents/usage-tracking) · [Chat settings](https://orca.dev/docs/settings)

Orca's published agent lists include Aider, Amp, Ante, Antigravity, Auggie, Autohand, Charm Crush, Claude Code and Claude Agent Teams, Cline, CodeBuddy, Codebuff, Codex, Command Code, Continue, Cursor CLI, DeepSeek Harness, Devin, Droid, Freebuff, Gemini CLI, GitHub Copilot CLI, Goose, Grok, Hermes, Kilo Code, Kimi Code, Kiro, MiMo Code, MiniMax, Mistral Vibe, Muse Code, OMP (oh-my-pi), OpenClaude, OpenClaw, OpenCode, Pi, Prime Agent, Qoder CLI, Qwen Code, Rovo Dev, Trae and ZCode. Chat, history, account switching and worker supervision each have their own provider coverage. Claude Agent Teams can open a pane per teammate. [Agent catalog](https://orca.dev/docs/agents/supported) · [Release agent list](https://github.com/stablyai/orca/blob/v1.4.287/README.md#supported-agents)

## Bots, integrations and automation

- **Persistent bots** have a name, a host, a chosen agent, editable `SOUL.md` and `MEMORY.md` files, skills and automations. Create one from a template, import a bot such as OpenClaw or Hermes, or share one by link. Bots can suggest work, maintain memory across jobs and delegate code changes to workers in fresh worktrees. [Bots](https://orca.dev/docs/bots) · [Bot import](https://orca.dev/docs/bots/import) · [Mobile bot management](https://orca.dev/docs/mobile)
- **Bot groups and human review** let people mention bots in shared conversations, including bots on paired computers. A bot can hand work to another member and surface a worker's workspace or PR for inspection. Its home shows work in progress, items awaiting a decision and upcoming automations. Owners choose who may ask the bot and which connectors it can use. [Bot groups and jobs](https://orca.dev/docs/bots) · [Bot access controls](https://orca.dev/docs/bots/security)
- **External requests and tools** let a bot take a Slack mention or DM, a GitHub issue or PR mention, or a Linear mention or label, and answer in the originating thread. Bots can use Gmail, Calendar, Drive, Docs and Sheets. Other connections include ClickUp, Airtable, Todoist, Zapier, Granola and Intercom, plus additional apps through Composio or MCP. [Connectors](https://orca.dev/docs/bots/connectors) · [Integration releases](https://orca.dev/changelog)
- **Event triggers** can start jobs from a webhook, a PR opening, a review request, a passing or failing CI check, a push, a deployment, a Linear assignment, incoming mail or an approaching calendar event. Rules can filter by project or person. Webhook URLs can be rotated and requests can require signatures. [Bot triggers](https://orca.dev/docs/bots/connectors)
- **Scheduled automations** run a prompt hourly, on calendar presets, or with cron or RRULE in a chosen time zone. Select a repository, workspace, host and provider, run a shell precheck, set a grace period for missed runs, and choose whether to reuse a session. Inspect run history, pause schedules or rerun a job on demand. [Scheduled automations](https://orca.dev/docs/cli/automations)

## Git, code review and issue tracking

- **Visual diffs** compare files or a whole worktree against a branch, commit or base ref. Use unified or split views, fold unchanged lines, compare images, resolve three-way conflicts and stage individual lines or hunks. Attribution marks edits Orca observed an agent make, and can export that metadata. [Diff viewer](https://orca.dev/docs/review/diff-viewer) · [Attribution](https://orca.dev/docs/review/attribution)
- **Review feedback** attaches notes to exact changed lines or ranges. Send a batch to an agent for revision, follow up and resolve the notes. A failing GitHub check can go back to an agent directly from the PR with the check name and link. [Diff annotations](https://orca.dev/docs/review/annotate-ai-diff) · [PR review and checks](https://orca.dev/docs/review/github)
- **Git operations** include staging, committing, amending, pushing and opening PRs or merge requests. Git Graph shows branches, tags, commits and changed files, and supports checkout, cherry-pick and revert. Configurable agent actions can draft commit messages, branch names and PR descriptions or help fix a failed hook or conflict. [Commit and push](https://orca.dev/docs/review/commit-push) · [Git Graph](https://orca.dev/changelog/1-4-255)
- **Hosted code review** connects GitHub, GitLab, Bitbucket Cloud, Azure DevOps and Gitea, with capabilities varying by service. View review state, threads, CI logs and check results. GitHub adds stacked PRs, auto-merge and merge queues. [Hosted reviews](https://orca.dev/docs/review/github)
- **Issues and boards** connect workspaces to GitHub or GitLab issues, GitHub Projects, Linear and Jira Cloud or Server/Data Center. Start a workspace from an issue, move GitHub Projects cards between columns, or use the Linear CLI to edit issues, comments, attachments and relationships. [GitHub Projects and issues](https://orca.dev/docs/review/github) · [Linear](https://orca.dev/docs/review/linear) · [Jira](https://orca.dev/docs/review/jira)

## Desktop workspace, editing and sharing

- **Tabs and split panes** put terminals, chats, browsers, editors, PRs and diffs side by side. Each worktree saves its layout. Quick Open finds files, the Jump Palette finds workspaces and tabs across hosts, and a floating workspace keeps a terminal, browser or notes outside any one repository. [Pane layouts](https://orca.dev/docs/model/tabs-panes-splits) · [Navigation](https://orca.dev/docs/model/quick-open) · [Floating workspace](https://orca.dev/docs/settings)
- **The terminal** supports local shells and remote sessions, split terminals, scrollback search, clickable paths and URLs, copying terminal context, and clipboard integration with tmux and Neovim. Import Ghostty settings or Warp themes. Save shell commands and prompt presets globally or by project and run them from desktop or mobile. [Terminal and Quick Commands](https://orca.dev/docs/terminal)
- **The code editor and file explorer** provide Monaco editing, autosave, format on save, multi-cursor editing, search, syntax highlighting and inline Git blame. Browse or transfer remote files, drag files or screenshots into agent prompts, or open a workspace in an external editor. [Code editor](https://orca.dev/docs/editing/monaco) · [File explorer](https://orca.dev/docs/editing/file-explorer)
- **Markdown and file previews** include a rich Markdown editor with tables, front matter, internal links, a table of contents and review annotations. Preview HTML with its local assets, Mermaid diagrams, PDFs, images, audio, video, CSV/TSV files and Jupyter notebooks beside the agent. [Markdown editor](https://orca.dev/docs/editing/markdown) · [Supported viewers](https://orca.dev/docs/editing/viewers)
- **Shared artifacts** turn an HTML or Markdown file into a public view link when publishing is enabled. Users or agents can publish, update, search or delete these artifacts from the app or CLI. [Artifacts](https://orca.dev/docs/cli/overview)

## Browser, desktop control and device testing

- **The worktree browser** embeds Chromium with DevTools, history, downloads and responsive viewport emulation. Profiles isolate cookies and site storage, support importing logins and offer an encrypted password manager. Remote pages can use the execution host's network. Memory Saver unloads idle pages, and an experimental option adds compatible Chrome extensions and side panels. [Browser](https://orca.dev/docs/browser/overview) · [Profiles](https://orca.dev/docs/browser/profiles)
- **Design Mode** lets a reviewer select a rendered element and send its HTML, selector, computed styles and screenshot to an agent. When source maps are available, feedback can include the source location. Collect notes across elements or draw on a screenshot before sending. [Design Mode](https://orca.dev/docs/browser/design-mode)
- **Browser automation** lets an agent inspect a page, fill fields, click, wait and take screenshots through the CLI. The computer-use feature, in beta, can inspect accessibility trees and operate native desktop apps and external browsers with the host's permissions. [Browser CLI](https://orca.dev/docs/cli/overview) · [Computer use](https://orca.dev/docs/cli/computer-use)
- **Mobile device testing** lets an agent drive an iOS Simulator or an Android emulator or device from a workspace, including taps, text input and gestures. The Android integration uses ADB. [Emulator controls](https://orca.dev/docs/cli/overview) · [iOS and Android skills](https://orca.dev/docs/cli/skills)

## Remote execution, mobile access and monitoring

- **Local and SSH execution** are available from the macOS, Windows and Linux desktop apps, with WSL support on Windows. Manage SSH targets, import OpenSSH configuration, use jump hosts and supported MFA or hardware keys, and reconnect to agents. Discover and forward listening ports, download remote files via SFTP, or open the checkout in VS Code Remote-SSH. [Installation](https://orca.dev/docs/install) · [SSH workspaces](https://orca.dev/docs/ssh)
- **Remote Orca Servers** are in beta. A desktop or headless `orca serve` host owns the repositories, terminals and agents. Pair desktop, web or phone clients with revocable access, leave work running while the laptop sleeps and reconnect to the same server. A headless host can run as a supervised service on macOS or Linux. [Remote servers](https://orca.dev/docs/remote-servers) · [Runtime options](https://orca.dev/docs/ways-to-run)
- **Per-workspace environments** are experimental. A repository recipe can provision a cloud VM, sandbox or local Docker container for a worktree, connect it over SSH or Orca Server, and define setup, suspend, resume and destroy actions. Compute and billing belong to the user's provider account. [Cloud VM recipes](https://orca.dev/docs/ways-to-run)
- **The iOS and Android companion apps** are in beta. Pair by code or link over LAN or Orca Relay. See work across hosts, receive push notifications, answer approvals, chat or use the terminal, dictate, attach photos and queue messages offline. A paired host runs the agent. [Mobile companion](https://orca.dev/docs/mobile)
- **Mobile workspace controls** include starting an agent, creating or cloning projects, editing and uploading files, browsing a page, commenting on diffs, staging changes and committing. Users can also manage bots, schedules, skills, connectors and supported provider accounts from the phone. Some controls require matching app and host versions. [Mobile files, projects and source control](https://orca.dev/docs/mobile)
- **Activity and notifications** show completions, failures and requests for input across worktrees. Jump from a feed item to its pane, mark it unread, mute a workspace, or tune notifications per machine. The experimental Agent Dashboard groups workers by state in a filterable board or pop-out window. The experimental Activity inbox brings agent replies and bot decisions together. [Agents feed](https://orca.dev/docs/activity) · [Notifications](https://orca.dev/docs/notifications) · [Agent Dashboard](https://orca.dev/docs/model/agents-sessions)

## CLI, extensions and preferences

- **The Orca CLI** gives scripts and agents structured JSON access to hosts, repositories, worktrees, sessions, terminal input and output, files, browser tabs, Linear, artifacts and scheduled jobs. The skills registry supplies version-matched guides, supports project or global installs, and can share versioned skill bundles between hosts through revocable links. [CLI reference](https://orca.dev/docs/cli/reference) · [Skills registry](https://orca.dev/docs/cli/skills)
- **MCP server management** adds tools from a catalog, URL or local command. Configure sign-in, select the host, agents and workspaces allowed to use each server, import existing agent settings, and grant tools to a bot. Supported chats can inspect connections directly. [MCP servers](https://orca.dev/docs/agents/mcp-servers)
- **Plugins** can add commands, status items, themes, icons, languages, editors and panels through Orca's host API. Users can browse the catalog, add a Git marketplace, manage versions and review code-running plugins before installation. [Plugin catalog](https://orca.dev/plugins) · [Plugin API](https://github.com/stablyai/orca/blob/main/docs/reference/plugin-host-api.md)
- **Personalization** includes remappable shortcuts, interface languages, fonts, colors and independent chat and terminal appearance. The status bar also lets users select a bundled desktop pet or import a custom one. [Settings](https://orca.dev/docs/settings) · [Pet menu](https://github.com/stablyai/orca/blob/main/src/renderer/src/components/status-bar/PetStatusSegment.tsx)
- **Voice dictation** enters speech into agent prompts, terminals or focused browser fields. It supports local speech models and optional cloud transcription, live text, microphone selection, custom vocabulary and optional cleanup. [Voice settings](https://orca.dev/docs/settings)
- **Installation and updates** include desktop installers, package-manager builds, stable and release-candidate channels, delayed or automatic app updates and separate agent CLI update checks. Users can keep the host awake while an agent works and control optional product telemetry in settings or through environment variables. [Installation and updates](https://orca.dev/docs/install) · [Settings](https://orca.dev/docs/settings) · [Telemetry controls](https://orca.dev/docs/telemetry)
