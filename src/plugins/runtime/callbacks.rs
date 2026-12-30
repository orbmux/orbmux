//! Both the client and the fixture runner stop here to inspect a Lua request.
//! Only the client can apply it to a pane.
use super::{
    Action, CallbackErrors, PickerRow, Plugin, Request, StatusCounts, Summary, View,
    api::{Callback, Pending},
    config, dashboard,
    pickers::Candidates,
};
use anyhow::{Context, Result};
use std::sync::Arc;

type Outcome = (Option<Request>, Option<dashboard::Request>);

pub(super) struct Callbacks<'a> {
    pub plugin: &'a Plugin,
    pub errors: &'a CallbackErrors,
}

impl Callbacks<'_> {
    pub fn command(
        &self,
        name: &str,
        snapshot: Option<Arc<dashboard::Snapshot>>,
    ) -> Result<Outcome> {
        config::command(name)?;
        let p = self.plugin;
        let (callback, _) = p
            .registrations
            .commands
            .get(name)
            .with_context(|| format!("{} did not register :{name}", p.name))?;
        self.invoke(&format!(":{name}"), callback, snapshot)
    }

    pub fn key(&self, lhs: &str, snapshot: Option<Arc<dashboard::Snapshot>>) -> Result<Outcome> {
        let p = self.plugin;
        let (action, _) = p
            .registrations
            .keys
            .get(lhs)
            .with_context(|| format!("{} did not register {lhs}", p.name))?;
        match action {
            Action::Command(name, _) => self.command(name, snapshot),
            Action::Call(callback) => self.invoke(lhs, callback, snapshot),
        }
    }

    fn invoke(
        &self,
        label: &str,
        callback: &Callback,
        snapshot: Option<Arc<dashboard::Snapshot>>,
    ) -> Result<Outcome> {
        self.invoke_with(label, callback, snapshot, ())
    }

    pub(super) fn select(&self, callback: &Callback, id: &str) -> Result<Option<Request>> {
        let (request, _) = self.invoke_with("picker.on_select", callback, None, id)?;
        Ok(request)
    }

    fn invoke_with(
        &self,
        label: &str,
        callback: &Callback,
        snapshot: Option<Arc<dashboard::Snapshot>>,
        args: impl mlua::IntoLuaMulti,
    ) -> Result<Outcome> {
        let p = self.plugin;
        let (pending, action) =
            dashboard::run(&p.lua, snapshot, true, || p.invoke_with(callback, args))
                .map_err(|error| self.errors.capture(p, label, callback, error, None))?;
        let request = match pending {
            None => None,
            Some(Pending::Ready(request)) => Some(request),
            Some(Pending::Show(name)) => Some(Request::Open(View::Buffer(Box::new(
                self.named_view(&name)?,
            )))),
        };
        Ok((request, action))
    }

    pub fn filter(&self, filter: &Callback, rows: &[Summary]) -> Result<Vec<String>> {
        self.plugin.filter(filter, rows).map_err(|error| {
            self.errors
                .capture(self.plugin, "filter", filter, error, None)
        })
    }

    pub fn pick(&self, items: &Callback, rows: Candidates, query: &str) -> Result<Vec<PickerRow>> {
        self.plugin.pick(items, rows, query).map_err(|error| {
            self.errors.capture(
                self.plugin,
                &format!("{}.items", rows.kind().api()),
                items,
                error,
                Some(query),
            )
        })
    }

    pub fn statusline(&self, counts: StatusCounts, width: usize) -> Result<String> {
        let p = self.plugin;
        let render = p
            .registrations
            .statusline
            .as_ref()
            .context("no statusline registered")?;
        p.statusline(render, counts, width)
            .map_err(|error| self.errors.capture(p, "statusline", render, error, None))
    }
}
