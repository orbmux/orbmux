use super::{Settings, plug, terminal};
use crate::model::lifecycle::Status;
use crate::plugins::{
    config::{self, Builtin},
    manager::Action,
    runtime::{Binding, Navigation, Registry},
};
use anyhow::{Result, ensure};
use clap::ValueEnum;

pub(super) struct Command<'a> {
    pub name: &'a str,
    pub desc: &'a str,
    pub source: &'a str,
}

pub(super) fn commands(registry: &Registry) -> impl Iterator<Item = Command<'_>> {
    let builtins = Builtin::ALL.into_iter().map(|builtin| Command {
        name: builtin.name(),
        desc: match builtin {
            Builtin::Commands => "search and run commands",
            Builtin::Help => "search offline plugin help",
            Builtin::NextWaiting => "next thread waiting for you",
            Builtin::Plug => "manage client plugins",
            Builtin::ThreadNew => "open the new thread composer",
        },
        source: "built-in",
    });
    builtins.chain(registry.commands.iter().map(|(name, binding)| Command {
        name,
        desc: &binding.desc,
        source: &binding.owner,
    }))
}

pub(super) fn shortcuts<'a>(
    registry: &'a Registry,
    settings: Option<&'a Settings>,
) -> impl Iterator<Item = (String, &'a Binding)> {
    registry.keys.iter().filter_map(move |(lhs, binding)| {
        let settings = settings?;
        if (settings.prefix == "None" && settings.prefix2 == "None")
            || terminal::reserved(settings, lhs).is_some()
        {
            return None;
        }
        let key = lhs.trim_start_matches("<prefix>");
        Some((
            settings.sequence(if key == " " { "Space" } else { key }),
            binding,
        ))
    })
}

pub(super) enum Invocation<'a> {
    Buffers,
    Commands,
    Help(&'a str),
    Navigate(Navigation),
    Plug,
    Manage(Action, Option<String>),
    Command(String),
}

pub(super) fn parse(input: &str) -> Result<Invocation<'_>> {
    let input = input.trim();
    ensure!(!input.is_empty(), "Enter a command");
    let (command, tail) = input.split_once(char::is_whitespace).unwrap_or((input, ""));
    let builtin = Builtin::find(command);
    ensure!(
        tail.is_empty() || matches!(builtin, Some(Builtin::Plug | Builtin::Help)),
        "Commands do not take arguments"
    );
    Ok(match builtin {
        Some(Builtin::Commands) => Invocation::Commands,
        Some(Builtin::Help) => Invocation::Help(tail.trim_start()),
        Some(Builtin::NextWaiting) => {
            Invocation::Navigate(Navigation::NextThread(Status::WaitingForYou))
        }
        Some(Builtin::ThreadNew) => Invocation::Navigate(Navigation::Compose),
        Some(Builtin::Plug) if tail.trim() == "buffers" => Invocation::Buffers,
        Some(Builtin::Plug) => {
            let mut args = tail.split_whitespace();
            let Some(name) = args.next() else {
                return Ok(Invocation::Plug);
            };
            let action = if name == "reload" {
                Action::Reload
            } else {
                Action::from_str(name, false)
                    .map_err(|_| anyhow::anyhow!("Unknown Plug action {name}"))?
            };
            let name = args.next().map(str::to_owned);
            ensure!(args.next().is_none(), "Expected :Plug <action> [name]");
            Invocation::Manage(action, name)
        }
        None => {
            config::command(command)?;
            Invocation::Command(command.to_string())
        }
    })
}

pub(super) fn complete(input: &mut String, registry: &Registry) {
    if let Some(query) = input.strip_prefix("help ") {
        if let Some(topic) = plug::help::completion(query) {
            *input = format!("help {topic}");
        }
        return;
    }
    let (base, partial) = input
        .rsplit_once(' ')
        .map_or(("", input.as_str()), |(left, right)| (left, right));
    let mut matches: Vec<&str> = match base {
        "" => commands(registry).map(|cmd| cmd.name).collect(),
        "Plug" => vec![
            "install", "update", "sync", "check", "clean", "restore", "rollback", "log", "reload",
            "health", "buffers",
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
