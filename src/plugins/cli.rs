mod init;
mod scaffold;
use super::{
    git,
    manager::{self, Action},
    paths::Roots,
    runtime::fixture::{self, Target},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::{self, IsTerminal, Write},
    path::PathBuf,
};

#[derive(clap::Args)]
// After a manager action, subcommand names can still be plugin names.
#[command(args_conflicts_with_subcommands = true)]
pub struct PlugArgs {
    #[command(subcommand)]
    command: Option<Command>,
    #[arg(value_enum, required = true)]
    action: Option<Action>,
    /// Include the upstream code diff with a read-only check.
    #[arg(long)]
    diff: bool,
    /// Restrict this operation to one plugin and its dependencies.
    name: Option<String>,
}

#[derive(clap::Subcommand)]
enum Bundled {
    /// The default session and thread dashboard.
    Dashboard,
    /// The default conversation reader.
    Reader,
    /// The default private prompt composer.
    Composer,
}

#[derive(clap::Subcommand)]
enum Definitions {
    /// Plugin runtime API (orb.lua).
    Orb,
    /// Profile configuration API (plug.lua).
    Plug,
}

#[derive(clap::Subcommand)]
enum DistributionExample {
    /// Print the author's init.lua, which imports lua/plugins/.
    Init,
    /// Print the standalone lua/plugins/kanban.lua declaration.
    Board,
    /// Print a shell script for trying both installation paths with local Git repositories.
    Demo,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Create missing starter files for options, keymaps, events and plugin setup.
    Init,
    /// Review a Git configuration and create init.lua in a fresh profile.
    #[command(
        after_help = "Example: orbmux plug install-distribution alice/orbmux. For an existing profile, add { distribution = \"alice/orbmux\" } to plug.setup and use orbmux plug install. Review new sources before fetching, then confirm the exact revisions."
    )]
    InstallDistribution {
        /// GitHub owner/repository, HTTPS or SSH source.
        source: String,
    },
    /// List, discard or release a pending shared plugin edit sequence.
    #[command(subcommand)]
    StorageQueue(super::runtime::storage::offline::Command),
    /// Print the approved plugin source ID for an independent storage grant.
    StorageId { name: String },
    /// Print the offline walkthrough for building and sharing a Lua plugin.
    Guide,
    /// Print the offline guide to sharing a whole configuration or one declaration.
    DistributionGuide,
    /// Print an example file to stdout. See orbmux plug distribution-guide.
    #[command(subcommand)]
    DistributionExample(DistributionExample),
    /// Create a runnable local plugin, for example orbmux plug new my-board.
    #[command(
        after_help = "Use a new directory under an existing parent. For example, orbmux plug new my-board creates :MyBoard. Open the generated README.md for the test and playground commands."
    )]
    New {
        /// New directory. Use letters, digits, hyphens or underscores, starting with a letter.
        path: PathBuf,
    },
    /// Write the bundled Lua source to stdout without loading a profile.
    #[command(subcommand)]
    Source(Bundled),
    /// Write this binary's LuaLS definitions to stdout without loading a profile.
    #[command(subcommand)]
    Types(Definitions),
    /// Try a local plugin in a watched terminal with synthetic threads.
    Playground(crate::ui::client::playground::Args),
    /// Run one local plugin against sample data without a daemon.
    #[command(group(clap::ArgGroup::new("target").required(true).args(["command", "key", "statusline", "dashboard", "reader", "composer"])))]
    Test {
        /// Local plugin directory or one Lua script.
        path: PathBuf,
        /// JSON with synthetic threads, query and pane dimensions.
        #[arg(long, value_name = "FILE")]
        fixture: PathBuf,
        /// Invoke a registered command, for example Find.
        #[arg(long, value_name = "NAME")]
        command: Option<String>,
        /// Invoke a registered mapping, for example '<prefix>T'.
        #[arg(long, value_name = "CHORD")]
        key: Option<String>,
        /// Format the pane's status line.
        #[arg(long)]
        statusline: bool,
        /// Render a named dashboard, for example home.
        #[arg(long, value_name = "NAME")]
        dashboard: Option<String>,
        /// Validate a named reader layout with an empty synthetic conversation.
        #[arg(long, value_name = "NAME")]
        reader: Option<String>,
        /// Validate a composer layout in all four draft contexts.
        #[arg(long, value_name = "NAME")]
        composer: Option<String>,
        /// Override the fixture's picker or region filter text.
        #[arg(long, value_name = "TEXT")]
        query: Option<String>,
        /// Override the fixture's pane width.
        #[arg(long, value_name = "CELLS")]
        width: Option<u16>,
    },
}

pub fn run(args: PlugArgs) -> Result<()> {
    execute(args).map_err(|error| anyhow::anyhow!("{}", git::plain(&format!("{error:#}"), 2048)))
}

fn execute(args: PlugArgs) -> Result<()> {
    if let Some(Command::Init) = args.command {
        return init::create(&Roots::discover()?.config);
    }
    if let Some(Command::StorageQueue(action)) = args.command {
        return action.run(Roots::discover()?);
    }
    if let Some(Command::StorageId { name }) = args.command {
        println!(
            "{}",
            super::runtime::storage::identity::lookup(&Roots::discover()?, &name)?
        );
        return Ok(());
    }
    if let Some(Command::Guide) = args.command {
        io::stdout()
            .lock()
            .write_all(include_bytes!("../../docs/plugin-authoring.md"))?;
        return Ok(());
    }
    if let Some(Command::DistributionGuide) = args.command {
        io::stdout()
            .lock()
            .write_all(include_bytes!("../../docs/distribution-sharing.md"))?;
        return Ok(());
    }
    if let Some(Command::DistributionExample(example)) = args.command {
        let contents = match example {
            DistributionExample::Init => include_str!("../../examples/distribution/init.lua"),
            DistributionExample::Board => {
                include_str!("../../examples/distribution/lua/plugins/kanban.lua")
            }
            DistributionExample::Demo => include_str!("../../examples/distribution-demo.sh"),
        };
        io::stdout().lock().write_all(contents.as_bytes())?;
        return Ok(());
    }
    if let Some(Command::Types(api)) = args.command {
        let source = match api {
            Definitions::Orb => include_str!("../../docs/lua/orb.lua"),
            Definitions::Plug => include_str!("../../docs/lua/plug.lua"),
        };
        io::stdout().lock().write_all(source.as_bytes())?;
        return Ok(());
    }
    if let Some(Command::New { path }) = args.command {
        return scaffold::create(&path);
    }
    if let Some(Command::Playground(options)) = args.command {
        return crate::ui::client::playground::run(options);
    }
    if let Some(Command::Source(role)) = args.command {
        let source = match role {
            Bundled::Dashboard => super::BUNDLED_DASHBOARD,
            Bundled::Reader => super::BUNDLED_READER,
            Bundled::Composer => super::BUNDLED_COMPOSER,
        };
        io::stdout().lock().write_all(source.as_bytes())?;
        return Ok(());
    }

    if let Some(Command::Test {
        path,
        fixture,
        command,
        key,
        statusline,
        dashboard,
        reader,
        composer,
        query,
        width,
    }) = args.command
    {
        // Clap enforces exactly one target, including --statusline.
        let target = command
            .map(Target::Command)
            .or_else(|| key.map(Target::Key))
            .or_else(|| dashboard.map(Target::Dashboard))
            .or_else(|| reader.map(Target::Reader))
            .or_else(|| composer.map(Target::Composer))
            .or_else(|| statusline.then_some(Target::Statusline))
            .context("missing fixture target")?;
        let report = fixture::run(&path, &fixture, target, query, width)?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    if let Some(Command::InstallDistribution { source }) = args.command {
        let roots = Roots::discover()?;
        return review(
            &roots,
            manager::install_distribution(&roots, &source)?,
            false,
        );
    }
    let action = args.action.context("missing Plug action")?;
    ensure!(
        !args.diff || action == Action::Check,
        "--diff requires plug check"
    );
    let roots = Roots::discover()?;
    if action == Action::Explain {
        let name = args.name.context("Expected orbmux plug explain NAME")?;
        for line in manager::explain::read(&roots, &name, None) {
            println!("{line}");
        }
        return Ok(());
    }
    if action == Action::Health {
        for line in manager::health(&roots) {
            println!("{line}");
        }
        return Ok(());
    }
    let plan = manager::preview(&roots, action, args.name.as_deref())?;
    review(&roots, plan, args.diff)
}

fn review(roots: &Roots, mut plan: manager::Plan, diff: bool) -> Result<()> {
    while plan.awaiting_fetch() {
        for line in plan.lines.iter().skip(1) {
            println!("{line}");
        }
        println!("{}", plan.lines[0]);
        ensure!(
            io::stdin().is_terminal() && io::stdout().is_terminal(),
            "pending fetch confirmation in an interactive terminal"
        );
        print!("Fetch [y/N] ");
        io::stdout().flush()?;
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        ensure!(
            matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes"),
            "cancelled"
        );
        plan = manager::fetch(roots, plan)?;
    }
    for line in &plan.lines {
        println!("{line}");
    }
    ensure!(
        !plan.requires_sync,
        "review membership changes with orbmux plug sync"
    );
    if diff {
        for line in &plan.diff {
            println!("{line}");
        }
    }
    if plan.needs_confirmation() {
        ensure!(
            io::stdin().is_terminal() && io::stdout().is_terminal(),
            "pending confirmation in an interactive terminal"
        );
        loop {
            print!("Confirm [y/N/d for diff] ");
            io::stdout().flush()?;
            let mut answer = String::new();
            io::stdin().read_line(&mut answer)?;
            match answer.trim().to_ascii_lowercase().as_str() {
                "d" => {
                    for line in &plan.diff {
                        println!("{line}");
                    }
                }
                "y" | "yes" => break,
                _ => bail!("cancelled"),
            }
        }
        manager::apply(roots, plan)?;
    }
    Ok(())
}
