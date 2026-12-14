use super::{
    git,
    manager::{self, Action},
    paths::Roots,
};
use anyhow::{Result, bail};

#[derive(clap::Args)]
pub struct PlugArgs {
    #[arg(value_enum)]
    action: Action,
    /// Restrict this operation to one plugin and its dependencies.
    name: Option<String>,
}

pub fn run(args: PlugArgs, roots: Roots) -> Result<()> {
    execute(args, &roots)
        .map_err(|error| anyhow::anyhow!("{}", git::plain(&format!("{error:#}"), 2048)))
}

fn execute(args: PlugArgs, roots: &Roots) -> Result<()> {
    if args.action == Action::Health {
        for line in manager::health(roots) {
            println!("{line}");
        }
        return Ok(());
    }
    let plan = manager::preview(roots, args.action, args.name.as_deref())?;
    for line in &plan.lines {
        println!("{line}");
    }
    if plan.needs_confirmation() {
        bail!("pending confirmation in an interactive terminal");
    }
    Ok(())
}
