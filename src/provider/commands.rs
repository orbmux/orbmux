//! Discover commands with the selected adapter in the thread's working directory.
mod cache;
mod codex;
mod models;
use super::{codex::Connection, pi};
use crate::{
    model::{Provider, State, UserCommand},
    runtime::Runtime,
    worktrees::feature::{ThreadDirectory, saved_checkout},
};
use anyhow::{Context, Result, bail, ensure};
pub(crate) use cache::CommandCache;
pub(super) use codex::skills;

pub use orbmux_protocol::protocol::commands::*;

impl Runtime {
    // Resolve against the execution host even when the previous checkout is gone.
    async fn invoke_directory(&self, key: &str, invocation: &Invocation) -> Result<String> {
        let validate = |state: &State| -> Result<()> {
            ensure!(
                state
                    .provider_settings
                    .provider
                    .unwrap_or(self.config.provider)
                    == invocation.provider,
                "reopen /commands to use the thread’s new provider"
            );
            ensure!(
                invocation.name != "cd" || state.active.is_none(),
                "wait for the current turn to finish before using /cd"
            );
            Ok(())
        };
        let host = self.config.host();
        let (base, session) = {
            let threads = self.lock();
            let catalog = &threads.store.data;
            let state = catalog.thread(key)?;
            validate(state)?;
            let session = state.feature_key();
            if invocation.name == "session-dir" && invocation.arguments.trim().is_empty() {
                let path = catalog
                    .session(&session)?
                    .starting_directory(host)
                    .unwrap_or(&self.config.workspace);
                return Ok(format!("Session directory · {}", path.display()));
            }
            (state.context.directory.clone(), session)
        };
        if matches!(invocation.name.as_str(), "pwd" | "cwd") {
            ensure!(
                invocation.arguments.trim().is_empty(),
                "/{} takes no arguments",
                invocation.name
            );
            return Ok(base.display().to_string());
        }
        let reset = invocation.name == "session-dir" && invocation.arguments.trim() == "--reset";
        let directory = if reset {
            None
        } else {
            let path = directory_argument(&invocation.arguments)?;
            Some(ThreadDirectory::resolve_async(&base, path).await?)
        };
        self.lock().store.edit(|catalog| {
            let state = catalog.thread(key)?;
            validate(state)?;
            ensure!(
                state.context.directory == base,
                "thread directory changed, retry /{}",
                invocation.name
            );
            if invocation.name == "session-dir" {
                let updated = catalog.set_session_directory(&session, host, directory)?;
                let path = updated
                    .starting_directory(host)
                    .unwrap_or(&self.config.workspace);
                Ok(format!("Session directory · {}", path.display()))
            } else {
                let directory = directory.context("enter /cd followed by a directory")?;
                let notice = format!("Working directory · {}", directory.path.display());
                catalog.change_directory(key, directory)?;
                Ok(notice)
            }
        })
    }

    async fn command_context(&self, key: &str) -> Result<CommandContext> {
        let (context, root) = {
            let threads = self.lock();
            let catalog = &threads.store.data;
            (
                CommandContext::new(catalog.thread(key)?, self.config.provider),
                catalog.checkout_root(key).cloned(),
            )
        };
        if let Some(root) = root {
            let directory = context.directory.clone();
            tokio::task::spawn_blocking(move || saved_checkout(&directory, &root)).await??;
        }
        Ok(context)
    }

    pub(crate) async fn command_menu(
        &self,
        context: &CommandContext,
        refresh: bool,
    ) -> Result<Menu> {
        let argv = self.config.worker_for(context.provider)?;
        tokio::time::timeout(TIMEOUT, self.command_cache.menu(context, &argv, refresh))
            .await
            .with_context(|| format!("timed out loading {} commands", context.provider.label()))?
            .map_err(|error| {
                anyhow::anyhow!(
                    "{} commands unavailable · {error:#}",
                    context.provider.label()
                )
            })
    }

    pub async fn list_commands(&self, key: &str, refresh: bool) -> Result<Menu> {
        self.command_menu(&self.command_context(key).await?, refresh)
            .await
    }

    pub async fn invoke_command(&self, key: &str, invocation: Invocation) -> Result<String> {
        ensure!(valid_name(&invocation.name), "enter a command name");
        if directory_command(&invocation.name) {
            return self.invoke_directory(key, &invocation).await;
        }
        if invocation.provider == Provider::Pi {
            let text = invocation.text();
            // The supervised Pi process validates the name against its own live registry
            // immediately before invocation, including commands queued behind another turn.
            return self.lock().store.edit_thread(key, |state| {
                ensure!(
                    state
                        .provider_settings
                        .provider
                        .unwrap_or(self.config.provider)
                        == Provider::Pi,
                    "reopen /commands to use the thread’s new provider"
                );
                ensure!(
                    state.summary().pending_request.is_none(),
                    "answer the pending request before running a Pi command"
                );
                state.queue_user_input(text, Some(UserCommand::Pi))?;
                state.provider_settings.provider = Some(Provider::Pi);
                Ok(format!("Queued Pi command /{}", invocation.name))
            });
        }
        ensure!(
            invocation.provider == Provider::Codex,
            "this worker has no command menu"
        );
        let context = self.command_context(key).await?;
        ensure!(
            context.provider == invocation.provider,
            "reopen /commands to use the thread’s new provider"
        );
        if !matches!(invocation.name.as_str(), "effort" | "model" | "fast") {
            return self.invoke_codex_action(key, &context, &invocation).await;
        }
        let menu = self.command_menu(&context, false).await?;
        let command = menu
            .commands
            .iter()
            .find(|c| c.name == invocation.name)
            .with_context(|| {
                format!(
                    "Unknown {} command /{}",
                    menu.provider.label(),
                    invocation.name
                )
            })?;
        if let Some(choices) = &command.choices {
            ensure!(
                choices.contains(&invocation.arguments),
                "choose an available value for /{}",
                command.name
            );
        }
        self.lock().store.edit_thread(key, |state| {
            ensure!(
                CommandContext::new(state, self.config.provider) == context,
                "reopen /commands to use the updated thread settings"
            );
            match command.name.as_str() {
                "effort" => state.codex_effort = Some(invocation.arguments.clone()),
                "model" => {
                    if command.current.as_deref() != Some(&invocation.arguments) {
                        state.codex_effort = None;
                        if state.codex_service_tier.is_some() {
                            state.codex_service_tier = Some("default".into());
                        }
                    }
                    state.provider_settings.model = Some(invocation.arguments.clone());
                }
                "fast" => {
                    state.codex_service_tier = if invocation.arguments == "on" {
                        menu.fast_tier.clone()
                    } else {
                        Some("default".into())
                    }
                }
                _ => bail!("unknown Codex setting"),
            }
            state.provider_settings.provider = Some(Provider::Codex);
            Ok(format!(
                "Next Codex turn · {} {}",
                command.name, invocation.arguments
            ))
        })
    }
}
