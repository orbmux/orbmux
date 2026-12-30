//! A new draft has a session and optional execution host, but no thread address.
use super::{
    Api, ClientWindow, CommandPicker, Config, Duration, HostAction, HostChoice, Instant, Key,
    KeyEvent, KeyModifiers, ParkDraft, Path, Provider, ProviderSettings, Result, Screen,
    agent_commands, commands,
};

pub(super) struct NewCommands {
    pub host: Option<String>,
    pub default_provider: Option<Provider>,
    settings: ProviderSettings,
    pub picker: CommandPicker,
}

impl NewCommands {
    fn load(
        &mut self,
        api: &Api<'_>,
        config: &Config,
        session: &str,
        directory: &Path,
        force: bool,
    ) {
        let Some(host) = &self.host else { return };
        // Discovery needs placement metadata only. Never transfer draft text or a derived title.
        let preview = ParkDraft {
            session: session.into(),
            session_name: None,
            name: "New thread".into(),
            directory: (host == config.host()).then(|| directory.to_owned()),
            provider_settings: self.settings.clone(),
            private_checkout: None,
            text: String::new(),
        };
        let mut request = api
            .post(agent_commands::PREVIEW_PATH)
            .query(&[("host", host)])
            .json(&preview)
            .timeout(agent_commands::TIMEOUT + Duration::from_secs(5));
        if force {
            request = request.header(reqwest::header::CACHE_CONTROL, "no-cache");
        }
        self.picker.refresh(request);
    }
}

pub(super) fn host_default(
    config: &Config,
    hosts: &[super::HostInfo],
    host: Option<&str>,
) -> Option<Provider> {
    match host {
        Some(name) if name != config.host() => {
            hosts.iter().find(|h| h.host == name)?.default_provider
        }
        Some(_) => Some(config.provider),
        None => config.children.is_empty().then_some(config.provider),
    }
}

impl ClientWindow {
    pub(super) async fn sync_commands(&mut self, api: &Api<'_>, config: &Config) -> bool {
        if let Screen::Thread(reader) = &mut self.screen {
            reader.sync_commands(api).await;
            return reader.view.selecting_command && reader.commands.loading();
        }
        let Screen::New {
            session,
            directory,
            draft,
            picker: None,
            confirmed_host,
            commands,
            ..
        } = &mut self.screen
        else {
            return false;
        };
        let text = draft.text();
        let (_, settings, suggested) = draft.placement();
        // A dashboard can suggest a remote host. Only discover or run commands
        // there after the operator has confirmed the choice for this draft.
        let host = if config.children.is_empty() {
            suggested.or_else(|| Some(config.host().into()))
        } else {
            suggested.filter(|name| Some(name) == confirmed_host.as_ref())
        };
        let default_provider = host_default(config, &self.hosts, host.as_deref());
        let provider = settings.provider.or(default_provider);
        let discover = matches!(provider, None | Some(Provider::Codex | Provider::Pi));
        if !commands::command_text(&text, discover) {
            *commands = None;
            return false;
        }
        // Replacing the picker aborts outstanding lookups, including a previous model's Pi RPC.
        if commands.as_ref().is_none_or(|c| {
            c.settings != settings || c.host != host || c.default_provider != default_provider
        }) {
            let context = agent_commands::CommandContext::draft(
                provider.unwrap_or_default(),
                directory.clone(),
                settings.model.clone(),
            );
            let mut menu = Box::new(NewCommands {
                host,
                default_provider,
                settings,
                picker: CommandPicker::new(Some(context.builtins(true)), Instant::now()),
            });
            if discover {
                menu.load(api, config, session, directory, false);
            }
            *commands = Some(menu);
        }
        let picker = &mut commands.as_mut().unwrap().picker;
        picker.update(&text, false).await;
        picker.loading()
    }

    pub(super) async fn new_command_key(
        &mut self,
        api: &Api<'_>,
        config: &Config,
        key: KeyEvent,
    ) -> Result<bool> {
        let Screen::New {
            session,
            draft,
            directory,
            commands: Some(menu),
            picker,
            confirmed_host,
            ..
        } = &mut self.screen
        else {
            return Ok(false);
        };
        if picker.is_some() || self.plug.composer_blocked() {
            return Ok(false);
        }
        let text = draft.text();
        if key.code == Key::Esc {
            if !draft.vim_escape() {
                draft.replace("");
                *confirmed_host = None;
            }
            return Ok(true);
        }
        if key.code == Key::Enter && key.modifiers.contains(KeyModifiers::ALT) {
            return Ok(false);
        }
        // A complete /cd already has a placement path, including host confirmation.
        if matches!(key.code, Key::Enter | Key::F(4 | 5))
            && text.strip_prefix("/cd").is_some_and(|tail| {
                tail.starts_with(char::is_whitespace) && !tail.trim().is_empty()
            })
        {
            return Ok(false);
        }
        if menu.host.is_none() {
            if matches!(key.code, Key::Enter | Key::Tab) {
                *picker = Some(HostChoice {
                    host: draft.placement().2.unwrap_or_else(|| config.host().into()),
                    action: HostAction::Commands,
                });
                self.refresh(api, config).await?;
                return Ok(true);
            }
            return Ok(matches!(key.code, Key::F(4 | 5)));
        }
        match menu.picker.key(&text, key).await? {
            commands::Choice::Ignore => return Ok(false),
            commands::Choice::Handled => {}
            commands::Choice::Edit(next) => draft.replace(&next),
            commands::Choice::Refresh => menu.load(api, config, session, directory, true),
            commands::Choice::Run(command) => {
                self.park(api, config, false, Some(command)).await?;
            }
        }
        Ok(true)
    }
}
