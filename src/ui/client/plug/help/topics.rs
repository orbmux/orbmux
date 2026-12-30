//! Short offline references. Each example is the actual file shipped in the checkout.
pub(super) struct Topic {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub summary: &'static str,
    pub body: &'static str,
    pub example: Example,
}

#[derive(Clone, Copy)]
pub(super) struct Example {
    pub path: &'static str,
    pub text: &'static str,
}

macro_rules! example {
    ($path:literal) => {
        Example {
            path: $path,
            text: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $path)),
        }
    };
}

const WAITING: Example = example!("examples/waiting.orbmux/plugin/waiting.lua");
const FINDER: Example = example!("examples/finder.orbmux/plugin/finder.lua");
const STATUS: Example = example!("examples/statusline.orbmux/plugin/statusline.lua");
const RECENT: Example = example!("examples/recent.orbmux/plugin/recent.lua");
const SCRATCH: Example = example!("examples/scratch.orbmux/plugin/scratch.lua");
const COLUMNS: Example = example!("examples/columns.orbmux/plugin/columns.lua");
const SHARED: Example = example!("examples/shared.orbmux/plugin/cards.lua");
const MERGE: Example = example!("examples/merge.orbmux/plugin/merge.lua");
const PREFERENCES: Example = example!("examples/preferences.orbmux/plugin/preferences.lua");
const TRACE: Example = example!("examples/diagnostics.orbmux/plugin/diagnostics.lua");
const WORKLOG: Example = example!("examples/worklog.orbmux/plugin/worklog.lua");
const READER: Example = Example {
    path: "src/plugins/bundled/reader.lua",
    text: crate::plugins::BUNDLED_READER,
};
const COMPOSER: Example = Example {
    path: "src/plugins/bundled/composer.lua",
    text: crate::plugins::BUNDLED_COMPOSER,
};

pub(super) const TOPICS: &[Topic] = &[
    Topic {
        name: "getting-started",
        aliases: &["start", "plugins", "plugin", "help"],
        summary: "Write your first plugin",
        body: "1. Run :Plug health to find your config directory. The default is ~/.config/orbmux.
2. Save the example as plugin/waiting.lua there.
3. In a normal client, run :Plug reload and then :Waiting. Select a row and press Enter to open it.

Open :Commands to find commands by name or description. In --clean mode, use :help or test from the shell. User plugins stay disabled.

See also  config, portable, authoring, checkhealth, bundled-dashboard, bundled-reader, bundled-composer, neovim, fixtures, reload",
        example: WAITING,
    },
    Topic {
        name: "config",
        aliases: &["dotfiles", "lua/config", "options.lua", "lazy.lua", "keymaps.lua", "autocmds.lua", "plug init"],
        summary: "Organize personal Lua configuration",
        body: r#"Run orbmux plug init in a shell to add missing starter files. Run :Plug health to find your profile. Existing files are preserved.

lua/config/options.lua runs first. Use require("plug") for colors, layout, placements and tabs. Other helpers such as lua/config/theme.lua load once with require("config.theme").

The starter init.lua calls require("config.lazy"). Put the single plug.setup call in lua/config/lazy.lua and return plugin lists from lua/plugins/*.lua. An existing root controls setup. Without a root, lazy.lua loads automatically and absent setup defaults to importing lua/plugins/.

The client runs plugin/*.lua, then lua/config/keymaps.lua and lua/config/autocmds.lua in separate Lua states. Use orb.keymap.set for prefix keys and orb.on for events. Review personal scripts before copying them.

Press e for a mapping example. Uncomment the mapping, run :Plug reload and press your prefix then N. Use orbmux --clean to skip user Lua.

See also  portable, bindings, orb.keymap.set, orb.on, checkhealth"#,
        example: example!("examples/starter/lua/config/keymaps.lua"),
    },
    Topic {
        name: "portable",
        aliases: &["lua/plugins", "plugin declarations"],
        summary: "Install from one copied Lua file",
        body: r#"Run :Plug health to find the config directory. Save a trusted declaration as lua/plugins/kanban.lua there. Press e for the example. Replace both fictional repositories with the author's sources.

With no root init.lua or explicit setup, Plug reads lua/plugins/init.lua first if present, then the other Lua files in filename order. Each file returns a list. A root init.lua controls discovery even when empty. Use require("plug").setup("plugins") there or add { import = "plugins" } to your existing setup list.

Run :Plug install and review the board, library and revisions before confirming. Open :Kanban or press your prefix then K. Edit your copy and run :Plug reload. Updates leave the file alone.

Keep runnable personal scripts in plugin/. See also  getting-started, distributions, checkhealth, resolution, reload"#,
        example: example!("examples/portable/lua/plugins/kanban.lua"),
    },
    Topic {
        name: "distributions",
        aliases: &["distribution", "install-distribution", "plug install-distribution"],
        summary: "Install a Git configuration and keep personal overrides",
        body: r#"For a fresh profile, replace the fictional source and run this in a terminal.

orbmux plug install-distribution alice/orbmux

For an offline walkthrough with local Git repositories, run orbmux plug distribution-guide. See :help sharing to copy just the board.

After review, Plug creates init.lua and a personal lua/plugins/ directory. With an existing profile, add { distribution = "alice/orbmux" } to your setup list and run :Plug install. Keep { import = "plugins" } to read your own declarations.

Fetch [y/N] asks permission to contact a new repository. Check the commits, scripts, selected windows and routing permissions. Press d for the diff, y to approve or n to cancel.

plug-lock.json pins each revision. Approvals stay local. Startup checks snapshots offline. Run orbmux plug health to identify missing snapshots. See :help distribution-recovery to reproduce exact commits.

Plug reads nested distributions first, siblings in order and personal settings last. The last plug.dashboard or plug.layout selects the home. Reader, composer, tabs, attachment and connections each use the last complete declaration. Placements merge by target and styles by field.

Use require("plug").reader("bundled") to restore the built-in reader. Passing false disables it. If a window disappears, fix references in plug.style and plug.connect before reloading. A failed reload keeps the previous authorized layout and its drafts.

Each plugin/NAME.lua runs separately with modules from its own lua/ directory. Use unique filenames. Keep each plug.attach or plug.connect script in the configuration that selects it. Local checkouts (dir) and watches (dev) belong in personal configuration.

See also  distribution-updates, portable, resolution, checkhealth, neovim"#,
        example: example!("docs/lua/plug.lua"),
    },
    Topic {
        name: "sharing",
        aliases: &["distribution-guide", "distribution-example", "plug distribution-guide"],
        summary: "Share a configuration or install only its board",
        body: r#"Press e for a complete board declaration. Replace the two fictional sources with trusted repositories. Copy the file to lua/plugins/kanban.lua. With an existing init.lua, include { import = "plugins" } in your setup list.

Run :Plug install and review the library and board. Use :Kanban or <prefix>K. Your copy remains yours if the distribution disappears.

For the full configuration, run orbmux plug distribution-guide in a shell. Export the example files with orbmux plug distribution-example init and orbmux plug distribution-example board. The demo subcommand prints an offline trial script for inspection.

See also  portable, distributions, resolution, explain, follow, distribution-recovery"#,
        example: example!("examples/distribution/lua/plugins/kanban.lua"),
    },
    Topic {
        name: "distribution-updates",
        aliases: &["distribution updates", "review updates", "Plug update"],
        summary: "Review upstream changes after personal overrides",
        body: r#":Plug check (C) previews tracking revisions. Approve contact with new sources before fetching. Compare dependencies, roles, removals and preserved overrides. Press d for code changes or use orbmux plug check --diff.

:Plug update (U) updates installed entries. For additions or removals, review :Plug sync (S). A plugin still declared elsewhere stays installed. Press n to cancel or y to confirm. Repeat the review if the profile or permissions changed.

:Plug update kanban (u) tracks the board's upstream independently. To return to the distribution's recommendation, review :Plug follow kanban (f). See :help follow.

After a shell update, run :Plug reload in each client when ready. If an interface fails, compare revisions with :Plug explain NAME. Fix the profile and reload, or review :Plug rollback.

See also  distributions, follow, distribution-recovery, explain, reload"#,
        example: example!("docs/lua/plug.lua"),
    },
    Topic {
        name: "follow",
        aliases: &["Plug follow", "independent updates", "tracking"],
        summary: "Choose between a plugin's upstream and a distribution recommendation",
        body: r#"Run :Plug explain kanban to compare the installed commit, tracking mode and distribution recommendation. Tab completes plugin names.

:Plug update kanban reviews the plugin's own upstream and required dependency changes. In :Plug, select the board and press u. Confirming records independent tracking even if the commits already match. Later general updates keep that choice across restarts.

:Plug follow kanban (f) reviews the current recommendation, which may be a downgrade. Without a recommendation it returns to the declared Git ref. Press d for the diff, n to cancel or y to confirm. The shell equivalent is orbmux plug follow kanban.

Pins, tags and fixed commits take precedence. Edit the declaration to track a branch. If the distribution removes the last declaration, add your own before confirming :Plug sync to keep the board.

See also  distribution-updates, explain, portable"#,
        example: example!("examples/portable/lua/plugins/kanban.lua"),
    },
    Topic {
        name: "distribution-recovery",
        aliases: &["distribution recovery", "Plug restore", "Plug rollback", "Plug clean", "restore", "rollback", "clean", "plug-lock.json"],
        summary: "Restore the current lock, review the previous lock or clean unused snapshots",
        body: r#":Plug restore (R) reproduces the exact commits and tracking choices in plug-lock.json. On another machine, copy your personal Lua files and matching lock, then run orbmux plug restore. Plug verifies distributions before plugins. Missing commits are fetched by ID.

:Plug rollback (b) reviews the previous local lock against your current declarations. Use :Plug log (L) to inspect recent changes. In a shell run orbmux plug rollback.

:Plug restore kanban and :Plug rollback kanban cover the board and its dependencies. Use the full command without a name if the distribution revisions differ or need local approval.

Review sources, commits and tracking choices. Press d for the diff, n to cancel or y to confirm. Each machine needs its own approvals. Revoked entries need fresh approval. Recovery leaves personal Lua, unsent drafts and stored preferences intact.

For conflicting declarations, compare the reported source and requested ref with the target lock. Fix the mismatch and review again. If a commit is unavailable or a snapshot has changed, recover the exact object or a verified copy. Plug never substitutes a branch tip. After a shell operation, run :Plug reload in each client when ready.

:Plug clean (X) reviews stale entries and unused managed snapshots. It keeps local directories and snapshots needed by the current lock, previous lock or open clients. Review again after the last client reloads or exits. The startup option orbmux --clean skips user Lua.

See also  distributions, follow, explain, checkhealth, reload"#,
        example: example!("docs/lua/plug.lua"),
    },
    Topic {
        name: "explain",
        aliases: &["plug explain", "setting origins"],
        summary: "Trace settings and compare the running plugin with disk",
        body: r#"Try :Plug explain kanban or select a plugin in :Plug and press e. Tab completes names. Scroll with j/k. Backspace returns to the selected row. Press q to close.

Disk shows the selected source, requested revision, lock and files. Read opts.show_preview and the indented file it replaces. Personal settings apply last. On demand means the plugin is still unloaded.

Tracking shows which revision a general update will propose. Use :help follow to change that choice.

If you see "requires API 2, client provides API 1", check the listed file and choose a compatible release or client. See :help resolution for competing sources and versions.

"Client differs from disk" can mean another client installed a new revision. Compare the commits and run :Plug reload when ready. If a reload failed, check :Plug health, repair the file and retry. Review changed sources with :Plug install.

Run orbmux plug explain kanban for disk only. Inspection reads the profile offline and skips runtime modules and option values."#,
        example: example!("examples/portable/lua/plugins/kanban.lua"),
    },
    Topic {
        name: "resolution",
        aliases: &["resolve", "source conflict", "version conflict", "api requirement"],
        summary: "Resolve plugin source and version conflicts",
        body: r#"Run orbmux plug health in a shell or :Plug health in a normal client. Compare both files, sources and revisions. Merge duplicate settings in your profile. To keep both repositories, give each a distinct name.

An unresolved conflict keeps the lock intact. A failed reload keeps the previous authorized setup. On restart Plug reads the current files. Run orbmux --clean to skip user Lua while you repair them.

Only your personal top-level declaration can settle a conflict between distributions. Use resolve = true with the chosen source. For competing versions or recommended commits, also choose one branch, tag or commit.

{ "team/kanban.orbmux", name = "kanban", resolve = true, tag = "v2", api = 1 }

This example uses a fictional source. If a plugin needs another source or fixed revision, give its dependency a distinct alias or edit the requirement. Review replacements with :Plug install. Private grants stay with the original source.

The optional api field takes a positive integer matching orb.api_version, currently 1. For a mismatch, choose a compatible plugin release or client. Press e for the LuaLS fields.

See also  portable, distributions, explain, checkhealth, orb.api_version, reload"#,
        example: example!("docs/lua/plug.lua"),
    },
    Topic {
        name: "authoring",
        aliases: &["plug guide", "plugin guide", "my-board"],
        summary: "Build and test a board offline",
        body: include_str!("../../../../../docs/plugin-authoring.md"),
        example: example!("docs/lua/plug.lua"),
    },
    Topic {
        name: "checkhealth",
        aliases: &["health", "plug health"],
        summary: "Check approvals, tools and command owners",
        body: "Run :checkhealth or :Plug health. Use j/k to scroll and q to return. The report lists tool availability, source approvals, registered commands and mappings. A deferred command waits for its first trigger. Browsing leaves it unloaded. Trace a setting with :Plug explain NAME or see :help explain.

Local approval required? Run :Plug install and review the exact directory. In a composer, Ctrl+O opens the command line. A missing directory needs its path repaired first. For an invalid factory, check the selected view and its orb.ui registration, then :Plug reload. Rename a duplicate command or remap the losing key.

In the playground only the selected local project and explicit dependencies participate. Use orbmux plug health in a shell for profile paths and declarations.

See also  authoring, resolution, distribution-recovery, reload, dev, neovim",
        example: WAITING,
    },
    Topic {
        name: "interfaces",
        aliases: &["plug.setup", "interface replacement", "interface setup"],
        summary: "Replace the dashboard, reader and composer",
        body: r#"Try this in an empty profile. From examples/ in the checkout, copy dashboard.orbmux, reading.orbmux and reply.orbmux into the config directory shown by :Plug health. Review every source before approving it.

1. Copy interfaces/dashboard.lua to init.lua. Run :Plug install and confirm the local dashboard. The reader and composer stay bundled.
2. Copy interfaces/plugin/route.lua to plugin/route.lua. Replace init.lua with interfaces/init.lua (press e). Run :Plug install again and inspect :Plug health.
3. Use j/k to preview, Enter to read and i to compose. Ctrl+G edits externally. Esc keeps the draft. Backspace in the reader returns to the list.

Use :Window pin in the reader, then prefix K to choose another thread. Prefix J focuses the book. :Window unpin lets it follow again.

See also  interface-start, dashboard, interface-reader, interface-composer, interface-policy, interface-fixture"#,
        example: example!("examples/interfaces/init.lua"),
    },
    Topic {
        name: "interface-start",
        aliases: &[],
        summary: "Start with one local dashboard",
        body: "Press e for the first init.lua. The directory is relative to the config directory. Review local sources on each profile. Future edits in an approved directory can run on reload. See :help dashboard for the source and :help interfaces for the complete setup.",
        example: example!("examples/interfaces/dashboard.lua"),
    },
    Topic {
        name: "interface-reader",
        aliases: &[],
        summary: "Preview a selection and read a thread",
        body: "The reading plugin provides a preview window and a reader. Press e for reading.orbmux/plugin/reading.lua. The host draws the transcript even at readable 0. To count accessible entries on a trusted thread, use :Plug reader reading and review the prompt. Revoke with :Plug unreader reading. See :help orb.ui.reader.",
        example: example!("examples/reading.orbmux/plugin/reading.lua"),
    },
    Topic {
        name: "interface-composer",
        aliases: &[],
        summary: "Use a shorter composer in narrow windows",
        body: "Press e for reply.orbmux/plugin/reply.lua. The layout receives the draft kind and available dimensions. Below 60 columns it keeps the Ctrl+G hint. Use :Drafts to recover a draft or D in that list to discard after confirmation. See :help orb.ui.composer.",
        example: example!("examples/reply.orbmux/plugin/reply.lua"),
    },
    Topic {
        name: "interface-policy",
        aliases: &[],
        summary: "Follow a selection and return from tmux",
        body: "Press e for plugin/route.lua. ThreadSelected updates the book preview. When you return from tmux with a waiting thread, OrbAttached selects the dashboard. Use :Tab resume to return to a suspended tab. See :help connections and :help attach.",
        example: example!("examples/interfaces/plugin/route.lua"),
    },
    Topic {
        name: "interface-fixture",
        aliases: &[],
        summary: "Test each replacement without a daemon",
        body: r#"Press e for the sample. From examples/ run
sample=interfaces/pane.json
orbmux plug test dashboard.orbmux --fixture "$sample" --dashboard home
orbmux plug test reading.orbmux --fixture "$sample" --reader live
orbmux plug test reply.orbmux --fixture "$sample" --composer draft

Expect devbox/main, then reader and composer reports. Add --width 120 to repeat at full width. See :help fixtures."#,
        example: example!("examples/interfaces/pane.json"),
    },
    Topic {
        name: "bindings",
        aliases: &["plug.style","view keys","status segments"],
        summary: "Inspect this view's keys and style",
        body: r#"Call require("plug").style once in init.lua. Press e for an example.

Use dashboard for a single home or windows = { work = { ... } } for a named layout window. Use reader or composer for appearance only. Keys refer to the plugin's original local mappings. Use b = "n" to run n with b and n = false to remove n. Only Normal mode receives buffer mappings.

Set highlights with tmux colors and attributes. Status segments combine text, { count = "working" } and the optional { formatter = true }. See :help statusline for counts.

Run :Plug reload to apply changes. :Plug health identifies conflicts. Esc closes this page."#,
        example: example!("examples/interface-style/init.lua"),
    },
    Topic {
        name: "neovim",
        aliases: &["completion", "luals", "lua_ls", "nvim", "lua-language-server"],
        summary: "LuaLS completion",
        body: r#"Save the installed definitions in a new directory outside the plugin. Run these there in your shell.

orbmux plug types orb > orb.lua
orbmux plug types plug > plug.lua

Add .luarc.json at your plugin project root. Use the absolute path to the directory holding both files.

{
  "runtime.version": "Lua 5.1",
  "workspace.library": [
    "/path/to/orbmux-types"
  ]
}

Open a Lua file in Neovim with LuaLS attached.
Type orb.ui. in insert mode.
Press Ctrl-X Ctrl-O for dashboard, reader, composer, statusline, thread_picker, tab_picker and picker.

Using nvim --clean? Start it in the project root with lua-language-server on PATH, then run this in Neovim.

:lua vim.lsp.start({ name = "lua_ls", cmd = { "lua-language-server" }, root_dir = vim.fn.getcwd() })

See also  lua, fixtures, reload"#,
        example: example!("docs/lua/orb.lua"),
    },
    Topic {
        name: "fixtures",
        aliases: &["fixture", "test", "plug test", "orbmux plug test"],
        summary: "Test without a daemon",
        body: r#"Run these in a shell from the Orbmux checkout.

orbmux plug test examples/finder.orbmux \
  --fixture examples/fixtures/pane.json \
  --command Find

The literal query v1.2 returns devbox/review. Try --query build to override it.

orbmux plug test examples/statusline.orbmux \
  --fixture examples/fixtures/pane.json \
  --statusline --width 16

Expect W2 ?1. Omit --width for 2 working · 1 waiting at the fixture's width of 50.

Pass one plugin directory or .lua file. Choose --dashboard NAME, --reader NAME, --composer NAME, --command NAME, --key '<prefix>T' or --statusline. The JSON fixture supplies threads, query, width and height. Each thread needs execution_host and thread_id.

Use --query to test a picker or a live view with filter = true. Set "previews": true in the fixture to pass synthetic last_user_message and last_agent_message strings on online rows.

For orb.ui.tab_picker supply "tabs": [{"id":"tab-2","name":"review","windows":2}]. For a static orb.ui.picker, use {}. Each result's address holds the tab ID or custom ID.

Success prints JSON and leaves proposed actions unapplied. Try on_select in the playground. Use synthetic data.

--reader checks the layout with an empty 80 × 24 view of fixture/thread. It skips event replay and grants, even with previews enabled. Success prints only {"kind":"reader"}. Reader errors hide callback output.

--composer checks new, prompt, reply and answer layouts with the fixture dimensions (default 80 × 24). It skips events, previews and grants. Success prints only {"kind":"composer"}.

See also  playground, bundled-reader, bundled-composer, literal-search, orb.team.preview, reload"#,
        example: example!("examples/fixtures/pane.json"),
    },
    Topic {
        name: "playground",
        aliases: &["plug playground", "orbmux plug playground", "plug new", "orbmux plug new", "scenarios"],
        summary: "Try a local plugin with synthetic threads",
        body: r#"To start a new plugin with synthetic threads, run these shell commands in an existing directory.

orbmux plug new my-board
cd my-board
orbmux plug test . --fixture fixture.json --command MyBoard
orbmux plug playground . --fixture fixture.json --command MyBoard

Use j/k to select a thread. Edit the heading in lua/my_board/init.lua and save to see the change. The generated README explains how to use setup.lua with live threads.

To try Kanban instead, run this from an Orbmux checkout.

orbmux plug playground examples/kanban.orbmux --command Kanban

Use h/l for groups, j/k for cards, Enter to read and i to compose. Ctrl+G simulates a successful external edit and Ctrl+F simulates a failure. No live editor, provider, profile or daemon is used. Saves reload the local plugin.

Pass --fixture FILE for your own synthetic data. Omit the selector to choose an entry point. Ctrl+R resets the session and Ctrl+C exits anywhere.

On a parked card, run :Play agent start, :Play agent question, :Play host disconnect, :Play host reconnect and :Play agent finish. :Play reset cancels any remaining steps and restores the fixture. These commands exist only in the playground.

To replay the example in CI, run this from a checkout. Omit --headless to watch the steps in the terminal.

orbmux plug playground examples/kanban.orbmux \
  --command Kanban --fixture examples/playground/two-hosts.json \
  --scenario examples/playground/question.lua --headless

See also  fixtures, dev, orb.lifecycle"#,
        example: example!("examples/kanban.orbmux/plugin/kanban.lua"),
    },
    Topic {
        name: "Inspect",
        aliases: &["source jump", "inspect mapping"],
        summary: "Find the handler for the focused window and open its source",
        body: r#"Open :Inspect in the window you want to debug. The header identifies the tab, window, dimensions, owner and buffer. Use j/k to select a mapping, view factory, event handler or command. Esc or q closes the inspector.

Enter opens the line that registered the selected callback. Orbmux checks the loaded source, approval and active instance again first. A changed file or stale registration leaves this window in place. Reload the plugin and reopen :Inspect. Use a local checkout to edit a bundled or managed plugin. The playground displays locations without opening an editor.

Press e and save this example as plugin/diagnostics.lua in your config directory. Run :Plug reload, :Trace and :Inspect. The first mapping is j. Press Enter to open orb.keymap.set in the configured editor. Return to Orbmux and press Esc. Press j twice, then run :Messages level=warn.

See also  Messages, bindings, dev, reload"#,
        example: TRACE,
    },
    Topic {
        name: "Messages",
        aliases: &["orb.log", "logs", "Trace"],
        summary: "Filter plugin logs and failures",
        body: r#"Run :Messages to see this client's newest entries first. Use j/k to move and Esc to return. Reopen to refresh. Reloading a plugin keeps the history. Exiting the client clears it.

Press e and save the example as plugin/diagnostics.lua in your config directory. Run :Plug reload and :Trace. Press j twice, then x. Try these filters.

:Messages plugin=diagnostics.lua
:Messages level=warn source=diagnostics.lua
:Messages source=reload

The second command finds "No more rows". Combine filters in any order. Match plugin names and levels exactly. Use a case-sensitive fragment for source. Quote a value containing spaces. For a checkout, use the name in :Plug.

Orbmux keeps up to 128 entries, with up to 32 per owner. Each orb.log call takes one public string of up to 64 KiB. Orbmux removes control characters and keeps the first 512 characters. Never log credentials, prompts or raw callback arguments.

Private draft and transcript callbacks cannot publish log text. After a Lua instance receives an excerpt, a nonempty search or a nonempty editable line, its later logs also stay private. Failures still leave a short host message. For callback details, use :Plug health.

See also  Inspect, orb.log.debug, orb.log.info, orb.log.warn, orb.log.error, reload"#,
        example: TRACE,
    },
    Topic {
        name: "orb.log.debug",
        aliases: &[],
        summary: "Trace a mapping",
        body: r#"orb.log.debug("Selected Build")

Use a public label to explain which branch ran. In :Trace, press j to move to Build, then run :Messages level=debug. The source points to the log call. Use :Inspect to find where the key was registered.

See also  Messages, orb.keymap.set"#,
        example: TRACE,
    },
    Topic {
        name: "orb.log.info",
        aliases: &[],
        summary: "Record a milestone",
        body: r#"orb.log.info("Board opened")

Log a public event once in the command that opens the view. A renderer can run again on resize and repeat the same log. Open :Messages level=info to see the event alongside reloads.

See also  Messages, orb.command"#,
        example: TRACE,
    },
    Topic {
        name: "orb.log.warn",
        aliases: &[],
        summary: "Explain a recoverable condition",
        body: r#"orb.log.warn("No more rows")

In :Trace, press j twice. The second press keeps the selection on Build and records a warning. Run :Messages level=warn to read it.

See also  Messages, regions"#,
        example: TRACE,
    },
    Topic {
        name: "orb.log.error",
        aliases: &[],
        summary: "Report an error and keep running",
        body: r#"orb.log.error("Sample error")

In :Trace, press x and run :Messages level=error. This log call returns normally. Lua's error() aborts the callback and Orbmux records failure metadata.

See also  Messages, reload"#,
        example: TRACE,
    },
    Topic {
        name: "reload",
        aliases: &["plug", "plug reload", "errors", "debug"],
        summary: "Reload and debug",
        body: "Run :Plug reload NAME after editing an approved local directory. Use the alias or directory name shown by :Plug. Loaded dependents reload together. Unrelated plugins keep their state and deferred plugins stay on demand.

Open views registered with orb.view.define rebuild in place. Close a direct orb.view.open view with q before reloading its owner. See :help orb.view.define to migrate it.

Run :Plug reload to refresh the whole client after editing a personal script or configuration. Review changed sources with :Plug install. Use :Plug health in the same client for the plugin, callback, relative file, line and message.

A broken reload can keep the previous version running unless it had excerpt access. Each client remembers up to 32 callback failures. Repeated errors share a count. Replacing a plugin clears its old errors.

For recovery, start orbmux --clean. Fix the file, then open a normal client to load user Lua.

See also  dev, orb.lifecycle, getting-started, fixtures",
        example: WAITING,
    },
    Topic {
        name: "dev",
        aliases: &["plug dev", "watch", "development", "reload on save"],
        summary: "Watch a local plugin",
        body: r#"Run :Plug dev NAME to watch an approved local directory in this client. Use the name shown by :Plug. Any editor works. Plug groups rapid edits, creates, deletes and renames in plugin/*.lua and modules under lua/ into one named reload.

Press e for the Columns example. Save it as ~/src/columns.orbmux/plugin/columns.lua and add this entry to your plug.setup list in init.lua.

{ dir = "~/src/columns.orbmux", name = "columns" },

1. Run :Plug install and review the directory. Open :Columns and press l then x to fold Build. Run :Tab new review, open :Columns and press x to fold Plan.
2. Run :Plug dev columns and look for Watching · columns. Change Columns v1 to Columns v2 and save. Check the heading and folded Plan. Use :Tab prev to see the same heading and folded Build.
3. Add a line containing only local = at the top and save. The old board still works. Check :Plug health for watch status, file and line. Remove the bad line and save to retry.
4. Run :Plug dev columns off to stop. Use :Plug reload columns for a manual retry.

Watching defaults to off. Add dev = true to a local dir entry to start watching on launch after approval. Commands override the setting until this client exits, even across :Plug reload. Other clients keep their own choices.

Uncommitted edits can run on save. Saving never fetches code, approves sources or starts agents. Disabling the plugin, revoking approval or changing the directory target stops the watch. If the directory is unavailable, check :Plug health and restore the intended path. Review changes with :Plug install before starting the watch again.

See also  reload, orb.lifecycle, orb.view.define, orb.dev.expose"#,
        example: COLUMNS,
    },
    Topic {
        name: "orb.lifecycle",
        aliases: &["lifecycle", "on_load", "on_save", "on_restore", "on_unload", "columns"],
        summary: "Carry Lua state through named reload",
        body: r#"Register orb.lifecycle(hooks) once per instance during loading or setup. Every hook is optional. On first load, on_load() runs after setup.

During :Plug reload NAME the old on_save() returns a plain table with a positive integer version or nil for a clean start. Keep save read-only. The replacement runs on_load(), then on_restore(old) if a snapshot exists, before rebuilding views. After the switch, on_unload() cleans up the old instance once.

Use the orb.emit limits of 256 values, depth 8 and 16 KiB including keys. Skip handles and private data. Protected instances cannot transfer state. A full :Plug reload resets Lua state.

Press e for the board. Install its directory as a local plugin named columns. Open :Columns, press l then x and run :Plug reload columns. Build stays collapsed. Change the restore assertion to old.version == 2 and reload. The old board still works. Check :Plug health, restore == 1 and retry.

See also  orb.view.id, orb.view.define, orb.storage, orb.emit, reload, dev"#,
        example: COLUMNS,
    },
    Topic {
        name: "orb.storage.workspace.get",
        aliases: &["orb.storage.workspace", "Plug storage", "Plug unstorage", "shared storage"],
        summary: "Review a shared workspace and open a pinned view",
        body: r#"Run orbmux plug storage-id NAME in the client profile. Ask the daemon owner for a separate plugin-data.read grant tied to this ID, a named workspace and a namespace. To edit, include plugin-data.write. An extra checkout needs its own grant and --share.

:Plug storage NAME VIEW PROFILE
:Plug storage cards.lua board board.json

PROFILE is a direct profile file. Relative paths start in the Orbmux config directory. Its id comes from plugin_data.daemon_id. Keep grant_file private (0600 or 0400). No implicit mesh route or operator token is used.

Review the sources, daemon, workspace, namespace, permissions and expiry. Scroll with j/k. Press y to accept, r for read-only access or Esc to decline. Close with q or :Plug unstorage.

Read with get in a named region view factory or mapping. Use set and delete in a mapping with the revision you displayed. The board follows changes automatically. Use j/k to move, f to filter open cards, x to toggle and d to reset. Press r for an extra read. A new review replaces the old view. Revoking read discards the view and its Lua state.

See also  orb.storage.workspace.watch, orb.storage.daemon, orb.storage.get"#,
        example: SHARED,
    },
    Topic {
        name: "orb.storage.daemon.get",
        aliases: &["orb.storage.daemon"],
        summary: "Share a namespace across workspaces on one daemon",
        body: r#"Run orbmux plug storage-id NAME and request an independent --scope daemon grant. A workspace grant cannot open a daemon-wide namespace.

:Plug storage cards.lua calendar calendar.json

The calendar watches one key. Toggle with x and reset with d. Other authorized calendars update automatically. The view stays pinned when focus moves. Each review starts an isolated Lua instance. Plain plugin commands, live debugging, local preferences and other views have no access to this instance.

To remove write permission use orbmux integration read-only GRANT. To end access use orbmux integration revoke GRANT on the granting daemon. Close just this view with q.

See also  orb.storage.daemon.watch, orb.storage.workspace, orb.storage.get"#,
        example: SHARED,
    },
    Topic {
        name: "storage-queue",
        aliases: &["plug storage-queue", "offline storage", "pending edits"],
        summary: "Keep shared plugin edits during a disconnect",
        body: r#"Open a reviewed board online first. With a receipt-capable daemon, get and watch cache confirmed values, deletions and missing keys. During a network outage, edit only cached keys with unexpired write access.

The view shows offline, pending and blocked counts. Check meta.offline, meta.pending, meta.blocked and meta.revision. A pending result keeps the last confirmed revision. Close with q and reopen the same profile to continue. Only a read/write review permits delivery.

Run these in a shell from the client profile.

orbmux plug storage-queue list
orbmux plug storage-queue review ID PROFILE
orbmux plug storage-queue resolve ID PROFILE REVIEW CHOICE
orbmux plug storage-queue release ID NAME PROFILE
orbmux plug storage-queue discard ID

List hides keys and values. With the original live profile, review shows the base, all pending edits, the daemon value and a review token. It works without the plugin. Use the returned id and review fields for ID and REVIEW.

Choose remote to retire the sequence, local to keep its final edit, delete to remove the key or merge to read a JSON value from stdin. Resolve needs write access. Review again if the record changes. Release can restore access to a conflict for fresh review. Discard removes all local edits for that ID and cannot undo a daemon commit.

See also  Plug storage, orb.storage.workspace.on_conflict, orb.storage.daemon.on_conflict"#,
        example: SHARED,
    },
    Topic {
        name: "orb.storage.workspace.conflict_policy",
        aliases: &["conflict policy"],
        summary: "Choose how to handle competing workspace edits",
        body: r#"orb.storage.workspace.conflict_policy("manual", "sensitive")

Register at load, in setup or in the view factory. Omit the key to set the namespace default. An explicit key wins. Manual review is the default. Use local for one conditional write of the last pending edit, remote to retire the sequence or custom to invoke on_conflict. Returns true or nil and an error.

See also  storage-queue, orb.storage.workspace.on_conflict"#,
        example: MERGE,
    },
    Topic {
        name: "orb.storage.daemon.conflict_policy",
        aliases: &[],
        summary: "Choose how to handle competing daemon-wide edits",
        body: r#"orb.storage.daemon.conflict_policy("remote", "last_seen")

In the view factory choose manual, local, remote or custom. Omit the key to set the namespace default. An explicit key wins. Returns true or nil and an error. Decisions apply only to queued conflicts under a reviewed read/write grant.

See also  storage-queue, orb.storage.daemon.on_conflict"#,
        example: MERGE,
    },
    Topic {
        name: "orb.storage.workspace.on_conflict",
        aliases: &["conflicts"],
        summary: "Merge offline workspace edits on the client",
        body: r#"orb.storage.workspace.on_conflict(function(c)
  if c.remote_deleted then return nil end
  if c.local_value == c.base then return c.remote_value end
end)

Register a pure Lua function without captures. It selects custom for this namespace. Inspect key, pending, base, local_value, remote_value, base_revision, remote_revision, base_deleted, local_deleted and remote_deleted. Inputs are read-only. Return one plain value, orb.storage.workspace.DELETE for deletion or nil for manual review.

The client runs the function in isolation with 16 MiB and 100 ms. Errors, invalid results and timeouts preserve both versions. Open the example to compare the merged and manual counters.

See also  storage-queue, orb.storage.workspace.conflict_policy"#,
        example: MERGE,
    },
    Topic {
        name: "orb.storage.daemon.on_conflict",
        aliases: &[],
        summary: "Merge daemon-wide edits on the client",
        body: r#"orb.storage.daemon.on_conflict(function(c)
  if c.local_deleted and c.remote_deleted then
    return orb.storage.daemon.DELETE
  end
  return nil
end)

Registration selects custom for the namespace. The client runs a pure function without captures against read-only copies of the confirmed base, final local edit and current daemon record. Return one value or the deletion sentinel. Nil, errors or timeouts preserve both versions for review. The example uses the totals view for this scope.

See also  storage-queue, orb.storage.daemon.conflict_policy, orb.storage.workspace.on_conflict"#,
        example: MERGE,
    },
    Topic {
        name: "orb.storage.workspace.watch",
        aliases: &[],
        summary: "Follow a workspace key without resetting the view",
        body: r#"local done, info
local stop, err = orb.storage.workspace.watch("reviewed", function(value, meta)
  done, info = value, meta
end)

Register in a reviewed view factory or local mapping. The first snapshot and newer revisions redraw this view. The callback gets nil for missing and deleted keys. Read meta.status and meta.revision. Bursts can coalesce.

During drawing, get reads the cache. Expect loading before the first result and meta.stale while recovering a gap. Keep stable region IDs and store filters in the factory.

A view supports eight watches. Check err if stop is nil. Call stop() to cancel early. Closing or replacing the view, reloading the owner or losing read permission stops all its watches.

See also  Plug storage, orb.storage.workspace.get, orb.storage.daemon.watch"#,
        example: SHARED,
    },
    Topic {
        name: "orb.storage.daemon.watch",
        aliases: &[],
        summary: "Follow a key across workspaces on one daemon",
        body: r#"local show, revision
local stop, err = orb.storage.daemon.watch("weekends", function(value, meta)
  show, revision = value, meta.revision
end)

Use a separate daemon-wide grant with :Plug storage cards.lua calendar PROFILE. Register in the factory or a view-local mapping. The initial result arrives asynchronously. Check err if stop is nil. Call stop() to cancel early.

Both shared handles deliver read-only callbacks. Use cached reads or update local state. A watch cannot write, start another watch or request an agent action. The host stops a callback that fails or times out.

See also  Plug storage, orb.storage.daemon.get, orb.storage.workspace.watch"#,
        example: SHARED,
    },
    Topic {
        name: "orb.storage.workspace.set",
        aliases: &[],
        summary: "Save a value in the reviewed workspace",
        body: r#"local result = orb.storage.workspace.set(key, value, meta.revision)

Call from a view-local mapping with read/write access. Only committed confirms a daemon save. A pending result confirms the local queue entry. See :help storage-queue. On conflict, refresh and review the current value. Check result.error on rejection. Omitting the revision uses the last observed version or zero for an unseen key.

See also  orb.storage.workspace.get, orb.storage.workspace.delete"#,
        example: SHARED,
    },
    Topic {
        name: "orb.storage.workspace.delete",
        aliases: &[],
        summary: "Reset a key in the reviewed workspace",
        body: r#"local result = orb.storage.workspace.delete(key, meta.revision)

Call from a view-local mapping with read/write access. A confirmed deletion advances the revision. An offline deletion stays pending at the previous revision. A stale writer receives conflict. Deleting a record leaves access grants in place.

Inside on_conflict return orb.storage.workspace.DELETE to request deletion.

See also  orb.storage.workspace.get, orb.storage.workspace.set, orb.storage.workspace.on_conflict"#,
        example: SHARED,
    },
    Topic {
        name: "orb.storage.daemon.set",
        aliases: &[],
        summary: "Save a value in the reviewed daemon-wide namespace",
        body: r#"local result = orb.storage.daemon.set(key, value, meta.revision)

Call from a view-local mapping with read/write access. Only committed confirms a daemon save. A pending result confirms the local queue entry. See :help storage-queue. On conflict, refresh and review the current value. Check result.error on rejection. Omitting the revision uses the last observed version or zero for an unseen key.

See also  orb.storage.daemon.get, orb.storage.daemon.delete"#,
        example: SHARED,
    },
    Topic {
        name: "orb.storage.daemon.delete",
        aliases: &[],
        summary: "Reset a key in the reviewed daemon-wide namespace",
        body: r#"local result = orb.storage.daemon.delete(key, meta.revision)

Call from a view-local mapping with read/write access. A confirmed deletion advances the revision. An offline deletion stays pending at the previous revision. A stale writer receives conflict. Deleting a record leaves access grants in place.

Inside on_conflict return orb.storage.daemon.DELETE to request deletion.

See also  orb.storage.daemon.get, orb.storage.daemon.set, orb.storage.daemon.on_conflict"#,
        example: SHARED,
    },
    Topic {
        name: "orb.storage.get",
        aliases: &["orb.storage", "storage", "preferences", "local data"],
        summary: "Read a local plugin preference",
        body: r#"local value, meta = orb.storage.get("details")

Check meta.fresh and meta.status before editing. A present value can be false. A missing key has revision 0. A deleted key retains its revision. For unavailable data, check meta.error and retry after correcting the problem.

During drawing, get reads the cached snapshot. At 200 ms old it returns fresh = false. Sources that need approval return unavailable until the worker checks again. Use a command or mapping to refresh, or watch the key to follow changes.

The approved source owns its local settings. Clients in one profile share them across restarts. A new checkout with the same name starts separately. Each playground gets temporary settings. Ctrl+R resets them.

Press e for the Preferences example. With the plugin installed, open :Preferences and press t. Restart the client and reopen :Preferences to check the saved value.

See also  orb.storage.set, orb.storage.delete, orb.storage.watch, orb.storage.workspace, orb.lifecycle"#,
        example: PREFERENCES,
    },
    Topic {
        name: "orb.storage.set",
        aliases: &["save preference"],
        summary: "Save a value at an expected revision",
        body: r#"local result = orb.storage.set("details", false, meta.revision)

Use the revision read by orb.storage.get or a watch. Omitting it uses the last revision observed for this key by the instance. An unseen write can only create a new key. Check result.status. A committed write is durable. On conflict, refresh and review the winning value. On rejected, check result.error. If durability is uncertain, refresh in a new command before retrying.

Use 1 to 128 UTF-8 bytes per key without control characters. Store plain booleans, finite numbers, UTF-8 strings, dense arrays and string-keyed objects. Each value may use 16 KiB of JSON, 256 values and depth 8. The store holds up to 256 keys including deletions and 1 MiB per source.

Use up to eight write attempts per command, mapping or event handler. Keep drafts and private text out of storage. Reading protected data blocks future writes from the instance.

See also  orb.storage.get, orb.storage.delete, orb.storage.watch"#,
        example: PREFERENCES,
    },
    Topic {
        name: "orb.storage.delete",
        aliases: &["delete preference"],
        summary: "Clear a preference and retain its revision",
        body: r#"local result = orb.storage.delete("details", meta.revision)

Pass the revision you displayed. Omitting it uses the same revision rules as orb.storage.set. Each committed set or delete advances that key by one. The next get after deletion returns nil and status deleted. Reuse its revision when saving a new value.

In :Preferences press d to restore the default. Restart the client to see that the deletion survives.

See also  orb.storage.get, orb.storage.set, orb.storage.watch"#,
        example: PREFERENCES,
    },
    Topic {
        name: "orb.storage.watch",
        aliases: &["observe preference"],
        summary: "Follow a local key in another client",
        body: r#"local details, snapshot
local stop, reason = orb.storage.watch("details", function(value, meta)
  details, snapshot = value, meta
end)

Check for nil and an error before calling stop(). A watch receives the initial snapshot and ordered changes asynchronously. Bursts may coalesce. Update cached display state in the callback. Writes from watch callbacks are blocked.

Register during load, in a view factory or in an action. Factory and view-local watches stop when the view closes. Each plugin can hold 32 watches. Orbmux checks for changes from other clients about every 200 ms. Calling stop() again is safe. Closing or replacing the owner retires the watch. A failing callback stops its watch. Check :Messages for errors.

Open :Preferences in two clients and press t in one. Press s in the other to stop following changes, then r for a manual refresh.

See also  orb.storage.get, orb.storage.set, orb.storage.delete"#,
        example: PREFERENCES,
    },
    Topic {
        name: "orb.view.id",
        aliases: &["view identity"],
        summary: "Keep separate state for each view",
        body: r#"Inside a named view or dashboard factory, call local key = orb.view.id(). Use this opaque string as a table key and capture the entry in the view's callbacks.

Two windows or tabs can show the same buffer with different IDs. Each open view keeps its ID during :Plug reload NAME. Do not rely on it after closing, a full reload or a restart.

Press e to see how :Columns restores each board's collapsed columns. Orbmux already tracks the selected region in each window.

See also  orb.lifecycle, orb.view.define, regions"#,
        example: COLUMNS,
    },
    Topic {
        name: "console",
        aliases: &["lua console", "Lua reset", "orb.context", "orb.context.windows", "orb.context.threads"],
        summary: "Run :lua or edit a :Lua scratch buffer",
        body: "Try :lua =orb.api_version for a result or :lua print('hello') for a chunk. Press Esc or q to return.

:Lua opens the scratch buffer. Type i to insert. Paste stays literal. Press Esc then Enter for the current line, or select with v and press Enter. Press q in Normal mode to return to the same window and draft.

Ctrl+P and Ctrl+N browse runs. PgUp and PgDn scroll output. :Lua reset clears globals and history and keeps your text. Press e here to see a sample. In a new buffer, paste it, then use gg0vG$ and Enter.

The commands are case-sensitive. Both take priority over plugins. Check :Plug health for conflicts.

Scratch code can call orb.context.windows() and orb.context.threads(). They return copies of visible window metadata and up to 256 public thread summaries. The playground uses synthetic data. No private text, plugin handles, require, storage, navigation, process access or submissions.

Limits per run are 100 ms and 4 KiB or 64 lines of output. The Lua heap holds 16 MiB. Exhaustion resets globals. The buffer holds 16 KiB. Only the last 32 runs stay in client memory. Console input and results never enter :Messages.

Use :Lua NAME to attach to an eligible plugin that calls orb.dev.expose. Live edits affect the running plugin. See :help orb.dev.expose.

See also  lua, Inspect, Messages, orb.dev.expose",
        example: example!("examples/console/context.lua"),
    },
    Topic {
        name: "orb.dev.expose",
        aliases: &["orb.dev", "expose", "live console", "Lua NAME", "debugging", "Counter"],
        summary: "Edit live plugin state with :Lua NAME",
        body: r#"Call orb.dev.expose({ state = state, bump = bump, render = render }) once during loading or setup. Expose only public tables and functions. The names become available directly in the attached console.

Press e for the Counter example. From the checkout, run this in a shell.

orbmux plug playground examples/debug.orbmux --command Counter

1. Run :Lua debug and check the plugin name and instance number in the heading.
2. Type i then state.count=40. Press Esc and Enter to run the line.
3. Run :lua =bump(2) and :lua =render() to see Counter 42.
4. Press q to return to the board. Press j for Counter 43. Run :Plug reload debug to start this counter at zero again.

In a regular client, approve the local directory and run :Plug dev NAME first. Use the name from :Plug. You can omit the .orbmux suffix if the shorter name has one match. Plain :Lua opens the isolated scratch buffer. Closing the console keeps live edits. While attached, :Lua reset clears history and keeps live state.

Export 1 to 32 names. Use plain data tables and Lua functions. Edit table fields and call functions by name. Use local for temporary values within one chunk. A function can change state even if it later fails.

Calls cannot navigate, submit, change permissions or write logs. A private read, revocation, reload or stop invalidates the attachment and its history. After :Plug dev NAME off retires a debugged instance, run :Plug reload to load fresh code. Attach explicitly to continue.

See also  console, dev, reload, playground"#,
        example: example!("examples/debug.orbmux/plugin/debug.lua"),
    },
    Topic {
        name: "lua",
        aliases: &["sandbox", "restricted lua", "library", "require", "limits"],
        summary: "Restricted Lua 5.1",
        body: "Each plugin has its own Lua state, a 16 MiB memory limit and a 100 ms execution budget.

Available globals include _G, _VERSION, assert, error, ipairs, next, pairs, select, tonumber, tostring, type, unpack, math, table and string.

The string library omits string.dump, string.find, string.gfind, string.gmatch, string.gsub and string.match. Use string.sub for literal search.

string.rep accepts 0 to 1048576 repeats. Explicit positions in table.insert must be between 1 and #t + 1. File, process, network and debug APIs, protected calls, coroutines and native modules are unavailable.

require reads Lua source under lua/ in the plugin or a declared dependency. Review code before loading it.

Try :lua =orb.api_version or open :Lua for a scratch buffer. See :help console for its narrower API.

See also  console, literal-search, fixtures",
        example: FINDER,
    },
    Topic {
        name: "literal-search",
        aliases: &["literal search", "literal", "string.find", "string.sub", "finder", "find"],
        summary: "Find literal text",
        body: "The restricted library omits string.find even with the plain flag. Use string.sub to compare slices. The finder loops over byte positions and folds ASCII case with lower().

for i = 1, #text - #query + 1 do
  if text:sub(i, i + #query - 1) == query then
    return true
  end
end

Try the v1.2 query in the sample fixture.

See also  orb.ui.thread_picker, lua, fixtures",
        example: FINDER,
    },
    Topic {
        name: "orb.ui.statusline",
        aliases: &["statusline", "status line", "formatter", "counts", "OrbStatusCounts"],
        summary: "Live status counts",
        body: "orb.ui.statusline(formatter)

Register function(counts, width) at load time. Return one string. counts.working and counts.waiting_for_you include visible online threads in this pane's workspace. Every status has a count, including zero.

Width is measured in terminal cells. Orbmux clips the text to fit. Changes to counts or width trigger another call. The first loaded formatter wins.

See also  threads, fixtures, reload",
        example: STATUS,
    },
    Topic {
        name: "orb.ui.thread_picker",
        aliases: &["thread_picker", "OrbThreadPicker", "OrbPickerRow", "items"],
        summary: "Search and preview",
        body: "orb.ui.thread_picker({
  title = \"Find threads\",
  items = function(threads, query)
    return {}
  end,
})

From a command or mapping, supply a title and an items(threads, query) function. The prompt and initial query are optional. Items refresh as the text or visible threads change.

Return an array of OrbPickerRow tables. Each needs a label and a unique one-based index into the original threads array. Keep indices when sorting. Optional highlights are one-based Unicode code point positions. preview holds up to 32 lines.

See also  orb.ui.tab_picker, orb.ui.picker, literal-search, threads, fixtures",
        example: FINDER,
    },
    Topic {
        name: "orb.ui.tab_picker",
        aliases: &["tab_picker", "OrbTabPicker", "OrbPickerTab"],
        summary: "Search open tabs",
        body: r#"orb.ui.tab_picker({
  title = "Tabs",
  items = function(tabs, query)
    local rows = {}
    for i, t in ipairs(tabs) do
      if t.name:sub(1, #query) == query then
        rows[#rows + 1] = { index = i, label = t.name }
      end
    end
    return rows
  end,
})

Call from a command or mapping. Each client tab has an id, name, active flag and windows count. workspace_name and session_name are empty when the focused session has no match in the invoking pane's visible threads.

Keep each original index when sorting. Enter switches to the selected tab by ID and restores its layout. Esc cancels.

See also  orb.ui.thread_picker, orb.ui.picker, fixtures"#,
        example: example!("docs/lua/orb.lua"),
    },
    Topic {
        name: "orb.ui.picker",
        aliases: &["picker", "OrbPicker", "OrbPickerChoice", "OrbPickerEntry", "OrbPickerOptions", "on_select"],
        summary: "Choose a plugin action",
        body: r#"orb.ui.picker({
  title = "Thread status",
  items = function(threads, query)
    return { { id = "working", label = "Working" } }
  end,
  on_select = function(id)
    orb.ui.threads({
      title = id,
      filter = function(t) return t.status == id end,
    })
  end,
})

Return up to 4096 rows even with no visible threads. Each needs a label and a unique stable id, a nonblank string of up to 256 bytes without controls. Optional prompt, query, highlights and preview work as in orb.ui.thread_picker.

Enter closes the picker and calls on_select(id) once for the current choice. The callback can open another picker or view. Esc and Ctrl-C cancel without calling it.

See also  orb.ui.thread_picker, orb.ui.tab_picker, fixtures"#,
        example: example!("docs/lua/orb.lua"),
    },
    Topic {
        name: "orb.ui.threads",
        aliases: &["panel", "filter", "OrbThreadPanel", "waiting"],
        summary: "Filter visible threads",
        body: "orb.ui.threads({
  title = \"Online\",
  filter = function(t) return t.online end,
})

Open a panel from a command or mapping. Set title to a string. Return true from filter(thread) to include that visible thread. Check thread.online to omit offline rows.

The client owns selection and navigation. Enter opens a reader and Backspace returns to the panel.

See also  threads, orb.ui.thread_picker",
        example: WAITING,
    },
    Topic {
        name: "threads",
        aliases: &["OrbThread", "OrbStatus", "OrbPickerThread", "summary", "statuses"],
        summary: "Fields and statuses",
        body: "Identify a thread with execution_host and thread_id together. Other fields are thread_name, session_host, session_id, session_name, online, status and the optional provider and pending_request (question or approval).

Thread pickers, custom pickers and live views receive workspace_name and can receive optional excerpts. See :help previews. Drafts stay private.

For generated or unverified titles, thread_name is Thread followed by up to eight ID characters. Labels can repeat. Use park --name or rename the thread to a new title to share that name with plugins.

OrbStatus values
parked, working, waiting_for_you, turn_finished, failed, interrupted, ready_for_review, done

See also  orb.ui.statusline, orb.on",
        example: FINDER,
    },
    Topic {
        name: "orb.command",
        aliases: &["command", "commands", "OrbDescription"],
        summary: "Register a command",
        body: "orb.command(name, callback, options)

Register during loading or setup. Start the name with an ASCII letter and use letters, digits or underscores. Commands, Drafts, DraftDiscard, help, NextWaiting, Plug, Tab, ThreadNew and Window are reserved.

Pass a function with no arguments. Set options.desc to make it searchable in :Commands. Run the example with :Waiting.

See also  orb.keymap.set, orb.ui.threads",
        example: WAITING,
    },
    Topic {
        name: "orb.keymap.set",
        aliases: &["keymap", "mapping", "prefix", "shortcut", "OrbBufferCallback"],
        summary: "Map a prefix or buffer key",
        body: "orb.keymap.set(lhs, rhs, options)

Use <prefix> followed by one key, such as <prefix>R. The target can be a function or a command like <cmd>NextReview<cr>. Set options.desc for a description.

The prefix follows tmux settings. Built-in keys take priority. Inspect active shortcuts in :Commands and conflicts in :Plug health.

For a local Normal key, pass a single character, a function and { buffer = notes } before orb.view.open(notes). In an editable buffer the callback receives the current line and one-based row and grapheme column. Return a replacement string for one undoable edit or nil to leave the text alone. See :help scratch.

In a selectable read-only view return a region ID to move. See :help regions.",
        example: example!("examples/review.orbmux/plugin/review.lua"),
    },
    Topic {
        name: "orb.buf.get_or_create",
        aliases: &["scratch", "buffers", "orb.buf", "OrbBuffer", "OrbBufferOptions"],
        summary: "Edit a named scratchpad",
        body: "orb.buf.get_or_create(name, options)

Save the example as plugin/scratch.lua in your config directory. Run :Plug reload and :Scratch. Press i to type, Esc to return to Normal, t to toggle a task and u to undo. Press q to close the view.

Declare the buffer inside a command, prefix callback or view factory. Set text to seed a new document. Set editable to false for a read-only view. Attach local keys before calling orb.view.open or returning the handle from a factory.

Text and undo history stay in this client until discard or exit. Run :Scratch in another pane for a second cursor. See :help orb.view.open for recovery and :help board for a read-only example.",
        example: SCRATCH,
    },
    Topic {
        name: "orb.view.open",
        aliases: &["orb.view", "Plug buffers", "OrbBufferCursor", "OrbBufferMapping"],
        summary: "Open or recover a buffer",
        body: "orb.view.open(buffer, options)

Open the named buffer where the user prefers. See :help placement. Each view has its own cursor, mode, selection and scroll. Opening consumes the handle. Request a fresh handle each time.

In Normal mode press : for commands. A full :Plug reload detaches local keys. Run the plugin command again to restore them. To rebuild an open view during :Plug reload NAME, see :help orb.view.define. Even if the plugin is gone, :Plug buffers lists your notes. Select with j/k and press Enter to reopen without callbacks. Close every view before pressing D then y to discard a document.

Pass { render = callback } to draw around the editor. See :help canvas.

Pass { regions = callback } to select rows or cards in a read-only view. See :help regions.

See also  scratch, orb.keymap.set",
        example: SCRATCH,
    },
    Topic {
        name: "orb.view.define",
        aliases: &["named view", "view factory"],
        summary: "Rebuild a view during named reload",
        body: r#"orb.view.define("board", factory)

Register the factory once at load time. It takes no arguments. Create a fresh buffer handle, attach its keys and return the handle plus optional view settings. Keep the document name stable. The factory cannot open a view or navigate.

Move the setup from your command into the factory and replace orb.view.open with orb.view.show("board") in the command. Close existing direct views with q and reopen once after migration.

Run :Plug reload NAME on an approved local directory. The new factory runs for each open window. A failed factory or first draw leaves the previous approved group usable.

See also  orb.view.show, orb.view.open, kanban, reload"#,
        example: example!("examples/kanban.orbmux/plugin/kanban.lua"),
    },
    Topic {
        name: "orb.view.show",
        aliases: &[],
        summary: "Open a registered view",
        body: r#"orb.view.show("board")

Call this from a command or prefix callback. Use the name registered with orb.view.define in this plugin. The user's placement rule chooses where the new view opens.

A named reload rebuilds existing windows through their factories without repeating the command or key. Keep one-time actions in the command.

See also  orb.view.define, placement, reload"#,
        example: example!("examples/kanban.orbmux/plugin/kanban.lua"),
    },
    Topic {
        name: "bundled-dashboard",
        aliases: &["default-dashboard", "plug source", "orbmux plug source dashboard"],
        summary: "Copy the default Lua dashboard",
        body: r#"Press e to read the dashboard shipped in this binary. To edit a copy, run this in a shell from your Orbmux config directory (see :Plug health). Use a new filename to keep existing edits.

mkdir -p plugin
orbmux plug source dashboard > plugin/mine.lua

In plugin/mine.lua change "No threads" to "Press n to start a thread". In init.lua use this as your only dashboard or layout choice.

require("plug").dashboard({ plugin = "mine.lua", view = "dashboard" })

Run :Plug reload in a normal client. Open an empty session to see your change. The reader and composer keep their settings. Remove the declaration to return to the bundled dashboard. Move mine.lua out of plugin/ to stop loading the personal script.

To disable the dashboard, use require("plug").dashboard(false). To recover without running Lua, start orbmux --clean.

The panels function runs once per mode (active, hosts, sessions, members) for both archive states. Return an empty label, optional title and empty_session labels, keys, hints, activity and model flags. The host draws private content.

Map a character, Tab or Esc to next, previous, new or archives. Use pairs on thread pages, panels or sessions on grouped pages, and back on sessions or members. Digits, arrows, Enter, a, r, d, q, : and ? stay reserved. Press ? to inspect your bindings.

Hints accept plain text and @open, @archive, @delete, @new, @switch, @tab and @pairs. Change n = "new" to v = "new" and reload to try it.

See also  dashboard, bundled-reader, orb.dashboard, windows, reload"#,
        example: Example {
            path: "src/plugins/bundled/dashboard.lua",
            text: crate::plugins::BUNDLED_DASHBOARD,
        },
    },
    Topic {
        name: "bundled-reader",
        aliases: &["default-reader", "plug source reader", "orbmux plug source reader"],
        summary: "Copy the default Lua reader",
        body: r#"Press e to read the Lua source shipped in this binary. To try your own copy, run these commands from your Orbmux config directory (see :Plug health). Choose unused filenames.

mkdir -p plugin
orbmux plug source reader > plugin/book.lua
printf '{}\n' > sample.json
orbmux plug test plugin/book.lua --fixture sample.json --reader reader

Expect {"kind":"reader"}. Try changing "header" to { text = "Conversation" } in plugin/book.lua. Add this once to init.lua.

require("plug").reader({ plugin = "book.lua", view = "reader" })

Run :Plug reload and open a thread. Your dashboard and composer keep their settings. In navigation mode, Backspace returns to the view that opened the reader.

Remove the declaration to restore the bundled reader. Move book.lua out of plugin/ to stop loading the personal script. Use require("plug").reader(false) to disable the reader or start orbmux --clean for recovery.

See also  orb.ui.reader, bundled-dashboard, bundled-composer, fixtures, reload"#,
        example: READER,
    },
    Topic {
        name: "orb.ui.reader",
        aliases: &["reader", "plug.reader", "reader.lua", "plug reader", "plug unreader", "view.text"],
        summary: "Arrange a live conversation",
        body: r#"orb.ui.reader("reader", function(view)
  return { "header", "transcript", "status" }
end)

Register during plugin loading. Use a dense array of at most 12 items. Include "transcript" exactly once. Place "header", "divider" or "status" once each above or below it, or omit them. Add plain rows with { text = "Notes" }. Orbmux draws the transcript and handles questions, approvals and review decisions.

view.address identifies the thread and view.revision identifies this snapshot. view.width and view.height are in cells. view.following indicates whether this window follows the tail. view.anchor is an optional entry ID and view.line is the zero-based line within it. view.pending is "question", "approval" or nil. view.review indicates a result awaiting review. view.target is the selected request or result entry ID when present.

view.entries lists { id, kind } in display order. It may be empty. IDs stay stable as text streams. Kinds are user, assistant, tool, question, approval, answer, result, peer, notice, failed and interrupted.

Use view.text(entry.id) during this callback. It returns nil by default. Rendering the transcript needs no text access.

For a trusted copy named book.lua, focus the reader, run :Plug reader book.lua and confirm with y. The grant covers this window, thread and workspace. Each granted render runs in a fresh Lua state. Run :Plug unreader book.lua or :Plug unreader to revoke.

Only verified started prompts, completed ordinary agent messages and submitted results can return text. Streaming replies, tools, questions, answers and approvals stay with the host. Drafts and queued messages have no handles. Preview and draft permissions are separate.

See also  bundled-reader, fixtures, windows, drafts"#,
        example: READER,
    },
    Topic {
        name: "bundled-composer",
        aliases: &["default-composer", "plug source composer", "orbmux plug source composer"],
        summary: "Copy the default Lua composer",
        body: r#"Press e to read the composer shipped in this binary. To edit a copy, run these commands from your Orbmux config directory (see :Plug health). Choose unused filenames.

mkdir -p plugin
orbmux plug source composer > plugin/write.lua
printf '{}\n' > sample.json
orbmux plug test plugin/write.lua --fixture sample.json --composer composer

Expect {"kind":"composer"}. Try adding { text = "Review before sending" } before "editor" in the rows array. Add this once to init.lua.

require("plug").composer({ plugin = "write.lua", view = "composer" })

Run :Plug reload and press i in a reader. Your dashboard and reader keep their settings. Ctrl+G opens your external editor and returns the draft for review.

Remove the declaration to restore the bundled composer. Move write.lua out of plugin/ to stop loading the personal script. Use require("plug").composer(false) to disable the composer or start orbmux --clean for recovery.

See also  orb.ui.composer, bundled-reader, fixtures, drafts"#,
        example: COMPOSER,
    },
    Topic {
        name: "orb.ui.composer",
        aliases: &["plug.composer", "composer.lua"],
        summary: "Arrange the private prompt editor",
        body: r#"orb.ui.composer("composer", function(view)
  return {
    vim = true,
    rows = { { text = view.kind }, "editor", { control = "external" } }
  }
end)

Register during plugin loading. The callback receives only view.width and view.height in cells and view.kind. The kind is "new" for a new thread, "prompt" for its first prompt in a reader, "reply" for a follow-up or "answer" for a question.

Return a dense rows array of up to 12 items. Include "editor" exactly once. Place "controls" once above or below it for standard hints, or omit it. Add plain text rows with { text = "Notes" }. Use { control = "send" } for a single hint. Choices are send, draft, provider, external, commands and close. Hiding a hint keeps the shortcut available in its usual context.

Omit vim for ordinary typing. With vim = true, press i to insert and Enter for a new line. Esc returns to Normal. In idle Normal mode, Enter sends and Esc closes the view and keeps the draft. Ctrl+G returns an external edit for review. F3 stays unbound.

Orbmux owns the editor and handles input. The layout receives no draft text, selection, keystrokes or registers. A formatter needs its own draft grant.

See also  bundled-composer, orb.thread.compose, orb.draft, drafts"#,
        example: COMPOSER,
    },
    Topic {
        name: "orb.ui.dashboard",
        aliases: &["dashboard", "plug.dashboard", "dashboard.lua"],
        summary: "Start in a Lua dashboard",
        body: r#"orb.ui.dashboard(name, factory)

Save the example as plugin/dashboard.lua in your config directory. Add this once to init.lua and open a new client.

require("plug").dashboard({ plugin = "dashboard.lua", view = "home" })

Use the personal filename including .lua or an installed plugin's name. Register the factory at load time. Return a buffer handle and optional view settings. Orbmux opens the dashboard. The factory cannot call orb.view.open or navigate.

In the example use j/k to move and / to filter by title, address or status. Enter opens an online thread. Backspace in reader navigation mode returns to the filtered list.

Test from the checkout without a daemon.

orbmux plug test examples/dashboard.orbmux \
  --fixture examples/fixtures/pane.json \
  --dashboard home

Expect devbox/review. For recovery run orbmux --clean. An explicit --thread opens the reader directly.

See also  bundled-dashboard, orb.dashboard, windows, regions, fixtures, reload"#,
        example: example!("examples/dashboard.orbmux/plugin/dashboard.lua"),
    },
    Topic {
        name: "orb.dashboard.snapshot",
        aliases: &["orb.dashboard", "actions.lua", "canvas:title"],
        summary: "Read a dashboard's sessions, threads and hosts",
        body: r#"orb.dashboard.snapshot()             active rows
orb.dashboard.snapshot("archived")   archive rows

Save the example as plugin/actions.lua. Use this dashboard choice in init.lua and open a fresh client.

require("plug").dashboard({ plugin = "actions.lua", view = "sessions" })

Run :NewWorkspace and type a name. Press s to create a session. Use j/k to highlight it, h to cycle through hosts and n to compose. On a thread, o opens the reader. A switches between active and archived rows.

From a region renderer, mapping or command, read the pane's workspace, selected_session and arrays of workspaces, hosts, sessions and threads. Empty sessions appear too. A scoped pane sees only its current workspace. Use workspace.browse to switch.

Identify sessions by session_host/session_id and threads by execution_host/thread_id. Their online flags refer to different hosts. Keep the address and find the row again in each callback.

Lua gets public titles. In a dashboard region renderer, canvas:title(thread, row, column, width[, highlight]) draws the operator title for a snapshot row. Coordinates start at one. Only the host sees the text.

orbmux plug test examples/dashboard-actions.orbmux \
  --fixture examples/dashboard-actions.orbmux/compose.json \
  --dashboard sessions

See also  orb.dashboard.request, dashboard, regions, fixtures"#,
        example: example!("examples/dashboard-actions.orbmux/plugin/actions.lua"),
    },
    Topic {
        name: "orb.dashboard.request",
        aliases: &["dashboard actions"],
        summary: "Request a dashboard operation from a key or command",
        body: r#"orb.dashboard.request(action[, target[, host]])

Stage one request from a foreground command or key. Use the original row from this callback's orb.dashboard.snapshot(). Renderers, events and exports cannot request actions. Orbmux checks the target and owns all forms and confirmations.

workspace.browse     chooser, digit or Enter to switch
workspace.create     enter a name and press Enter
workspace.select     workspace row, y to switch
workspace.rename     named workspace row, Enter to save
session.create       enter a name, Enter creates an empty session
session.select       session row becomes current
session.rename       session row, Enter to save
session.membership   session row, m to add to a workspace
session.archive      active session row, y to confirm
session.restore      archived session row, y to confirm
session.delete       session row, review starts on Cancel
thread.create        session row and optional host row, opens a draft
thread.open          active or archived thread row, opens the reader
thread.rename        thread row, Enter to save
thread.pair          thread row, select a peer and Enter to pair or u to unpair
thread.archive       active thread row, y to confirm
thread.restore       archived thread row, y to confirm

Esc cancels a review. Opening a composer sends nothing. Deletion requires selecting the destructive option and pressing Enter. Retrying requires a fresh review.

See also  orb.dashboard.snapshot, dashboard, regions, drafts"#,
        example: example!("examples/dashboard-actions.orbmux/plugin/actions.lua"),
    },
    Topic {
        name: "windows",
        aliases: &["plug.layout", "layout", "Window", "resize", "zoom", "pin", "unpin"],
        summary: "Arrange windows in rows and columns",
        body: r#"Try python3 examples/dashboard_demo.py --layout from the checkout.

Press e for the init.lua example. Use plug.layout once in place of plug.dashboard. Copy dashboard.lua from examples/dashboard.orbmux/plugin and workspace.lua from examples/layout/plugin into your plugin directory.

Each name identifies one window. Select a plugin's orb.ui.dashboard factory with view. Columns run left to right and rows run top to bottom. Size is in cells. Leave at least one child in each group without a size to share the remaining space. A small terminal shows the focused window until the tree fits again.

:Window focus notes     focus by name
:Window focus next      cycle windows
:Window focus left      also right, up or down
:Window resize width +4 grow by four columns
:Window resize height -2 shrink by two rows
:Window split           open below
:Window vsplit          open on the right
:Window pin             keep this window on its current thread
:Window unpin           follow linked selections again
:Window zoom            zoom or restore
:Window close           confirm with y

Use the same actions without :Window in keys. In this example, press your prefix then H for threads, L for notes or J for activity. Run :Plug reload after editing init.lua.

See also  tabs, dashboard, placement, scratch, reload"#,
        example: example!("examples/layout/init.lua"),
    },
    Topic {
        name: "tabs",
        aliases: &["Tab", "plug.tabs"],
        summary: "Switch client tabs",
        body: r#":Tab new review    open a fresh layout
:Tab rename checks rename the active tab
:Tab select main   return by name
:Tab next          cycle forward
:Tab prev          cycle backward
:Tab resume        return to work suspended by OrbAttached
:Tab close         confirm with y

The first tab defaults to main. Use :Tab new for an automatic name. Each client holds up to 16 tabs in memory.

A tab inherits the focused window's workspace. Each tab keeps its splits, focus, zoom, filters and local keys across trips to tmux. Named plugin buffers share edits and undo history across tabs.

Workspaces group sessions. Switching tabs leaves workspace membership and tmux windows unchanged. Closing a tab keeps agents running. The last tab and tabs with unsent local drafts stay open.

Press e for optional init.lua mappings. Add plug.tabs once, on its own or alongside plug.layout or plug.dashboard.

See also  orb.ui.tab_picker, windows, dashboard, attach, scratch"#,
        example: example!("examples/tabs/init.lua"),
    },
    Topic {
        name: "OrbAttached",
        aliases: &["attach", "plug.attach", "attachment", "OrbAttachChoice", "Tab resume"],
        summary: "Choose what opens when you switch to Orbmux",
        body: r#"Add this line to init.lua and press e for plugin/attach.lua.

require("plug").attach({ script = "attach.lua" })

Register one OrbAttached handler. Orbmux asks only the selected script before the first frame on launch and each successful return from tmux. A notification alone leaves you in tmux.

event.reason      "initial" on launch, "tmux" on return
event.can_resume  true when your previous view is available
event.waiting     online threads waiting in the active list of the focused workspace, or nil if unknown

Return "resume" for your previous view, "dashboard" for your configured home or { layout = "inbox" } for a layout declared in plug.attach's layouts table. Each entry takes a full plug.layout definition.

Use :Tab resume after a dashboard opens on return to recover the suspended tab, focus, scroll and draft.

If the snapshot is unreliable or no valid decision arrives within 100 ms, Orbmux resumes your view or opens home on first launch. Explicit --thread targets, dedicated readers and --clean bypass the handler.

See also  tabs, windows, dashboard, orb.on"#,
        example: example!("examples/attachment/plugin/attach.lua"),
    },
    Topic {
        name: "placement",
        aliases: &["plug.place", "popup", "split", "vsplit"],
        summary: "Choose where a plugin opens",
        body: r#"require("plug").place({ ["scratch.lua"] = "popup" })

Add one table to ~/.config/orbmux/init.lua. Use the filename for a personal script or the installed plugin name. Run :Plug reload, then open the buffer again.

current   use this pane (default)
split     open below
vsplit    open on the right
popup     center over this pane

Orbmux uses the current pane if space or pane controls are unavailable. Use your prefix and an arrow to switch panes. In Normal mode press q to close the view and return. Your notes stay in memory.

These settings apply to orb.view.open. See also  scratch, canvas"#,
        example: example!("examples/placement/init.lua"),
    },
    Topic {
        name: "canvas",
        aliases: &["worklog", "render", "OrbCanvas", "OrbViewOptions", "canvas:text", "canvas:buffer", "OrbHighlight", "highlights"],
        summary: "Draw around a buffer",
        body: "orb.view.open(notes, { render = render })

Save the example as plugin/worklog.lua. Run :Plug reload and :Worklog. Resize the pane to move the agent counts. Press ! in Normal mode to flag a line.

render(canvas, counts) runs on open, resize and changes to online status counts. Use canvas.width and canvas.height for available cells. Rows and columns start at one.

canvas:text(row, column, text, highlight) draws one line. Choose Normal (default), Title, Accent, Comment, Visual, Success, Warning or Error. Each frame allows 256 calls and 64 KiB of text.

Call canvas:buffer(row, column, width, height) exactly once. The native editor covers drawings inside its rectangle. Orbmux keeps the mode line and clips at the edges.

The canvas expires on return. A failed render leaves the plain editor available. Inspect :Plug health.

See also  scratch, board, orb.view.open, fixtures",
        example: WORKLOG,
    },
    Topic {
        name: "regions",
        aliases: &["Steps", "canvas:region", "canvas:thread", "OrbRegion", "OrbRegionCanvas", "OrbRegionContext", "OrbRegionCallback", "OrbLiveCanvas", "OrbRegionDraw", "OrbLiveDraw"],
        summary: "Move between rows or cards",
        body: "orb.view.open(buf, { regions = draw })

Save the example as plugin/regions.lua. Run :Plug reload and :Steps. Press j/k to move and q to close.

Set editable = false. In draw(canvas), use canvas:text for labels and headings. Call canvas:region(id, row, column, width, height, highlight) for each selectable rectangle. It returns true for the selected item. Visual is the default highlight. See :help canvas for colors.

Use one-based cells up to 65535. Give up to 256 non-overlapping regions unique IDs of 1–128 bytes. Orbmux selects the first, scrolls to reveal it and tracks its ID across resize. A missing selection becomes nil.

Bind a character before opening. Your mapping receives selected, regions in declaration order, width and height. Return a region ID to select it or nil to stay. Each pane has its own selection. Press : for commands and inspect failures with :Plug health.

To bind live threads, pass { regions = draw, threads = true }. In draw(canvas, threads), use canvas:thread(index, row, column, width, height, highlight) with the original one-based index. It returns true for the selected thread. The ID is execution_host/thread_id. Reserve slash for these IDs. Mappings can read view.threads[item.thread].

Enter opens the selected online thread. Backspace in reader navigation mode restores this view. Press q here to close it. Pending moves and opens expire when the list changes. Drafts stay private.

Add filter = true with threads = true to reserve / for a view-local filter. Type or paste, press Enter to apply or Esc to cancel. A changed filter selects its first result. Lua receives draw(canvas, threads, query) and view.query in local mappings. Keep the original indices when matching thread_name, workspace_name, session_name, provider or permitted excerpts. See :help previews.

See also  kanban, orb.keymap.set, placement, fixtures, OrbPickerThread",
        example: example!("examples/regions.orbmux/plugin/regions.lua"),
    },
    Topic {
        name: "previews",
        aliases: &["plug previews", "plug revoke", "excerpts", "last_user_message", "last_agent_message", "permissions"],
        summary: "Allow conversation excerpts for one loaded plugin",
        body: "Run the plugin once, then use :Plug previews NAME. For a personal script use its filename, including .lua. Review the scope and press y to allow or Esc to decline.

Only this instance's thread pickers, custom pickers and live views receive excerpts. Each sees online threads visible in the invoking pane across all workspaces in this client. The plugin can remember text while loaded. Grant access only to trusted code.

last_user_message is the tail of a user prompt that started a turn. last_agent_message is the tail of an ordinary agent message from a completed turn. Each is optional and limited to 256 Unicode code points. Drafts, questions, answers, approvals, tools and submitted results stay private. Keep metadata search working when these fields are nil.

:Plug revoke NAME unloads the instance and clears preview displays. Run :Plug reload to use the plugin again with metadata alone. Reload or exit clears all grants. Errors from a granted plugin hide their message.

See also  regions, orb.ui.thread_picker, fixtures",
        example: example!("docs/lua/orb.lua"),
    },
    Topic {
        name: "kanban",
        aliases: &["cards", "kanban.lua"],
        summary: "Find a live thread on a Kanban board",
        body: r#"Save the example as plugin/kanban.lua in your Orbmux config directory. Run :Plug reload and :Kanban.

Use j/k within a group. Use h/l to skip empty groups and keep the same position, stopping at the last card of a shorter group. Groups stack below 100 columns. Movement leaves thread status alone.

Press / to filter by name, workspace, session, provider or host/id. Enter applies, Esc cancels and Ctrl-U clears the prompt. The board shows the first 60 matches. For optional excerpt search, read :help previews.

Enter opens the selected online thread. Backspace in reader navigation mode returns to the board. Press q on the board to close it.

Try changing target[math.min(position, #target)] to target[1]. Reload and reopen to land on the first card when changing groups.

From the checkout, compare widths 50 and 120.

orbmux plug test examples/kanban.orbmux \
  --fixture examples/fixtures/kanban.json \
  --command Kanban --width 120

See also  regions, previews, placement, fixtures"#,
        example: example!("examples/kanban.orbmux/plugin/kanban.lua"),
    },
    Topic {
        name: "board",
        aliases: &["AgentBoard", "agent board", "read-only"],
        summary: "Show live counts in a read-only view",
        body: r#"Save the example as plugin/board.lua in your Orbmux config directory. Run :Plug reload and :AgentBoard. Press q to close.

The title is a read-only buffer. The canvas draws eight status counts for visible online threads. Waiting means a thread needs your input. Review means an agent submitted a result. Resize the pane to switch between one list and paired columns.

From the checkout, try this in a shell.

orbmux plug test examples/board.orbmux \
  --fixture examples/fixtures/pane.json \
  --command AgentBoard --width 120

Expect 3 online, 1 waiting and 2 working. For individual names and selection, see :help orb.ui.thread_picker.

See also  scratch, placement, canvas"#,
        example: example!("examples/board.orbmux/plugin/board.lua"),
    },
    Topic {
        name: "orb.on",
        aliases: &["events", "DashboardEnter", "ThreadEnter", "ThreadStatusChanged"],
        summary: "Listen for events",
        body: "orb.on(event, callback)

DashboardEnter has no thread. ThreadEnter and ThreadStatusChanged supply an OrbThread summary. Status changes span visible panes and use the first snapshot as a baseline.

Events can update plugin state. Commands, key callbacks and picker.on_select can request navigation. The example remembers the last thread address and shows it with :Recent.

See also  connections, attach, orb.emit",
        example: RECENT,
    },
    Topic {
        name: "orb.call",
        aliases: &[
            "connections", "plug.connect", "ThreadSelected", "WindowFocused", "BufferChanged",
            "OrbUIEvent", "OrbThreadSelected", "OrbBufferChanged",
        ],
        summary: "Connect named views in a tab",
        body: r#"After plug.layout in init.lua, choose a script in the same configuration and an optional reader window.
require("plug").connect({ script = "links.lua", reader = "conversation" })

In plugin/links.lua, use orb.on to listen for changes. Each event includes tab and window names.
ThreadSelected   event.thread is the highlighted online summary
WindowFocused    focus moved to this window
BufferChanged    event.buffer and event.revision identify an ordinary edit

orb.call(window, operation, value, callback) queues a call to an export in the same tab. The optional callback receives (result, event). Each window keeps its own scope and permissions.

:Window pin keeps a preview on its thread. :Window unpin lets it follow again. Enter opens in the configured reader if available, otherwise locally. Backspace in reader navigation mode returns to the list.

See also  windows, orb.export, orb.emit"#,
        example: example!("examples/connections/plugin/links.lua"),
    },
    Topic {
        name: "orb.export",
        aliases: &["exports", "OrbValue", "OrbCallContext"],
        summary: "Provide a named dashboard operation",
        body: r#"orb.export(name, function(value, event) ... end)

Register inside a dashboard factory. Keep state local to that view. Orbmux redraws the view after delivery. A callback can return a plain value to the caller. It cannot change focus or submit an action.

The routing script can call exports directly. For an export in preview to call log, add allow = { preview = { "log" } } in plug.connect.

Use nil, booleans, finite numbers, UTF-8 strings, arrays and string-keyed tables. Each payload has a limit of 16 KiB of strings, 256 values and eight levels. Access restrictions apply to later sends and results too.

See also  connections, orb.emit, previews"#,
        example: example!("examples/connections/plugin/preview.lua"),
    },
    Topic {
        name: "orb.emit",
        aliases: &["OrbCustomEvent", "custom-events"],
        summary: "Publish a namespaced event",
        body: r#"orb.emit("trace.lua:Seen", data)

Use the exact plugin name, a colon and a topic. Emit from a connected callback or a named dashboard's key mapping. The selected routing script subscribes with orb.on and receives event.data. Built-in events belong to Orbmux.

Save the example as trace.lua. Use this events.json with the fixture runner.
{"threads":[{"execution_host":"devbox","thread_id":"review"}],"events":[{"name":"ThreadSelected","window":"threads","index":1}]}

orbmux plug test trace.lua --fixture events.json --command Trace
Expect the title "threads picked review".

See also  connections, fixtures"#,
        example: example!("examples/connections/trace.lua"),
    },
    Topic {
        name: "orb.thread.next",
        aliases: &["next", "NextWaiting", "NextReview", "OrbThreadNext"],
        summary: "Jump by status",
        body: r#"orb.thread.next({ status = "ready_for_review" })

From a command or mapping, open the next online match in this pane's workspace. In a reader the search wraps once and skips the current thread. Use waiting_for_you for the behavior of :NextWaiting.

Opening a result leaves it pending.

See also  threads, orb.keymap.set"#,
        example: example!("examples/review.orbmux/plugin/review.lua"),
    },
    Topic {
        name: "orb.thread.compose",
        aliases: &["compose", "ThreadNew", "composer", "draft"],
        summary: "Open the composer",
        body: "orb.thread.compose()

Use this function as a command or key callback to open the same empty composer as :ThreadNew. The user chooses where to work and what to send. Opening the composer creates no thread.

Press Esc to return to the previous view and keep your prompt. Use :Drafts to recover it. Each :ThreadNew starts a separate prompt.

See also  drafts, orb.ui.composer",
        example: example!("examples/compose.orbmux/plugin/compose.lua"),
    },
    Topic {
        name: "drafts",
        aliases: &["DraftDiscard", "recovery", "autosave"],
        summary: "Recover or discard a private draft",
        body: r#"Esc closes this composer and keeps the draft. A picker handles Esc first. Press i in the original reader to continue. Use Tab to select a question before opening its answer.

:Drafts      review saved prompts, replies, answers and conflicts
j/k          select a draft
Enter        open for review without sending
D            ask to discard the selected revision
r            retry saving after a storage error
Esc          go back

To erase a draft from its reader, close the composer with Esc and run :DraftDiscard. Press y to confirm or n to cancel. Discard clears the shared text, undo and local recovery in all views. A newer revision requires another review. Parked prompts and external drafts stay intact.

Windows on the same draft share edits and undo. Arrows, Home and End move your own caret. Alt+Enter inserts a line break. Ctrl+Z undoes and Ctrl+Y redoes. Ctrl+G opens your editor and returns the text for review. F5 parks a new or first prompt on the daemon and keeps a follow-up or answer local.

Conflicting edits in separate clients keep both versions. Check the original thread before resending an uncertain submission. Nothing replays automatically. A closed question's answer stays separate from later questions.

The client saves text and the last active caret in private-drafts/<host>+<id>.json under the orb config directory. Only the owner can access the file. Undo history lasts until exit. Plugins need a separate grant to read a private draft.

See also  orb.draft, orb.thread.compose, tabs, attach"#,
        example: example!("examples/compose.orbmux/plugin/compose.lua"),
    },
    Topic {
        name: "orb.draft.current",
        aliases: &["orb.draft", "Plug draft", "Plug undraft", "FormatDraft"],
        summary: "Grant a formatter access to this draft",
        body: r#"Try the example as plugin/format.lua and run :Plug reload. Open a reply with i. Type check logs and press Shift+Left four times to select logs.

Press Ctrl+O in the composer to open the command line. In a reply parked locally with F5, use : instead.

:Plug draft format.lua read edit    review and press y to allow
:FormatDraft                         change logs to LOGS
:Plug undraft format.lua edit        revoke edit only
:Plug undraft format.lua             revoke all access

Check the source revisions, dependencies, target and permissions. Use j/k to scroll to the end of the review. The grant belongs to this plugin, draft, pane and client. A new grant replaces it. Review again after leaving the view, Ctrl+G, reload or source replacement.

read      read the entire draft and this view's selection
edit      change text or selection without needing read
submit    request an ordinary send on an existing thread

Only a foreground command or prefix callback can use the grant. Answer questions and approve requests yourself. Trusted code may remember text in its private Lua state. Revoking access unloads that state and cancels pending work.

local d = assert(orb.draft.current())
d:read() or d:read(start, finish)    up to 64 KiB
d:selection()                         start and finish, equal at the caret
d:select(start, finish)               set this view's selection
d:insert(at, text)                    insert at a boundary
d:replace(start, finish, text)        replace one range
d:edit({{start=0, finish=1, text="A"}})
d:submit()                            request a send

Offsets are zero-based UTF-8 bytes. The end is exclusive. Use grapheme boundaries in the original revision. Up to 64 disjoint edits and 64 KiB of replacements form one undo step. Ctrl+Z undoes it. Change selection, edit text and submit in separate callbacks.

Get a new handle in each callback. Denied operations return nil and an error. Invalid or stale changes fail together.

See also  drafts, orb.command, orb.keymap.set"#,
        example: example!("examples/draft-format.orbmux/plugin/format.lua"),
    },
    Topic {
        name: "orb.team.preview",
        aliases: &["teams", "team", "preview", "OrbTeamPreview", "OrbTeamMember", "OrbProvider"],
        summary: "Preview two agents",
        body: "orb.team.preview({
  developer = { work = \"Fix retries\" },
  reviewer = { work = \"Check for duplicates\" },
})

Supply both roles from a command or key callback. Each needs a nonblank work string of up to 512 characters on one line. Optional host and provider fields propose where to run.

The preview creates no threads, pairs or turns. Esc returns to the same draft.

See also  fixtures, orb.command",
        example: example!("examples/teams.orbmux/plugin/teams.lua"),
    },
    Topic {
        name: "orb.api_version",
        aliases: &["version", "api", "api_version"],
        summary: "Check API compatibility",
        body: "orb.api_version is the integer API major, currently 1. Check for individual functions when supporting older v1 clients.

if orb.ui.statusline then
  orb.ui.statusline(formatter)
end

The example checks the version before registering a command and an event listener. Set api = 1 in a plugin declaration to require API major 1 before loading. See :help resolution.",
        example: RECENT,
    },
];
