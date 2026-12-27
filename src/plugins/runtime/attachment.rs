//! OrbAttached is a foreground decision, never a broadcast. Each handoff
//! has its own reply channel so an expired answer cannot reach a later one.
use super::{Job, Plugin, Registry, Runtime, Source, Worker, buffers, config, lua};
use anyhow::{Context as _, Result, ensure};
use mlua::{LuaSerdeExt, MultiValue, Value};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

const BUDGET: Duration = Duration::from_millis(100);
const EXPIRED: &str = "OrbAttached timed out";
const UNAVAILABLE: &str =
    "OrbAttached requires a loaded personal script or the declaring distribution's reviewed script";
const PREPARATION: Duration = Duration::from_millis(300);
const LAYOUT_ERROR: &str = "OrbAttached layout unavailable";

#[derive(Clone, Copy, serde::Serialize)]
pub struct Context {
    pub reason: &'static str,
    pub can_resume: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<usize>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Resume,
    Dashboard,
    Layout(String),
}

pub struct Request {
    generation: u64,
    context: Context,
    started: Instant,
    reply: oneshot::Sender<Result<Decision>>,
}

pub struct Preparation {
    generation: u64,
    layout: Option<String>,
    started: Instant,
    reply: oneshot::Sender<Result<Vec<Document>>>,
}

/// One document identity per buffer window, in declaration order. The client
/// checks admission against its own live buffers before creating a tab.
pub type Document = (String, Source, String);

#[derive(Default)]
struct Prepared {
    declarations: BTreeMap<Option<String>, buffers::Declaration>,
    documents: Vec<Document>,
}

impl Runtime {
    pub async fn prepare_attachment(
        &self,
        generation: u64,
        layout: Option<String>,
    ) -> Result<Vec<Document>> {
        let started = Instant::now();
        let (reply, result) = oneshot::channel();
        self.submit(Job::PrepareAttachment(Preparation {
            generation,
            layout,
            started,
            reply,
        }))
        .context("OrbAttached worker unavailable")?;
        let documents = tokio::time::timeout_at((started + PREPARATION).into(), result)
            .await
            .context(EXPIRED)?
            .context("OrbAttached worker stopped")??;
        ensure!(started.elapsed() < PREPARATION, EXPIRED);
        Ok(documents)
    }

    pub async fn attached(&self, generation: u64, context: Context) -> Result<Decision> {
        let started = Instant::now();
        let (reply, result) = oneshot::channel();
        self.submit(Job::Attached(Request {
            generation,
            context,
            started,
            reply,
        }))
        .context("OrbAttached worker unavailable")?;
        let answer = tokio::time::timeout_at((started + BUDGET).into(), result)
            .await
            .context(EXPIRED)?
            .context("OrbAttached worker stopped")?;
        // A ready message can win the timer race when the client wakes late.
        ensure!(started.elapsed() < BUDGET, EXPIRED);
        answer
    }
}

impl Registry {
    pub(super) fn page_homes(
        &self,
        page: Option<&str>,
    ) -> Result<Vec<(Option<String>, &config::Dashboard)>> {
        if let Some(page) = page {
            ensure!(!self.attachment_errors.contains_key(page), LAYOUT_ERROR);
            let layout = self
                .attachment
                .as_ref()
                .and_then(|p| p.layouts.get(page))
                .context(LAYOUT_ERROR)?;
            Ok(layout
                .windows()
                .into_iter()
                .map(|(name, home)| (Some(format!("{page}/{name}")), home))
                .collect())
        } else {
            if let Some(Err(message)) = &self.dashboard {
                anyhow::bail!("{message}");
            }
            Ok(self
                .homes()
                .into_iter()
                .map(|(name, home)| (name.map(str::to_owned), home))
                .collect())
        }
    }
}

impl Worker {
    fn attachment_script(&self) -> Result<&Plugin> {
        let policy = self.info.attachment.as_ref().context(UNAVAILABLE)?;
        self.check_routing_grant(&policy.script)?;
        self.instances
            .entries
            .get(&policy.script)
            .filter(|entry| {
                entry
                    .node
                    .source
                    .routes_for(self.info.attachment_source.as_deref())
            })
            .and_then(|entry| entry.plugin.as_ref())
            .filter(|plugin| !plugin.previews.retired())
            .context(UNAVAILABLE)
    }
}

impl Preparation {
    fn check(&self) -> Result<()> {
        ensure!(
            !self.reply.is_closed() && self.started.elapsed() < PREPARATION,
            EXPIRED
        );
        Ok(())
    }

    pub(super) fn run(self, worker: &mut Worker) {
        match self.prepare(worker) {
            Ok(prepared) => {
                // A cancelled preflight cannot leave a partial page or replace
                // factories waiting to mount on a different tab.
                if self.reply.send(Ok(prepared.documents)).is_ok() {
                    worker.prepared.extend(prepared.declarations);
                }
            }
            Err(_) => {
                let _ = self.reply.send(Err(anyhow::anyhow!(LAYOUT_ERROR)));
            }
        }
    }

    fn prepare(&self, worker: &mut Worker) -> Result<Prepared> {
        self.check()?;
        ensure!(worker.info.generation == self.generation, LAYOUT_ERROR);
        worker.attachment_script()?;
        let homes = worker
            .info
            .page_homes(self.layout.as_deref())?
            .into_iter()
            .map(|(slot, home)| (slot, home.clone()))
            .collect::<Vec<_>>();
        let mut prepared = Prepared::default();
        for (slot, home) in &homes {
            self.check()?;
            worker.check_routing_grant(&home.plugin)?;
            let decl = if let Some(cached) = worker.prepared.get(slot) {
                cached
            } else {
                worker.activate(&home.plugin)?;
                self.check()?;
                let decl = worker
                    .callbacks(&home.plugin)?
                    .attachment_dashboard(&home.view)?
                    .styled(&worker.info.styles, slot.as_deref())?;
                prepared.declarations.entry(slot.clone()).or_insert(decl)
            };
            let instance = worker
                .instances
                .entries
                .get_mut(&home.plugin)
                .context(LAYOUT_ERROR)?;
            // Named pages can first activate a lazy provider after startup.
            instance.selected_home = true;
            // Panel dashboards mount directly and never open a document.
            if decl.panels.is_none() {
                prepared.documents.push((
                    home.plugin.clone(),
                    instance.buffer_source(),
                    decl.name.clone(),
                ));
            }
        }
        self.check()?;
        worker.attachment_script()?;
        for (_, home) in &homes {
            worker.check_routing_grant(&home.plugin)?;
            ensure!(
                !worker.callbacks(&home.plugin)?.plugin.previews.retired(),
                LAYOUT_ERROR
            );
        }
        self.check()?;
        Ok(prepared)
    }
}

impl Request {
    pub(super) fn run(self, worker: &Worker) {
        if self.reply.is_closed() {
            return;
        }
        let result = self.decide(worker);
        let _ = self.reply.send(result);
    }

    fn decide(&self, worker: &Worker) -> Result<Decision> {
        ensure!(
            self.generation == worker.info.generation,
            "OrbAttached expired after reload"
        );
        let Some(policy) = &worker.info.attachment else {
            return Ok(Decision::Resume);
        };
        let plugin = worker.attachment_script()?;
        let mut handlers = plugin
            .registrations
            .events
            .iter()
            .filter(|(event, _)| event == "OrbAttached");
        let (_, callback) = handlers.next().context("OrbAttached handler missing")?;
        ensure!(
            handlers.next().is_none(),
            "Expected one OrbAttached handler"
        );

        // No Request slot, event outbox or buffer declarations during this call.
        // Never forward Lua errors or malformed return values to diagnostics.
        let lua = &plugin.lua;
        lua::budget_from(lua, self.started);
        ensure!(lua::check_budget(lua).is_ok(), EXPIRED);
        let result = lua
            .to_value(&self.context)
            .and_then(|input| callback.function.call::<MultiValue>(input));
        let decision = if lua::check_budget(lua).is_err() {
            Err(anyhow::anyhow!(EXPIRED))
        } else {
            result
                .map_err(|_| anyhow::anyhow!("OrbAttached handler failed"))
                .and_then(|values| parse(values, policy))
        }
        .map_err(|error| {
            worker
                .errors
                .capture(plugin, "OrbAttached", callback, error, None)
        })?;
        ensure!(!plugin.previews.retired(), UNAVAILABLE);
        worker.check_routing_grant(&policy.script)?;
        Ok(if self.context.waiting.is_none() {
            Decision::Resume
        } else {
            decision
        })
    }
}

fn parse(mut values: MultiValue, policy: &config::Attachment) -> Result<Decision> {
    const INVALID: &str = "OrbAttached must return resume, dashboard or one named layout";
    ensure!(values.len() == 1, INVALID);
    match values.pop_front() {
        Some(Value::String(name)) if name.as_bytes() == b"resume" => Ok(Decision::Resume),
        Some(Value::String(name)) if name.as_bytes() == b"dashboard" => Ok(Decision::Dashboard),
        Some(Value::Table(t))
            if t.metatable().is_none() && config::fields(&t, &["layout"], 0).is_ok() =>
        {
            let Ok(Value::String(layout)) = t.raw_get::<Value>("layout") else {
                anyhow::bail!(INVALID)
            };
            let name = layout.to_str().ok().context(INVALID)?;
            ensure!(
                policy.layouts.contains_key(name.as_ref()),
                "OrbAttached returned an unknown layout"
            );
            Ok(Decision::Layout(name.to_string()))
        }
        _ => anyhow::bail!(INVALID),
    }
}

#[test]
fn revoked_while_preparing_a_named_page_cannot_publish_its_documents() -> Result<()> {
    use crate::plugins::{
        manager::{self, Action},
        runtime::{CallbackErrors, tests::distributions::script_profile},
    };
    let (_home, roots) = script_profile(
        "require('plug').attach({script='route.lua',layouts={desk={name='page',plugin='page.lua',view='home'}}})",
        &[
            (
                "plugin/route.lua",
                "orb.on('OrbAttached', function() return {layout='desk'} end)",
            ),
            (
                "plugin/page.lua",
                "orb.ui.dashboard('home', function() revoke() return orb.buf.get_or_create('page') end)",
            ),
        ],
    )?;
    manager::apply(&roots, manager::preview(&roots, Action::Install, None)?)?;
    let (tx, _rx) = std::sync::mpsc::sync_channel(4);
    let grants = roots.state.join("approvals.json");
    let mut worker = Worker::new(roots, false, false, tx, CallbackErrors::default());
    worker.reload(&[]);
    let lua = &worker.callbacks("page.lua")?.plugin.lua;
    let path = grants.clone();
    lua.globals().set(
        "revoke",
        lua.create_function(move |_, ()| {
            std::fs::write(&path, "[]").map_err(mlua::Error::external)
        })?,
    )?;
    let (reply, mut rx) = oneshot::channel();
    worker.dispatch(Job::PrepareAttachment(Preparation {
        generation: worker.info.generation,
        layout: Some("desk".into()),
        started: Instant::now(),
        reply,
    }));
    assert_eq!(std::fs::read_to_string(grants)?, "[]");
    assert!(rx.try_recv()?.is_err());
    assert!(!worker.prepared.contains_key(&Some("desk/page".to_owned())));
    Ok(())
}
