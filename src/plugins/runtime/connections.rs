//! A single Lua worker runs each chain to completion. Only plain bounded
//! values and host-owned identities cross interpreters. Never enter another
//! VM while a Lua callback (or its foreground Request slot) is active.
mod bindings;
mod fixture;

pub(super) use bindings::{event_name, install};
pub(super) use fixture::{FixtureEvent, replay};

use super::{CallbackErrors, Plugin, Summary, View, Worker, api::Callback, config, lua, payload};
use anyhow::{Context, Result, ensure};
use mlua::{Lua, LuaSerdeExt, SerializeOptions, Value};
use serde::Serialize;
use serde_json::Value as Json;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

const LIMIT: usize = 32;
const MAX_DEPTH: usize = 8;
pub(super) type Exports = BTreeMap<String, Callback>;

enum Message {
    Emit(String, Json),
    Call(String, String, Json, Option<Callback>),
    Return(Recipient, Callback, Json),
}

struct Outbox {
    owner: String,
    messages: Vec<Message>,
}

impl Outbox {
    fn push(&mut self, message: Message) -> mlua::Result<()> {
        if self.messages.len() >= LIMIT {
            return Err(mlua::Error::runtime("connection queue full"));
        }
        self.messages.push(message);
        Ok(())
    }
}

#[derive(Debug)]
pub struct Window {
    pub pane: u64,
    pub name: String,
    pub panel: Option<u64>,
    pub pinned: bool,
    pub visible: Vec<Summary>,
}

// The terminal cancels the shared token as soon as focus, membership,
// generations or grants change, even if a callback is still executing.
#[derive(Debug)]
pub struct Scope {
    pub generation: u64,
    pub tab: String,
    pub focus: usize,
    pub windows: Vec<Window>,
    cancelled: AtomicBool,
}

impl Scope {
    pub fn new(generation: u64, tab: String, focus: usize, windows: Vec<Window>) -> Self {
        Self {
            generation,
            tab,
            focus,
            windows,
            cancelled: AtomicBool::new(false),
        }
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
    fn live(&self) -> bool {
        !self.cancelled.load(Ordering::Acquire)
    }
}

pub enum Signal {
    Focus,
    Selected(usize),
    Changed(u64, u64),
}

#[derive(Serialize)]
struct Event<'a> {
    tab: &'a str,
    window: &'a str,
    thread: Option<&'a Summary>,
    buffer: Option<&'a str>,
    revision: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Recipient {
    Script,
    Window(usize),
}

struct Delivery {
    from: Recipient,
    path: Vec<String>,
    message: Message,
}

struct Queue {
    pending: VecDeque<Delivery>,
    touched: BTreeSet<u64>,
    count: usize,
    start: Instant,
}

impl Queue {
    fn new() -> Self {
        Self {
            pending: VecDeque::new(),
            touched: BTreeSet::new(),
            count: 0,
            start: Instant::now(),
        }
    }
    fn push(&mut self, from: Recipient, path: &[String], message: Message) -> Result<()> {
        ensure!(self.count < LIMIT, "connection queue full");
        ensure!(path.len() < MAX_DEPTH, "connection depth exceeded");
        self.count += 1;
        self.pending.push_back(Delivery {
            from,
            path: path.to_vec(),
            message,
        });
        Ok(())
    }
}

enum Source<'a> {
    Client(&'a Worker),
    Fixture(Option<&'a str>),
}

struct Bus<'a> {
    scope: &'a Scope,
    rules: &'a config::Connections,
    script: &'a Plugin,
    errors: &'a CallbackErrors,
    source: Source<'a>,
}

fn encode(lua: &Lua, value: &impl Serialize) -> mlua::Result<Value> {
    lua.to_value_with(
        value,
        SerializeOptions::new()
            .serialize_unit_to_null(false)
            .serialize_none_to_null(false)
            .set_array_metatable(false),
    )
}

fn in_scope(target: &Summary, visible: &[Summary]) -> bool {
    visible.iter().any(|row| {
        row.online
            && row.execution_host == target.execution_host
            && row.thread_id == target.thread_id
            && row.session_host == target.session_host
            && row.session_id == target.session_id
    })
}

// A script can retain an earlier event, wrap it, or change fields. An
// address in a plain value confers no authority over a different workspace.
fn check_addresses(value: &Json, visible: &[Summary]) -> Result<()> {
    match value {
        Json::Array(values) => {
            for item in values {
                check_addresses(item, visible)?;
            }
        }
        Json::Object(map) => {
            if map.contains_key("thread_id") || map.contains_key("execution_host") {
                ensure!(
                    visible.iter().any(|row| row.online
                        && map.get("execution_host").and_then(Json::as_str)
                            == Some(&row.execution_host)
                        && map.get("thread_id").and_then(Json::as_str) == Some(&row.thread_id)
                        && map.get("session_host").and_then(Json::as_str)
                            == Some(&row.session_host)
                        && map.get("session_id").and_then(Json::as_str) == Some(&row.session_id)),
                    "thread outside connection scope"
                );
            }
            for item in map.values() {
                check_addresses(item, visible)?;
            }
        }
        _ => {}
    }
    Ok(())
}

impl<'a> Bus<'a> {
    fn mount(&self, index: usize) -> Result<(&'a Plugin, &'a Exports)> {
        let Source::Client(worker) = self.source else {
            anyhow::bail!("fixture has no linked window")
        };
        let w = &self.scope.windows[index];
        let panel = worker
            .panels
            .get(&w.panel.context("window not mounted")?)
            .context("stale connection")?;
        let mounted = panel.dashboard.as_deref().context("stale connection")?;
        let (page, slot) = mounted
            .split_once('/')
            .map_or((None, mounted), |(page, slot)| (Some(page), slot));
        ensure!(
            panel.pane == w.pane
                && slot == w.name
                && worker.info.page_homes(page)?.iter().any(|(name, home)| {
                    name.as_deref() == Some(mounted) && home.plugin == panel.owner
                }),
            "stale connection"
        );
        let View::Buffer(decl) = &panel.view else {
            anyhow::bail!("invalid connected view")
        };
        Ok((worker.callbacks(&panel.owner)?.plugin, &decl.exports))
    }

    fn plugin(&self, target: Recipient) -> Result<&'a Plugin> {
        match target {
            Recipient::Script => Ok(self.script),
            Recipient::Window(index) => Ok(self.mount(index)?.0),
        }
    }

    fn window(&self, target: Recipient) -> &'a Window {
        &self.scope.windows[match target {
            Recipient::Script => self.scope.focus,
            Recipient::Window(i) => i,
        }]
    }

    fn transfer(
        &self,
        from: Recipient,
        to: Recipient,
        event: &Event<'_>,
        value: &Json,
    ) -> Result<()> {
        let recipient = self.plugin(to)?;
        let sender = self.plugin(from)?;
        if let Source::Client(worker) = self.source {
            worker.check_routing_grant(&sender.name)?;
        }
        let visible = &self.window(to).visible;
        ensure!(
            !sender.previews.retired() && !recipient.previews.retired(),
            "revoked connection"
        );
        ensure!(
            event.thread.is_none_or(|row| in_scope(row, visible)),
            "thread outside connection scope"
        );
        check_addresses(value, &self.window(from).visible)?;
        check_addresses(value, visible)?;
        payload::check(sender, recipient, visible)
    }

    fn invoke(
        &self,
        q: &mut Queue,
        path: &[String],
        to: Recipient,
        f: &Callback,
        event: &Event<'_>,
        input: Input<'_>,
    ) -> Result<()> {
        let plugin = self.plugin(to)?;
        if let Source::Client(worker) = self.source {
            worker.check_routing_grant(&self.rules.script)?;
            if plugin.name != self.rules.script {
                worker.check_routing_grant(&plugin.name)?;
            }
        }
        ensure!(
            self.scope.live() && !plugin.previews.retired(),
            "stale connection"
        );
        let lua = &plugin.lua;
        lua::budget_from(lua, q.start);
        lua::check_budget(lua)?;
        lua.set_app_data(Outbox {
            owner: plugin.name.clone(),
            messages: Vec::new(),
        });
        let run = || -> Result<Option<Message>> {
            let context = encode(lua, event)?;
            let returned = match input {
                Input::Event(data) => {
                    if let Some(data) = data {
                        context
                            .as_table()
                            .unwrap()
                            .raw_set("data", encode(lua, data)?)?;
                    }
                    f.function.call::<()>(context)?;
                    None
                }
                Input::Argument(data, reply) => {
                    let result = f.function.call::<Value>((encode(lua, data)?, context))?;
                    reply
                        .map(|(from, cb)| {
                            payload::copy(result).map(|value| Message::Return(from, cb, value))
                        })
                        .transpose()?
                }
            };
            lua::check_budget(lua)?;
            Ok(returned)
        };
        let result = run();
        let out = lua.remove_app_data::<Outbox>().unwrap();
        let returned =
            result.map_err(|error| self.errors.capture(plugin, "connection", f, error, None))?;
        if let Source::Client(worker) = self.source {
            worker.check_routing_grant(&plugin.name)?;
        }
        ensure!(
            self.scope.live() && !plugin.previews.retired(),
            "stale connection"
        );
        if let Recipient::Window(i) = to {
            q.touched.insert(self.scope.windows[i].panel.unwrap());
        }
        for message in out.messages.into_iter().chain(returned) {
            q.push(to, path, message)?;
        }
        Ok(())
    }

    fn notify(
        &self,
        q: &mut Queue,
        path: &[String],
        name: &str,
        event: &Event<'_>,
        data: Option<&Json>,
    ) -> Result<()> {
        let mut first = None;
        for (topic, f) in &self.script.registrations.events {
            if topic == name
                && let Err(error) =
                    self.invoke(q, path, Recipient::Script, f, event, Input::Event(data))
            {
                first.get_or_insert(error);
            }
        }
        first.map_or(Ok(()), Err)
    }

    fn dispatch(&self, q: &mut Queue, event: &Event<'_>, delivery: Delivery) -> Result<()> {
        let Delivery {
            from,
            mut path,
            message,
        } = delivery;
        let mut step = |id: String| -> Result<()> {
            ensure!(!path.contains(&id), "connection cycle");
            path.push(id);
            Ok(())
        };
        match message {
            Message::Emit(name, data) => {
                self.transfer(from, Recipient::Script, event, &data)?;
                step(name.clone())?;
                let custom = Event {
                    window: &self.window(from).name,
                    buffer: None,
                    revision: None,
                    ..*event
                };
                self.notify(q, &path, &name, &custom, Some(&data))
            }
            Message::Call(window, op, value, reply) => {
                if let Recipient::Window(i) = from {
                    ensure!(
                        self.rules
                            .allow
                            .contains(&(self.scope.windows[i].name.clone(), window.clone())),
                        "connection not allowed"
                    );
                }
                let index = self
                    .scope
                    .windows
                    .iter()
                    .position(|w| w.name == window)
                    .context("unknown connected window")?;
                if self.scope.windows[index].pinned {
                    return Ok(());
                }
                // Edges in plug.connect are authorized for the plugins in
                // the ordinary layout. A named page can reuse a window name
                // for another owner without inheriting that permission.
                if let Recipient::Window(i) = from
                    && let Source::Client(worker) = self.source
                {
                    let ordinary = worker.info.homes();
                    for endpoint in [i, index] {
                        let (plugin, _) = self.mount(endpoint)?;
                        let name = self.scope.windows[endpoint].name.as_str();
                        ensure!(
                            ordinary
                                .iter()
                                .any(|(slot, home)| *slot == Some(name)
                                    && home.plugin == plugin.name),
                            "connection not allowed"
                        );
                    }
                }
                let to = Recipient::Window(index);
                let (_, exports) = self.mount(index)?;
                let f = exports.get(&op).context("unknown connected export")?;
                step(format!("{window}/{op}"))?;
                self.transfer(from, to, event, &value)?;
                self.invoke(
                    q,
                    &path,
                    to,
                    f,
                    event,
                    Input::Argument(&value, reply.map(|f| (from, f))),
                )
            }
            Message::Return(to, f, value) => {
                self.transfer(from, to, event, &value)?;
                self.invoke(q, &path, to, &f, event, Input::Argument(&value, None))
            }
        }
    }

    fn run(&self, signal: Option<&Signal>, outgoing: Vec<Message>, q: &mut Queue) -> Result<()> {
        let source = &self.scope.windows[self.scope.focus];
        let mut event = Event {
            tab: &self.scope.tab,
            window: &source.name,
            thread: None,
            buffer: None,
            revision: None,
        };
        let mut first = None;
        if let Some(signal) = signal {
            let name = match signal {
                Signal::Focus => "WindowFocused",
                Signal::Selected(index) => {
                    event.thread = Some(
                        source
                            .visible
                            .get(*index)
                            .filter(|r| r.online)
                            .context("invalid selection index")?,
                    );
                    "ThreadSelected"
                }
                Signal::Changed(id, revision) => {
                    // A plugin can choose a buffer name after receiving excerpts.
                    // Resolve its owner from the mounted document before sharing it.
                    event.buffer = Some(match self.source {
                        Source::Fixture(name) => name.context("missing buffer")?,
                        Source::Client(worker) => {
                            let panel = worker.panels.get(id).context("closed document")?;
                            let View::Buffer(decl) = &panel.view else {
                                anyhow::bail!("invalid document")
                            };
                            ensure!(
                                panel.pane == source.pane && decl.editable,
                                "invalid document"
                            );
                            let owner = worker.callbacks(&panel.owner)?.plugin;
                            payload::check(owner, self.script, &source.visible)?;
                            &decl.name
                        }
                    });
                    event.revision = Some(*revision);
                    "BufferChanged"
                }
            };
            first = self.notify(q, &[], name, &event, None).err();
        }
        for message in outgoing {
            q.push(Recipient::Window(self.scope.focus), &[], message)?;
        }
        // Fail one link independently. A missing target must not suppress a
        // second consumer connected to the same selection.
        while let Some(delivery) = q.pending.pop_front() {
            if !self.scope.live() {
                break;
            }
            if let Err(error) = self.dispatch(q, &event, delivery) {
                first.get_or_insert(error);
            }
        }
        first.map_or(Ok(()), Err)
    }
}

enum Input<'a> {
    Event(Option<&'a Json>),
    Argument(&'a Json, Option<(Recipient, Callback)>),
}

impl Worker {
    pub(super) fn connect(&mut self, scope: Arc<Scope>, signals: Vec<Signal>) {
        if scope.live() && scope.generation == self.info.generation {
            self.scope = Some(scope.clone());
        }
        self.deliver(scope, signals, Vec::new());
    }

    fn deliver(&self, scope: Arc<Scope>, signals: Vec<Signal>, outgoing: Vec<Message>) {
        let mut touched = BTreeSet::new();
        let run = || -> Result<()> {
            ensure!(
                scope.live() && self.info.generation == scope.generation,
                "stale connection"
            );
            let rules = self
                .info
                .connections
                .as_ref()
                .context("no connection script")?;
            let script = self.callbacks(&rules.script)?.plugin;
            let bus = Bus {
                scope: &scope,
                script,
                errors: &self.errors,
                rules,
                source: Source::Client(self),
            };
            let mut first = None;
            // Each event owns its queue. A failed callback must never leave
            // messages behind for a later event with a different context.
            for signal in &signals {
                let mut queue = Queue::new();
                if let Err(error) = bus.run(Some(signal), vec![], &mut queue) {
                    first.get_or_insert(error);
                }
                touched.extend(queue.touched);
            }
            if !outgoing.is_empty() {
                let mut queue = Queue::new();
                let result = bus.run(None, outgoing, &mut queue);
                touched.extend(queue.touched);
                result?;
            }
            first.map_or(Ok(()), Err)
        };
        let error = run()
            .err()
            .map(|error| super::plain(&format!("Connection: {error:#}")));
        let _ = self.tx.send(super::Reply::Connected(
            scope,
            touched.into_iter().collect(),
            error,
        ));
    }

    // Only a mapped key in the active, configured dashboard can initiate a
    // custom event. Drop all its messages if the mapping fails.
    pub(super) fn mapped<T>(
        &self,
        id: u64,
        plugin: &Plugin,
        callback: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let Some(scope) = &self.scope else {
            return callback();
        };
        let w = &scope.windows[scope.focus];
        if !scope.live()
            || scope.generation != self.info.generation
            || w.panel != Some(id)
            || w.name.starts_with('#')
        {
            return callback();
        }
        plugin.lua.set_app_data(Outbox {
            owner: plugin.name.clone(),
            messages: Vec::new(),
        });
        let result = callback();
        let out = plugin.lua.remove_app_data::<Outbox>().unwrap();
        if result.is_ok() && !out.messages.is_empty() && scope.live() {
            self.deliver(scope.clone(), vec![], out.messages);
        }
        result
    }
}
