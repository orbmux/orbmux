//! Draft calls run in their own Lua state, loaded from the reviewed bytes.
//! This state never publishes registrations, panels, events or diagnostics.
use super::{Action, Identity, Plugin, Reply, Route, Source, Worker, draft_api, lua, store, trust};
use anyhow::{Context, Result, ensure};
use std::{
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Permissions {
    pub read: bool,
    pub edit: bool,
    pub submit: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Review {
    pub name: String,
    pub sources: Vec<String>,
    generation: u64,
    pub(super) order: usize,
}

pub(crate) struct Grant {
    pub review: Review,
    pub permissions: Permissions,
    live: AtomicBool,
}

impl Grant {
    pub fn new(review: Review, permissions: Permissions) -> Arc<Self> {
        Arc::new(Self {
            review,
            permissions,
            live: AtomicBool::new(true),
        })
    }

    pub fn revoke(&self) {
        self.live.store(false, Ordering::Release);
    }

    pub fn active(&self) -> bool {
        self.live.load(Ordering::Acquire)
    }
}

pub(crate) struct Input {
    pub valid: Arc<AtomicBool>,
    pub text: Option<String>,
    pub selection: Option<Range<usize>>,
    pub edit: bool,
    pub submit: bool,
}

#[derive(Default)]
pub(crate) struct Output {
    pub edits: Vec<(Range<usize>, String)>,
    pub selection: Option<Range<usize>>,
    pub submit: bool,
}

pub(crate) enum Invocation {
    Command(String),
    Key(String),
}

pub(crate) enum Job {
    Review(String),
    Invoke(Arc<Grant>, Invocation, Input),
    Verify(Arc<Grant>, Arc<AtomicBool>),
}

pub(crate) enum Response {
    Review(Result<Review, &'static str>),
    Finished(Arc<AtomicBool>, Result<Output, &'static str>),
    Verified(Arc<AtomicBool>),
}

impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Private draft response")
    }
}

pub(super) struct Private {
    pub(super) grant: Arc<Grant>,
    plugin: Plugin,
}

pub(super) fn private_vm() -> Result<mlua::Lua> {
    let vm = lua::restricted()?;
    // Lua 5.1 shares the process RNG across VMs. Remove access before
    // entry points or modules can retain a reference to either function.
    let math = vm.globals().get::<mlua::Table>("math")?;
    math.raw_remove("random")?;
    math.raw_remove("randomseed")?;
    Ok(vm)
}

impl Worker {
    pub(super) fn retire_drafts(&mut self, reload: bool) {
        self.private.retain(|name, state| {
            if reload || !self.info.loaded.contains_key(name) {
                state.grant.revoke();
            }
            state.grant.active()
        });
    }

    pub(super) fn private_identity(
        &self,
        name: &str,
    ) -> Result<(Review, Vec<super::source::SourceRoot>)> {
        let owner = self.instances.entries.get(name).context("missing plugin")?;
        let plugin = owner.plugin.as_ref().context("plugin not loaded")?;
        let (roots, sources) = self.instances.draft_sources(name)?;
        for id in std::iter::once(name).chain(owner.node.dependencies.iter().map(String::as_str)) {
            let entry = &self.instances.entries[id];
            let identity = match entry.buffer_source() {
                Source::Bundled => anyhow::bail!("bundled plugin does not request private access"),
                Source::Personal(_) => continue,
                Source::Local(path) => Identity::Local(path),
                Source::Git(source) => {
                    let lock = store::read(&self.roots)?;
                    let saved = self.info.lock.plugins.get(id).context("missing version")?;
                    ensure!(
                        lock.plugins.get(id) == Some(saved)
                            && entry.commit() == Some(saved.commit.as_str()),
                        "plugin version changed"
                    );
                    Identity::Git {
                        source,
                        commit: saved.commit.clone(),
                    }
                }
            };
            ensure!(trust::approved(&self.roots, &identity)?, "approval changed");
        }
        Ok((
            Review {
                name: name.into(),
                sources,
                generation: self.info.generation,
                order: plugin.order,
            },
            roots,
        ))
    }

    pub(super) fn draft_job(&mut self, route: Route, job: Job) {
        let response = match job {
            Job::Review(name) => Response::Review(
                self.private_identity(&name)
                    .map(|(review, _)| review)
                    .map_err(|_| "Draft source unavailable · load or reload the plugin first"),
            ),
            Job::Invoke(grant, invocation, input) => {
                let valid = input.valid.clone();
                let result = self.draft_call(&grant, invocation, input);
                // No Lua failure, payload, callback arguments or stack trace
                // may cross this boundary, even on a later invocation.
                let message = if grant.active() {
                    "Private draft callback failed"
                } else {
                    "Draft access expired · review the plugin again"
                };
                if result.is_err() {
                    self.errors
                        .messages
                        .failure(&grant.review.name, "draft", message);
                }
                Response::Finished(valid, result.map_err(|_| message))
            }
            Job::Verify(grant, valid) => {
                // The client has just refreshed the original target. The
                // files or trust decision could have changed during that I/O.
                if valid.load(Ordering::Acquire)
                    && grant.active()
                    && !self
                        .private_identity(&grant.review.name)
                        .is_ok_and(|(review, _)| review == grant.review)
                {
                    grant.revoke();
                }
                Response::Verified(valid)
            }
        };
        self.retire_drafts(false);
        let _ = self.tx.send(Reply::Draft(route, Box::new(response)));
    }

    fn draft_call(
        &mut self,
        grant: &Arc<Grant>,
        invocation: Invocation,
        input: Input,
    ) -> Result<Output> {
        let name = &grant.review.name;
        let valid = input.valid.clone();
        let rights = grant.permissions;
        ensure!(
            valid.load(Ordering::Acquire)
                && (rights.read || (input.text.is_none() && input.selection.is_none()))
                && (!input.edit || rights.edit)
                && (!input.submit || rights.submit),
            "invalid grant"
        );
        ensure!(grant.active(), "revoked");
        let Some((_, roots)) = self
            .private_identity(name)
            .ok()
            .filter(|(review, _)| review == &grant.review)
        else {
            grant.revoke();
            anyhow::bail!("source changed");
        };
        if self
            .private
            .get(name)
            .is_none_or(|p| !Arc::ptr_eq(&p.grant, grant))
        {
            let plugin = Plugin::load_with(
                &self.instances.entries[name].node,
                roots,
                grant.review.order,
                private_vm,
            )?;
            self.private.insert(
                name.clone(),
                Private {
                    grant: grant.clone(),
                    plugin,
                },
            );
        }
        let p = &self.private[name].plugin;
        let callback = match invocation {
            Invocation::Command(command) => {
                ensure!(
                    self.info
                        .commands
                        .get(&command)
                        .is_some_and(|b| &b.owner == name),
                    "wrong owner"
                );
                &p.registrations
                    .commands
                    .get(&command)
                    .context("missing callback")?
                    .0
            }
            Invocation::Key(lhs) => {
                ensure!(
                    self.info.keys.get(&lhs).is_some_and(|b| &b.owner == name),
                    "wrong owner"
                );
                let Some((Action::Call(callback), _)) = p.registrations.keys.get(&lhs) else {
                    anyhow::bail!("expected direct callback")
                };
                callback
            }
        };
        // No general Request, buffers::Declarations or connections::Outbox.
        // The only result a private VM can return is a typed draft operation.
        lua::reset_budget(&p.lua)?;
        let result = draft_api::run(&p.lua, input, || {
            callback.function.call::<()>(())?;
            lua::check_budget(&p.lua)
        });
        ensure!(valid.load(Ordering::Acquire), "scope changed");
        result
    }
}
