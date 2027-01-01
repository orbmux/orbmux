use crate::model::{Provider, Readings, State};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub const PATH: &str = "/commands";
pub const PREVIEW_PATH: &str = "/commands/preview";
pub const TIMEOUT: Duration = Duration::from_secs(20);

const DIRECTORY_COMMANDS: &[(&str, &str)] = &[
    (
        "cd",
        "Change this thread’s directory · first /cd sets a missing session default",
    ),
    (
        "session-dir",
        "Show or set the directory for new threads · /session-dir [path | --reset]",
    ),
    ("pwd", "Show the working directory on the execution host"),
    ("cwd", "Show the working directory (alias for /pwd)"),
];

pub fn directory_command(name: &str) -> bool {
    DIRECTORY_COMMANDS
        .iter()
        .any(|&(command, _)| command == name)
}

pub fn directory_argument(args: &str) -> Result<&Path> {
    let path = args.trim();
    let path = ['"', '\'']
        .into_iter()
        .find_map(|quote| path.strip_prefix(quote)?.strip_suffix(quote))
        .unwrap_or(path);
    ensure!(!path.is_empty(), "enter /cd followed by a directory");
    ensure!(
        !path.chars().any(char::is_control),
        "enter a single directory path"
    );
    Ok(Path::new(path))
}

#[derive(Deserialize, Serialize)]
pub struct Menu {
    pub provider: Provider,
    pub commands: Vec<Command>,
    /// Remaining catalog lifetime on the execution host. Older orbs omit this field.
    #[serde(default)]
    pub cache_for_ms: u64,
    #[serde(skip)]
    pub fast_tier: Option<String>,
}

impl Menu {
    pub fn new(provider: Provider, mut commands: Vec<Command>, fast_tier: Option<String>) -> Self {
        commands.retain(|c| !directory_command(&c.name));
        commands.extend(
            DIRECTORY_COMMANDS
                .iter()
                .map(|&(name, description)| Command {
                    name: name.into(),
                    description: description.into(),
                    choices: None,
                    current: None,
                }),
        );
        Self {
            provider,
            commands,
            cache_for_ms: 0,
            fast_tier,
        }
    }

    pub fn directory_only(provider: Provider) -> Self {
        Self::new(provider, vec![], None)
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Command {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Settings offer a closed set of arguments. Other commands can accept free text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Invocation {
    pub provider: Provider,
    pub name: String,
    pub arguments: String,
}

impl Invocation {
    pub fn text(&self) -> String {
        if self.arguments.is_empty() {
            format!("/{}", self.name)
        } else {
            format!("/{} {}", self.name, self.arguments)
        }
    }
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.chars().any(|c| c.is_whitespace() || c.is_control())
}

#[derive(PartialEq)]
pub struct CommandContext {
    pub provider: Provider,
    pub directory: PathBuf,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub plan_mode: Option<bool>,
    pub service_tier: Option<String>,
}

impl CommandContext {
    pub fn draft(provider: Provider, directory: PathBuf, model: Option<String>) -> Self {
        Self {
            provider,
            directory,
            model,
            effort: None,
            plan_mode: None,
            service_tier: None,
        }
    }

    pub fn new(state: &State, default: Provider) -> Self {
        let provider = state.provider_settings.provider.unwrap_or(default);
        let same_provider = state.provider_adapter == Some(provider)
            || (state.provider_adapter.is_none()
                && state.provider.as_deref() == Some(provider.label()));
        let readings = same_provider.then_some(&state.readings);
        let model = state.provider_settings.model.clone().or_else(|| {
            readings
                .filter(|_| provider == Provider::Codex)
                .and_then(|r| r.model.clone())
        });
        let effort = state.codex_effort.clone().or_else(|| {
            readings
                .filter(|r| r.model == model)
                .and_then(|r| r.effort.clone())
        });
        Self {
            provider,
            directory: state.context.directory.clone(),
            model,
            effort,
            plan_mode: state.codex_plan_mode,
            service_tier: state.codex_service_tier.clone(),
        }
    }

    /// Show the next turn's settings alongside the last reported context usage.
    pub fn apply_codex_settings(&self, readings: &mut Readings) {
        if self.provider == Provider::Codex {
            readings.model.clone_from(&self.model);
            readings.effort.clone_from(&self.effort);
        }
    }
}

const COMMANDS: &[(&str, &str)] = &[
    ("status", "Show this thread’s settings and context usage"),
    (
        "plan",
        "Enable plan mode, add a planning prompt, or type off",
    ),
    (
        "review",
        "Review changes, a base branch, a commit, or custom instructions",
    ),
    ("compact", "Compact this conversation’s context"),
    (
        "diff",
        "View staged and unstaged changes and untracked files",
    ),
    (
        "skills",
        "Browse skills or use /skills NAME with an optional prompt",
    ),
    ("mcp", "List MCP servers, or add verbose to see their tools"),
    ("plugins", "List installed Codex plugins"),
    ("apps", "List installed Codex apps and their availability"),
    (
        "init",
        "Ask Codex to create or update this project’s AGENTS.md",
    ),
    ("rename", "Rename this Orbmux thread"),
    (
        "native",
        "Show how to open this session in Codex’s full terminal menu",
    ),
];

impl CommandContext {
    pub fn needs_codex_defaults(&self) -> bool {
        self.model.is_none() || self.effort.is_none() || self.service_tier.is_none()
    }

    pub fn builtins(&self, available: bool) -> Menu {
        if !available || self.provider != Provider::Codex {
            return Menu::directory_only(self.provider);
        }
        self.codex_menu(self.model.clone(), vec![], None, vec![], None, None)
    }
    pub fn codex_menu(
        &self,
        model: Option<String>,
        choices: Vec<String>,
        effort: Option<String>,
        efforts: Vec<String>,
        fast_tier: Option<String>,
        fast: Option<bool>,
    ) -> Menu {
        let mut commands = vec![
            Command {
                name: "effort".into(),
                description: "Set reasoning effort for this thread".into(),
                choices: Some(efforts),
                current: effort,
            },
            Command {
                name: "model".into(),
                description: "Choose this thread’s Codex model".into(),
                choices: Some(choices),
                current: model,
            },
        ];

        if fast_tier.is_some() {
            commands.push(Command {
                name: "fast".into(),
                description: "Use the model’s Fast service tier".into(),
                choices: Some(vec!["on".into(), "off".into()]),
                current: fast.map(|enabled| if enabled { "on" } else { "off" }.into()),
            });
        }
        commands.extend(COMMANDS.iter().map(|&(name, description)| Command {
            name: name.into(),
            description: description.into(),
            choices: None,
            current: (name == "plan").then(|| {
                if self.plan_mode == Some(true) {
                    "on"
                } else {
                    "off"
                }
                .into()
            }),
        }));
        Menu::new(Provider::Codex, commands, fast_tier)
    }
}
