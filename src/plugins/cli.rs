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
// Once a manager action is present, "test" can be a plugin name.
#[command(args_conflicts_with_subcommands = true)]
pub struct PlugArgs {
    #[command(subcommand)]
    command: Option<Command>,
    #[arg(value_enum, required = true)]
    action: Option<Action>,
    /// Restrict this operation to one plugin and its dependencies.
    name: Option<String>,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Run one local plugin against sample data without a daemon.
    #[command(group(clap::ArgGroup::new("target").required(true).args(["command", "key", "statusline"])))]
    Test {
        /// Local plugin directory or one Lua script.
        path: PathBuf,
        /// JSON with visible threads, picker query and pane dimensions.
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
        /// Override the fixture's picker text.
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
    if let Some(Command::Test {
        path,
        fixture,
        command,
        key,
        statusline,
        query,
        width,
    }) = args.command
    {
        let target = match (command, key, statusline) {
            (Some(name), None, false) => Target::Command(name),
            (None, Some(lhs), false) => Target::Key(lhs),
            (None, None, true) => Target::Statusline,
            _ => bail!("choose one of --command, --key or --statusline"),
        };
        let report = fixture::run(&path, &fixture, target, query, width)?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    let action = args.action.context("missing Plug action")?;
    let roots = Roots::discover()?;
    if action == Action::Health {
        for line in manager::health(&roots) {
            println!("{line}");
        }
        return Ok(());
    }
    let plan = manager::preview(&roots, action, args.name.as_deref())?;
    for line in &plan.lines {
        println!("{line}");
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
        manager::apply(&roots, plan)?;
    }
    Ok(())
}
