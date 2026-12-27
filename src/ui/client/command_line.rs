use super::{Settings, plug, terminal};
use crate::model::lifecycle::Status;
use crate::plugins::{
    BUNDLED_COMPOSER_ID, BUNDLED_DASHBOARD_ID, BUNDLED_READER_ID,
    config::{self, Builtin, TabAction, WindowAction},
    graph::Source,
    manager::{Action, explain},
    runtime::{Binding, Message, Navigation, Registry},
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
            Builtin::CheckHealth => "check plugin approvals, registrations and tools",
            Builtin::Commands => "search and run commands",
            Builtin::Drafts => "review private drafts",
            Builtin::DraftDiscard => "confirm discarding the current draft",
            Builtin::Help => "search offline plugin help",
            Builtin::Inspect => "inspect this window's mappings and handlers",
            Builtin::LuaEval => "evaluate Lua with :lua =expression or :lua chunk",
            Builtin::LuaScratch => "open a Lua scratch buffer or attach with :Lua NAME",
            Builtin::Messages => "filter plugin logs and failures",
            Builtin::NextWaiting => "next thread waiting for you",
            Builtin::Plug => "manage client plugins",
            Builtin::Tab => "create, rename, select, cycle, resume or close a tab",
            Builtin::ThreadNew => "open the new thread composer",
            Builtin::Window => "focus, split, resize, pin, zoom or close a window",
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
            || registry.tabs.keys.contains_key(lhs)
            || registry
                .layout
                .as_ref()
                .is_some_and(|layout| layout.keys.contains_key(lhs))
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Lua<'a> {
    Eval(&'a str),
    Attach(&'a str),
    Scratch,
    Reset,
}

pub(super) enum Invocation<'a> {
    Buffers,
    Drafts,
    DraftDiscard,
    Commands,
    Help(&'a str),
    Inspect,
    Lua(Lua<'a>),
    Messages(MessageFilter),
    Navigate(Navigation),
    Tab(TabAction),
    Window(WindowAction),
    Plug,
    Dev(String, bool),
    Manage(Action, Option<String>),
    Previews(&'a str),
    Revoke(&'a str),
    ReaderGrant(&'a str),
    ReaderRevoke(&'a str),
    DraftGrant(&'a str),
    DraftRevoke(&'a str),
    Storage(&'a str),
    CloseStorage,
    Command(String),
}

#[derive(Default)]
pub(super) struct MessageFilter {
    plugin: Option<String>,
    level: Option<String>,
    source: Option<String>,
}

const LEVELS: [&str; 4] = ["debug", "info", "warn", "error"];

impl MessageFilter {
    fn parse(tail: &str) -> Result<Self> {
        let usage = "Expected :Messages [plugin=NAME] [level=debug|info|warn|error] [source=TEXT]";
        let mut filter = Self::default();
        for item in shlex::split(tail).ok_or_else(|| anyhow::anyhow!(usage))? {
            let Some((key, value)) = item.split_once('=') else {
                anyhow::bail!(usage)
            };
            ensure!(
                !value.trim().is_empty() && !value.contains(char::is_control),
                usage
            );
            let slot = match key {
                "plugin"
                    if config::valid_owner(value)
                        || matches!(
                            value,
                            BUNDLED_DASHBOARD_ID | BUNDLED_READER_ID | BUNDLED_COMPOSER_ID
                        ) =>
                {
                    &mut filter.plugin
                }
                "level" if LEVELS.contains(&value) => &mut filter.level,
                "source" => &mut filter.source,
                _ => anyhow::bail!(usage),
            };
            ensure!(slot.replace(value.to_owned()).is_none(), usage);
        }
        Ok(filter)
    }

    pub fn matches(&self, message: &Message) -> bool {
        self.plugin.as_ref().is_none_or(|v| *v == message.owner)
            && self.level.as_ref().is_none_or(|v| *v == message.level)
            && self
                .source
                .as_ref()
                .is_none_or(|v| message.source.contains(v))
    }
}

pub(super) fn parse(input: &str) -> Result<Invocation<'_>> {
    // Keep source intact after the command separator, including string
    // literals, trailing whitespace and Lua comments.
    let raw = input.trim_start();
    let input = raw.trim_end();
    ensure!(!input.is_empty(), "Enter a command");
    let (command, tail) = input.split_once(char::is_whitespace).unwrap_or((input, ""));
    let builtin = Builtin::find(command);
    ensure!(
        tail.is_empty()
            || matches!(
                builtin,
                Some(
                    Builtin::Plug
                        | Builtin::Help
                        | Builtin::Tab
                        | Builtin::Window
                        | Builtin::LuaEval
                        | Builtin::LuaScratch
                        | Builtin::Messages
                )
            ),
        "Commands do not take arguments"
    );
    Ok(match builtin {
        Some(Builtin::CheckHealth) => Invocation::Manage(Action::Health, None),
        Some(Builtin::Commands) => Invocation::Commands,
        Some(Builtin::Drafts) => Invocation::Drafts,
        Some(Builtin::DraftDiscard) => Invocation::DraftDiscard,
        Some(Builtin::Help) => Invocation::Help(tail.trim_start()),
        Some(Builtin::Inspect) => Invocation::Inspect,
        Some(Builtin::LuaEval) => {
            let Some((_, source)) = raw.split_once(char::is_whitespace) else {
                anyhow::bail!("Expected :lua =expression or :lua chunk")
            };
            ensure!(
                !source.trim().is_empty(),
                "Expected :lua =expression or :lua chunk"
            );
            Invocation::Lua(Lua::Eval(source))
        }
        Some(Builtin::LuaScratch) => Invocation::Lua(match tail.trim() {
            "" => Lua::Scratch,
            "reset" => Lua::Reset,
            name if config::valid_plugin_name(name) => Lua::Attach(name),
            _ => anyhow::bail!("Expected :Lua, :Lua NAME or :Lua reset"),
        }),
        Some(Builtin::Messages) => Invocation::Messages(MessageFilter::parse(tail)?),
        Some(Builtin::NextWaiting) => {
            Invocation::Navigate(Navigation::NextThread(Status::WaitingForYou))
        }
        Some(Builtin::ThreadNew) => Invocation::Navigate(Navigation::Compose),
        Some(Builtin::Tab) if tail.is_empty() => Invocation::Help("tabs"),
        Some(Builtin::Tab) => Invocation::Tab(TabAction::parse(tail)?),
        Some(Builtin::Window) if tail.is_empty() => Invocation::Help("windows"),
        Some(Builtin::Window) => Invocation::Window(WindowAction::parse(tail)?),
        Some(Builtin::Plug) if tail.trim() == "buffers" => Invocation::Buffers,
        Some(Builtin::Plug) => {
            let (action, plugin) = tail
                .trim()
                .split_once(char::is_whitespace)
                .unwrap_or((tail.trim(), ""));
            match action {
                "storage" => return Ok(Invocation::Storage(plugin.trim_start())),
                "unstorage" if plugin.trim().is_empty() => return Ok(Invocation::CloseStorage),
                "dev" => {
                    let mut args = plugin.split_whitespace();
                    let name = args.next().unwrap_or_default();
                    let mode = args.next();
                    ensure!(
                        config::valid_plugin_name(name)
                            && matches!(mode, None | Some("off"))
                            && args.next().is_none(),
                        "Expected :Plug dev NAME [off]"
                    );
                    return Ok(Invocation::Dev(name.to_owned(), mode.is_none()));
                }
                "previews" => return Ok(Invocation::Previews(plugin.trim_start())),
                "revoke" => return Ok(Invocation::Revoke(plugin.trim_start())),
                "reader" => return Ok(Invocation::ReaderGrant(plugin.trim_start())),
                "unreader" => return Ok(Invocation::ReaderRevoke(plugin.trim_start())),
                "draft" => return Ok(Invocation::DraftGrant(plugin.trim_start())),
                "undraft" => return Ok(Invocation::DraftRevoke(plugin.trim_start())),
                _ => {}
            }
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
            if action == Action::Follow {
                ensure!(
                    name.as_deref().is_some_and(config::valid_plugin_name) && args.next().is_none(),
                    "Expected :Plug follow NAME"
                );
            } else {
                ensure!(args.next().is_none(), "Expected :Plug <action> [name]");
            }
            ensure!(
                action != Action::Explain || name.is_some(),
                "Expected :Plug explain NAME"
            );
            Invocation::Manage(action, name)
        }
        None => {
            config::command(command)?;
            Invocation::Command(command.to_string())
        }
    })
}

pub(super) fn complete<'a>(
    input: &mut String,
    registry: &'a Registry,
    tabs: impl Iterator<Item = &'a str>,
) {
    if let Some(query) = input.strip_prefix("help ") {
        if let Some(topic) = plug::help::completion(query) {
            *input = format!("help {topic}");
        }
        return;
    }
    let (base, partial) = input
        .rsplit_once(' ')
        .map_or(("", input.as_str()), |(left, right)| (left, right));
    let message_options;
    let mut matches: Vec<&str> = match base {
        "" => commands(registry).map(|cmd| cmd.name).collect(),
        "Lua" => std::iter::once("reset")
            .chain(registry.watching.iter().map(String::as_str))
            .collect(),
        _ if base.split_whitespace().next() == Some("Messages") => {
            message_options = if partial.starts_with("plugin=") {
                registry
                    .loaded
                    .keys()
                    .map(|name| format!("plugin={}", shlex::try_quote(name).unwrap_or_default()))
                    .chain(std::iter::once("plugin=client".into()))
                    .collect::<Vec<_>>()
            } else if partial.starts_with("level=") {
                LEVELS.map(|level| format!("level={level}")).into()
            } else {
                ["level=", "plugin=", "source="]
                    .into_iter()
                    .filter(|key| !base.split_whitespace().any(|arg| arg.starts_with(key)))
                    .map(str::to_owned)
                    .collect()
            };
            message_options.iter().map(String::as_str).collect()
        }
        "Tab" => vec!["new", "rename", "select", "next", "prev", "resume", "close"],
        "Tab select" => tabs.collect(),
        "Window" => vec![
            "focus", "split", "vsplit", "resize", "pin", "unpin", "zoom", "close",
        ],
        "Window resize" => vec!["width", "height"],
        "Window focus" => {
            let mut names = vec!["next", "left", "right", "up", "down"];
            if let Some(layout) = &registry.layout {
                names.extend(layout.windows().into_iter().map(|(name, _)| name));
            }
            names
        }
        "Plug" => vec![
            "install",
            "update",
            "follow",
            "sync",
            "check",
            "clean",
            "restore",
            "rollback",
            "log",
            "reload",
            "dev",
            "health",
            "explain",
            "buffers",
            "previews",
            "revoke",
            "draft",
            "undraft",
            "reader",
            "unreader",
            "storage",
            "unstorage",
        ],
        "Plug follow" => registry
            .graph
            .nodes
            .iter()
            .filter(|node| {
                explain::tracking(&registry.graph, &registry.lock, node)
                    .is_some_and(|mode| mode.can_follow)
            })
            .map(|node| node.name.as_str())
            .collect(),
        _ if base.starts_with("Plug follow ") => return,
        "Plug dev" => registry
            .graph
            .nodes
            .iter()
            .filter(|n| n.enabled && n.error.is_none() && matches!(n.source, Source::Local(_)))
            .map(|n| n.name.as_str())
            .collect(),
        _ if base
            .strip_prefix("Plug dev ")
            .is_some_and(config::valid_plugin_name) =>
        {
            vec!["off"]
        }
        "Plug reader" | "Plug unreader" => registry
            .reader
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .filter(|choice| registry.loaded.contains_key(&choice.plugin))
            .map(|choice| vec![choice.plugin.as_str()])
            .unwrap_or_default(),
        "Plug draft" | "Plug undraft" | "Plug storage" => {
            registry.loaded.keys().map(String::as_str).collect()
        }
        "Plug previews" | "Plug revoke" => registry
            .previews
            .iter()
            .filter(|(_, access)| access.granted() == (base == "Plug revoke") && !access.retired())
            .map(|(name, _)| name.as_str())
            .collect(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lua_commands_reserve_and_complete_both_exact_spellings() {
        let registry = Registry::default();
        for (prefix, expected) in [("lu", "lua"), ("Lu", "Lua"), ("Lua re", "Lua reset")] {
            let mut input = prefix.into();
            complete(&mut input, &registry, std::iter::empty());
            assert_eq!(input, expected);
        }
        for reserved in ["Lua", "lua"] {
            assert!(config::command(reserved).is_err());
            assert!(commands(&registry).any(|c| c.name == reserved && c.source == "built-in"));
        }
        assert!(parse("lua =orb.api_version").is_ok());
        assert!(parse("lua print('literal  spaces')").is_ok());
        assert!(parse("Lua").is_ok());
        assert!(parse("Lua reset").is_ok());
        assert!(parse("Lua board").is_ok());
        assert!(parse("Lua Local-v2.orbmux").is_ok());
        let mut registry = Registry::default();
        registry.watching.insert("Local-v2.orbmux".into());
        let mut input = "Lua Loc".to_owned();
        complete(&mut input, &registry, std::iter::empty());
        assert_eq!(input, "Lua Local-v2.orbmux");
        assert!(matches!(
            parse("  lua   print('x  y') -- z  "),
            Ok(Invocation::Lua(Lua::Eval("  print('x  y') -- z  ")))
        ));
        for bad in [
            "Lua print(1)",
            "Lua reset more",
            "Lua ../board",
            "Lua board other",
            "lua ",
            "LUA =1",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(matches!(parse("LUA"), Ok(Invocation::Command(n)) if n == "LUA"));
    }

    #[test]
    fn diagnostics_are_reserved_complete_and_validate_filters() {
        for (start, name) in [("Ins", "Inspect"), ("Mess", "Messages")] {
            assert!(config::command(name).is_err());
            let mut input = start.to_owned();
            complete(&mut input, &Registry::default(), std::iter::empty());
            assert_eq!(input, name);
        }
        assert!(parse("Inspect").is_ok());
        assert!(parse("Messages plugin=board level=warn source=board.lua").is_ok());
        for line in [
            "Inspect extra",
            "Messages token=secret",
            "Messages level=fatal",
            "Messages level=warn level=error",
            "Messages source=",
            "Messages plugin=..",
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
        let mut input = "Messages source=worker level=wa".to_owned();
        complete(&mut input, &Registry::default(), std::iter::empty());
        assert_eq!(input, "Messages source=worker level=warn");
    }

    #[test]
    fn dev_accepts_a_plugin_name_and_optional_off() {
        assert!(
            matches!(parse("Plug dev board.orbmux"), Ok(Invocation::Dev(name, true)) if name == "board.orbmux")
        );
        assert!(
            matches!(parse("Plug dev  .my-board  off"), Ok(Invocation::Dev(name, false)) if name == ".my-board")
        );
        for input in [
            "Plug dev",
            "Plug dev ../board",
            "Plug dev board on",
            "Plug dev board off extra",
        ] {
            assert!(parse(input).is_err(), "{input}");
        }
    }

    #[test]
    fn follow_completes_the_command_and_requires_one_plugin_name() {
        let mut input = "Plug fo".to_owned();
        complete(&mut input, &Registry::default(), std::iter::empty());
        assert_eq!(input, "Plug follow");
        assert!(matches!(
            parse("Plug follow  cards.orbmux"),
            Ok(Invocation::Manage(Action::Follow, Some(name))) if name == "cards.orbmux"
        ));
        for line in [
            "Plug follow",
            "Plug follow ../cards",
            "Plug follow cards other",
        ] {
            assert!(
                matches!(parse(line), Err(e) if e.to_string().contains(":Plug follow NAME")),
                "{line}"
            );
        }
        assert_eq!(plug::help::completion("Plug fo"), Some("follow"));
    }

    #[test]
    fn explain_completes_all_plugins_and_dev_only_local_plugins_and_off() -> Result<()> {
        use crate::plugins::{graph, paths::Roots};
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().to_owned(),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        std::fs::write(
            roots.config.join("init.lua"),
            r#"require('plug').setup({
                { dir = 'columns.orbmux', name = 'columns' },
                { dir = 'cold', enabled = false },
                'alice/colors',
            })"#,
        )?;
        let registry = Registry {
            graph: graph::resolve(&config::read(&roots)?),
            ..Registry::default()
        };
        for (start, expected) in [
            ("Plug ex", "Plug explain"),
            ("Plug explain colu", "Plug explain columns"),
            ("Plug explain cold", "Plug explain cold"),
            ("Plug explain colo", "Plug explain colors"),
            ("Plug de", "Plug dev"),
            ("Plug dev co", "Plug dev columns"),
            ("Plug dev columns o", "Plug dev columns off"),
        ] {
            let mut input = start.to_owned();
            complete(&mut input, &registry, std::iter::empty());
            assert_eq!(input, expected);
        }
        Ok(())
    }

    #[test]
    fn tab_bindings_hide_only_conflicting_plugin_shortcuts() {
        let mut registry = Registry::default();
        let settings = Settings::default();
        for key in ["<prefix>T", "<prefix>U"] {
            registry.keys.insert(
                key.to_string(),
                Binding {
                    owner: "tools.lua".into(),
                    desc: "Run tools".into(),
                    target: None,
                },
            );
        }
        registry
            .tabs
            .keys
            .insert("<prefix>T".into(), TabAction::Next);
        let hints = shortcuts(&registry, Some(&settings))
            .map(|(key, _)| key)
            .collect::<Vec<_>>();
        assert_eq!(hints, ["Ctrl+b U"]);
    }

    #[test]
    fn tab_actions_are_discoverable_and_validate_arguments() {
        let registry = Registry::default();
        let mut line = "Tab se".to_owned();
        complete(&mut line, &registry, std::iter::empty());
        assert_eq!(line, "Tab select");
        assert!(matches!(parse("Tab"), Ok(Invocation::Help("tabs"))));
        for action in [
            "new",
            "new review",
            "rename docs",
            "select review",
            "next",
            "prev",
            "resume",
            "close",
        ] {
            assert!(
                matches!(parse(&format!("Tab {action}")), Ok(Invocation::Tab(_))),
                "{action}"
            );
        }
        for action in [
            "select",
            "rename",
            "rename one two",
            "select ../bad",
            "next 2",
            "close extra",
        ] {
            assert!(parse(&format!("Tab {action}")).is_err(), "{action}");
        }
    }
}
