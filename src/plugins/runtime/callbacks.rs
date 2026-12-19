//! Both the client and the fixture runner stop here to inspect a Lua request.
//! Only the client can apply it to a pane.
use super::{
    Action, CallbackErrors, PickerRow, Plugin, Request, StatusCounts, Summary, api::Callback,
    config,
};
use anyhow::{Context, Result};

pub(super) struct Callbacks<'a> {
    pub plugin: &'a Plugin,
    pub errors: &'a CallbackErrors,
}

impl Callbacks<'_> {
    pub fn command(&self, name: &str) -> Result<Option<Request>> {
        config::command(name)?;
        let p = self.plugin;
        let (callback, _) = p
            .registrations
            .commands
            .get(name)
            .with_context(|| format!("{} did not register :{name}", p.name))?;
        p.invoke(callback).map_err(|error| {
            self.errors
                .capture(p, &format!(":{name}"), callback, error, None)
        })
    }

    pub fn key(&self, lhs: &str) -> Result<Option<Request>> {
        let p = self.plugin;
        let (action, _) = p
            .registrations
            .keys
            .get(lhs)
            .with_context(|| format!("{} did not register {lhs}", p.name))?;
        match action {
            Action::Command(name) => self.command(name),
            Action::Call(callback) => p
                .invoke(callback)
                .map_err(|error| self.errors.capture(p, lhs, callback, error, None)),
        }
    }

    pub fn filter(&self, filter: &Callback, rows: &[Summary]) -> Result<Vec<String>> {
        self.plugin.filter(filter, rows).map_err(|error| {
            self.errors
                .capture(self.plugin, "filter", filter, error, None)
        })
    }

    pub fn pick(&self, items: &Callback, rows: &[Summary], query: &str) -> Result<Vec<PickerRow>> {
        self.plugin.pick(items, rows, query).map_err(|error| {
            self.errors.capture(
                self.plugin,
                "thread_picker.items",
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
