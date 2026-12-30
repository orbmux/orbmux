//! A row is authoritative only during the callback that received it. Bind
//! the original tables to Rust indices, never deserialize an action target
//! from the plugin's copy. Renderer scopes cannot stage any actions.
pub mod panels;
mod types;
pub use types::*;

use super::{
    Summary, api,
    canvas::{Highlight, MAX_CELL, positive},
    lua,
};
use anyhow::{Context, Result, bail, ensure};
use mlua::{Lua, LuaSerdeExt, MultiValue, SerializeOptions, Table, Value};
use serde::Serialize;
use std::sync::Arc;

#[derive(Debug, Serialize)]
pub struct Title {
    pub address: String,
    pub row: usize,
    pub column: usize,
    pub width: usize,
    pub highlight: Highlight,
}

#[derive(Clone, Copy)]
enum Binding {
    Workspace(usize),
    Host(usize),
    Session(usize, bool),
    Thread(usize, bool),
}

struct Invocation {
    source: Arc<Snapshot>,
    foreground: bool,
    // A private Lua table keeps each issued row alive and compares raw
    // table identity. A copied, forged or previous callback's row misses.
    indices: Table,
    rows: Vec<Binding>,
    action: Option<Request>,
}

pub(super) fn run<T>(
    lua: &Lua,
    snapshot: Option<Arc<Snapshot>>,
    foreground: bool,
    callback: impl FnOnce() -> Result<T>,
) -> Result<(T, Option<Request>)> {
    ensure!(
        lua.app_data_ref::<Invocation>().is_none(),
        "nested dashboard callback"
    );
    let Some(source) = snapshot else {
        return Ok((callback()?, None));
    };
    lua.set_app_data(Invocation {
        source,
        foreground,
        indices: lua.create_table()?,
        rows: Vec::new(),
        action: None,
    });
    let outcome = callback();
    let call = lua
        .remove_app_data::<Invocation>()
        .expect("active dashboard callback");
    Ok((outcome?, call.action))
}

pub(super) fn requested(lua: &Lua) -> bool {
    lua.app_data_ref::<Invocation>()
        .is_some_and(|call| call.action.is_some())
}

pub(super) fn install(lua: &Lua, orb: &Table) -> mlua::Result<()> {
    let dashboard = lua.create_table()?;
    dashboard.set(
        "snapshot",
        lua.create_function(|lua, mut args: MultiValue| {
            super::deny_debug(lua)?;
            let archived = match args.make_contiguous() {
                [] => false,
                [Value::String(s)] if s == "active" => false,
                [Value::String(s)] if s == "archived" => true,
                _ => {
                    return Err(mlua::Error::runtime(
                        "orb.dashboard.snapshot expects active or archived",
                    ));
                }
            };
            let mut call = lua.app_data_mut::<Invocation>().ok_or_else(|| {
                mlua::Error::runtime("orb.dashboard.snapshot requires a dashboard callback")
            })?;
            call.snapshot(lua, archived).map_err(mlua::Error::external)
        })?,
    )?;
    dashboard.set(
        "request",
        lua.create_function(|lua, mut args: MultiValue| {
            super::deny_debug(lua)?;
            let mut call = lua
                .app_data_mut::<Invocation>()
                .filter(|call| call.foreground)
                .ok_or_else(|| {
                    mlua::Error::runtime(
                        "orb.dashboard.request requires a foreground dashboard command or mapping",
                    )
                })?;
            if call.action.is_some() {
                return Err(mlua::Error::runtime(
                    "only one orb.dashboard.request per callback",
                ));
            }
            let action = call.request(args.make_contiguous()).map_err(|error| {
                mlua::Error::runtime(format!("orb.dashboard.request: {error:#}"))
            })?;
            call.action = Some(action);
            Ok(true)
        })?,
    )?;
    orb.set("dashboard", dashboard)
}

impl Invocation {
    fn array<T: Serialize>(
        &mut self,
        lua: &Lua,
        rows: &[T],
        binding: impl Fn(usize) -> Binding,
    ) -> Result<Table> {
        let array = lua.create_table_with_capacity(rows.len(), 0)?;
        for (i, row) in rows.iter().enumerate() {
            let item =
                lua.to_value_with(row, SerializeOptions::new().serialize_none_to_null(false))?;
            let table = item.as_table().context("missing dashboard row")?;
            let bound = binding(i);
            if let Binding::Thread(index, archived) = bound {
                table.raw_set(
                    "workspace_name",
                    self.threads(archived)[index].workspace_name.as_str(),
                )?;
            }
            self.indices.raw_set(table.clone(), self.rows.len())?;
            self.rows.push(bound);
            array.raw_set(i + 1, item)?;
            lua::check_budget(lua)?;
        }
        Ok(array)
    }

    fn snapshot(&mut self, lua: &Lua, archived: bool) -> Result<Table> {
        let source = self.source.clone();
        let data = lua.create_table()?;
        data.raw_set("workspace", source.workspace.as_deref())?;
        data.raw_set("selected_session", source.selected_session.as_deref())?;
        data.raw_set(
            "workspaces",
            self.array(lua, &source.workspaces, Binding::Workspace)?,
        )?;
        data.raw_set("hosts", self.array(lua, &source.hosts, Binding::Host)?)?;
        let (sessions, threads) = if archived {
            (&source.archived_sessions, &source.archived_threads)
        } else {
            (&source.sessions, &source.threads)
        };
        data.raw_set(
            "sessions",
            self.array(lua, sessions, |i| Binding::Session(i, archived))?,
        )?;
        data.raw_set(
            "threads",
            self.array(lua, threads, |i| Binding::Thread(i, archived))?,
        )?;
        Ok(data)
    }

    fn bound(&self, row: &Table) -> Result<Binding> {
        let index = self
            .indices
            .raw_get::<Option<usize>>(row.clone())?
            .context("expected an original row from this callback's snapshot")?;
        Ok(self.rows[index])
    }

    fn threads(&self, archived: bool) -> &[Summary] {
        if archived {
            &self.source.archived_threads
        } else {
            &self.source.threads
        }
    }

    fn thread(&self, row: &Table, archive: Option<bool>) -> Result<&Summary> {
        let Binding::Thread(index, archived) = self.bound(row)? else {
            bail!("expected a thread row")
        };
        ensure!(
            archive.is_none_or(|a| a == archived),
            "wrong thread archive view"
        );
        let value = &self.threads(archived)[index];
        check(row, "execution_host", &value.execution_host)?;
        check(row, "thread_id", &value.thread_id)?;
        check(row, "session_host", &value.session_host)?;
        check(row, "session_id", &value.session_id)?;
        check(row, "workspace_name", &value.workspace_name)?;
        Ok(value)
    }

    fn session(&self, row: &Table, archive: Option<bool>) -> Result<&Session> {
        let Binding::Session(index, archived) = self.bound(row)? else {
            bail!("expected a session row")
        };
        ensure!(
            archive.is_none_or(|a| a == archived),
            "wrong session archive view"
        );
        let value = if archived {
            &self.source.archived_sessions[index]
        } else {
            &self.source.sessions[index]
        };
        check(row, "session_host", &value.session_host)?;
        check(row, "session_id", &value.session_id)?;
        check(row, "workspace_name", &value.workspace_name)?;
        Ok(value)
    }

    fn workspace(&self, row: &Table) -> Result<&Workspace> {
        let Binding::Workspace(i) = self.bound(row)? else {
            bail!("expected a workspace row")
        };
        let item = &self.source.workspaces[i];
        check(row, "name", &item.name)?;
        Ok(item)
    }

    fn host(&self, row: &Table) -> Result<&Host> {
        let Binding::Host(i) = self.bound(row)? else {
            bail!("expected a host row")
        };
        let item = &self.source.hosts[i];
        check(row, "host", &item.host)?;
        Ok(item)
    }

    fn request(&self, args: &[Value]) -> Result<Request> {
        use Request::*;
        use Value::Table;
        let (action, rows) = args.split_first().context("expected action")?;
        let active = Some(false);
        let archived = Some(true);
        Ok(match (api::text(action)?.as_ref(), rows) {
            ("workspace.browse", []) => WorkspaceBrowse,
            ("workspace.create", []) => WorkspaceCreate,
            ("workspace.select", [Table(w)]) => WorkspaceSelect(self.workspace(w)?.clone()),
            ("workspace.rename", [Table(w)]) => WorkspaceRename(self.workspace(w)?.clone()),
            ("session.create", []) => SessionCreate,
            ("session.select", [Table(s)]) => SessionSelect(self.session(s, active)?.clone()),
            ("session.rename", [Table(s)]) => SessionRename(self.session(s, active)?.clone()),
            ("session.membership", [Table(s)]) => {
                SessionMembership(self.session(s, active)?.clone())
            }
            ("session.archive", [Table(s)]) => SessionArchive(self.session(s, active)?.clone()),
            ("session.restore", [Table(s)]) => SessionRestore(self.session(s, archived)?.clone()),
            ("session.delete", [Table(s)]) => SessionDelete(self.session(s, None)?.clone()),
            ("thread.create", [Table(s)]) => ThreadCreate(self.session(s, active)?.clone(), None),
            ("thread.create", [Table(s), Table(h)]) => ThreadCreate(
                self.session(s, active)?.clone(),
                Some(self.host(h)?.clone()),
            ),
            ("thread.open", [Table(t)]) => ThreadOpen(self.thread(t, None)?.clone()),
            ("thread.rename", [Table(t)]) => ThreadRename(self.thread(t, active)?.clone()),
            ("thread.pair", [Table(t)]) => ThreadPair(self.thread(t, active)?.clone()),
            ("thread.archive", [Table(t)]) => ThreadArchive(self.thread(t, active)?.clone()),
            ("thread.restore", [Table(t)]) => ThreadRestore(self.thread(t, archived)?.clone()),
            _ => bail!("invalid action or arguments"),
        })
    }
}

fn check(row: &Table, field: &str, expected: &str) -> Result<()> {
    ensure!(
        matches!(row.raw_get::<Value>(field)?, Value::String(s) if s == expected),
        "dashboard row identity changed"
    );
    Ok(())
}

pub(super) fn title(lua: &Lua, args: &[Value]) -> Result<Title> {
    let [Value::Table(target), y, x, w, rest @ ..] = args else {
        bail!("expected title(thread, row, column, width[, highlight])")
    };
    ensure!(rest.len() <= 1, "too many title arguments");
    let call = lua
        .app_data_ref::<Invocation>()
        .context("title requires a dashboard renderer")?;
    let address = call.thread(target, None)?.address();
    let (row, column, width) = (positive(y)?, positive(x)?, positive(w)?);
    ensure!(
        row <= MAX_CELL && column <= MAX_CELL && width <= MAX_CELL - column + 1,
        "title outside canvas"
    );
    Ok(Title {
        address,
        row,
        column,
        width,
        highlight: Highlight::parse(rest.first().unwrap_or(&Value::Nil), Highlight::Normal)?,
    })
}
