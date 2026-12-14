use crate::plugins::{config, manager::Action, runtime::Registry};
use anyhow::{Result, bail, ensure};
use clap::ValueEnum;

pub(super) enum Invocation {
    Show,
    Manage(Action, Option<String>),
    Command(String),
}

pub(super) fn parse(input: &str) -> Result<Invocation> {
    let mut args = input.split_whitespace();
    match args.next() {
        Some("Plug") => {
            let Some(name) = args.next() else {
                return Ok(Invocation::Show);
            };
            let action = if name == "reload" {
                Action::Reload
            } else {
                Action::from_str(name, false)
                    .map_err(|_| anyhow::anyhow!("Unknown Plug action {name}"))?
            };
            let name = args.next().map(str::to_owned);
            ensure!(args.next().is_none(), "Expected :Plug <action> [name]");
            Ok(Invocation::Manage(action, name))
        }
        Some(command) => {
            config::command(command)?;
            ensure!(args.next().is_none(), "Commands do not take arguments");
            Ok(Invocation::Command(command.to_string()))
        }
        None => bail!("Enter a command"),
    }
}

pub(super) fn complete(input: &mut String, registry: &Registry) {
    let (base, partial) = input
        .rsplit_once(' ')
        .map_or(("", input.as_str()), |(left, right)| (left, right));
    let mut matches: Vec<&str> = match base {
        "" => std::iter::once("Plug")
            .chain(registry.commands.keys().map(String::as_str))
            .collect(),
        "Plug" => vec![
            "install", "update", "sync", "check", "clean", "restore", "rollback", "log", "reload",
            "health",
        ],
        _ if base.starts_with("Plug ") => registry
            .graph
            .nodes
            .iter()
            .map(|n| n.name.as_str())
            .collect(),
        _ => return,
    };
    matches.retain(|name| name.starts_with(partial));
    if let Some(first) = matches.first() {
        let mut end = first.len();
        for other in &matches[1..] {
            while !other.starts_with(&first[..end]) {
                end = first[..end].char_indices().next_back().unwrap().0;
            }
        }
        input.push_str(&first[partial.len()..end]);
    }
}
