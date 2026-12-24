//! Each view keeps its selection across redraws. Only local mappings need
//! a copy of the previously accepted rectangles.
use super::{
    Callbacks, Plugin, Summary, api,
    buffers::Declaration,
    canvas::{Drawing, Drawings, Highlight, MAX_CELL, positive},
    dashboard, lua, payload,
};
use crate::config::valid_id;
use anyhow::{Context, Result, ensure};
use mlua::{
    IntoLuaMulti, LuaSerdeExt, SerializeOptions, UserData, UserDataFields, UserDataMethods, Value,
};
use serde::Serialize;

#[derive(Clone)]
pub struct Input {
    pub dashboard: Option<std::sync::Arc<dashboard::Snapshot>>,
    pub width: usize,
    pub height: usize,
    pub initial: bool,
    pub selected: Option<String>,
    pub movement: Option<(char, Vec<Item>)>,
    pub threads: Vec<Summary>,
    pub query: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Layout {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<Box<dashboard::Request>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub titles: Vec<dashboard::Title>,
    pub width: usize,
    pub height: usize,
    pub selected: Option<String>,
    // A custom ID may contain an excerpt. Only the current VM can reuse it.
    #[serde(skip)]
    pub private_selection: bool,
    pub regions: Vec<Item>,
    pub drawings: Vec<Drawing>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub id: String,
    /// One-based index into the unmodified snapshot for this layout.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread: Option<usize>,
    pub row: usize,
    pub column: usize,
    pub width: usize,
    pub height: usize,
    pub highlight: Highlight,
}

impl Item {
    fn overlaps(&self, other: &Self) -> bool {
        self.row < other.row + other.height
            && other.row < self.row + self.height
            && self.column < other.column + other.width
            && other.column < self.column + self.width
    }
}

// Distinct userdata types keep the thread method off static canvases.
struct Painter<const LIVE: bool> {
    input: Input,
    regions: Vec<Item>,
    drawings: Drawings,
    titles: Vec<dashboard::Title>,
}

impl<const LIVE: bool> Painter<LIVE> {
    fn region(
        &mut self,
        args: (Value, Value, Value, Value, Value, Value),
        bind_thread: bool,
    ) -> Result<bool> {
        ensure!(self.regions.len() < 256, "too many regions");
        let (id, thread) = if bind_thread {
            let (index, row) = api::thread_at(&self.input.threads, &args.0)?;
            ensure!(
                valid_id(&row.execution_host) && valid_id(&row.thread_id),
                "invalid thread address"
            );
            (row.address(), Some(index))
        } else {
            let id = api::text(&args.0)?;
            ensure!(
                !id.trim().is_empty() && id.len() <= 128 && !id.contains(char::is_control),
                "invalid region ID"
            );
            ensure!(
                !LIVE || !id.contains('/'),
                "live region IDs reserve '/' for threads"
            );
            (id.to_string(), None)
        };
        let item = Item {
            id,
            thread,
            row: positive(&args.1)?,
            column: positive(&args.2)?,
            width: positive(&args.3)?,
            height: positive(&args.4)?,
            highlight: Highlight::parse(&args.5, Highlight::Visual)?,
        };
        ensure!(
            item.row <= MAX_CELL
                && item.column <= MAX_CELL
                && item.height <= MAX_CELL - item.row + 1
                && item.width <= MAX_CELL - item.column + 1,
            "region outside 1..={MAX_CELL}"
        );
        for previous in &self.regions {
            ensure!(item.id != previous.id, "duplicate region ID");
            ensure!(!item.overlaps(previous), "overlapping regions");
        }
        if self.input.initial && self.regions.is_empty() {
            self.input.selected = Some(item.id.clone());
        }
        let selected = self.input.selected.as_ref() == Some(&item.id);
        self.regions.push(item);
        Ok(selected)
    }

    fn draw(
        plugin: &Plugin,
        callback: &api::Callback,
        input: Input,
        extra: impl IntoLuaMulti,
    ) -> Result<Layout> {
        let lua = &plugin.lua;
        let mut painter = Self {
            input,
            regions: Vec::new(),
            drawings: Drawings::default(),
            titles: Vec::new(),
        };
        dashboard::run(lua, painter.input.dashboard.take(), false, || {
            lua.scope(|scope| {
                let canvas = scope.create_userdata_ref_mut(&mut painter)?;
                callback.function.call::<()>((canvas, extra))
            })?;
            lua::check_budget(lua)
        })?;
        Ok(painter.finish(payload::private(plugin)))
    }

    fn finish(self, private: bool) -> Layout {
        // A disappearing selection stays cleared, even if the ID returns later.
        let selected = self
            .input
            .selected
            .as_ref()
            .and_then(|id| self.regions.iter().find(|item| item.id == *id));
        Layout {
            action: None,
            titles: self.titles,
            width: self.input.width,
            height: self.input.height,
            private_selection: private && selected.is_some_and(|item| item.thread.is_none()),
            selected: selected.and(self.input.selected),
            regions: self.regions,
            drawings: self.drawings.items,
        }
    }
}

impl<const LIVE: bool> UserData for Painter<LIVE> {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("width", |_, this| Ok(this.input.width));
        fields.add_field_method_get("height", |_, this| Ok(this.input.height));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("region", |_, this, args| {
            this.region(args, false).map_err(mlua::Error::external)
        });
        if LIVE {
            methods.add_method_mut("thread", |_, this, args| {
                this.region(args, true).map_err(mlua::Error::external)
            });
        }
        methods.add_method_mut("title", |lua, this, mut args: mlua::MultiValue| {
            this.drawings.reserve().map_err(mlua::Error::external)?;
            this.titles.push(
                dashboard::title(lua, args.make_contiguous()).map_err(mlua::Error::external)?,
            );
            Ok(())
        });
        methods.add_method_mut("text", |_, this, args| {
            this.drawings
                .text(None, args)
                .map_err(mlua::Error::external)
        });
    }
}

impl Input {
    pub(super) fn prepare(&mut self, decl: &Declaration) {
        self.query = decl
            .filter
            .then(|| super::plain(self.query.as_deref().unwrap_or_default()));
    }
}

impl Callbacks<'_> {
    pub(super) fn move_region(
        &self,
        decl: &Declaration,
        input: &mut Input,
        key: char,
        items: &[Item],
    ) -> Result<()> {
        let callback = decl.mapping(key)?;
        let lua = &self.plugin.lua;
        let mut run = || -> Result<()> {
            lua::reset_budget(lua)?;
            let ctx = lua.create_table()?;
            ctx.set("width", input.width)?;
            ctx.set("height", input.height)?;
            ctx.set("selected", input.selected.as_deref())?;
            if input.query.as_ref().is_some_and(|q| !q.is_empty()) {
                super::diagnostics::mark_input(lua);
            }
            ctx.set("query", input.query.as_deref())?;
            if decl.threads {
                ctx.set("threads", self.plugin.pane_threads(&input.threads)?)?;
            }
            ctx.set(
                "regions",
                lua.to_value_with(items, SerializeOptions::new().set_array_metatable(false))?,
            )?;
            let result =
                super::storage::run(lua, decl.view_id, || callback.function.call::<Value>(ctx))?;
            lua::check_budget(lua)?;
            if dashboard::requested(lua) {
                ensure!(
                    matches!(result, Value::Nil | Value::Boolean(true)),
                    "cannot combine movement and a dashboard action"
                );
            } else if !result.is_nil() {
                let id = api::text(&result)?;
                // Validate against the client snapshot, never the mutable Lua copy.
                ensure!(items.iter().any(|item| item.id == *id), "unknown region ID");
                input.selected = Some(id.to_string());
            }
            Ok(())
        };
        run().map_err(|error| {
            self.errors.capture(
                self.plugin,
                &format!("region key {key}"),
                callback,
                error,
                input.query.as_deref(),
            )
        })
    }

    pub fn regions(&self, decl: &Declaration, mut input: Input) -> Result<Layout> {
        let callback = decl.regions.as_ref().context("no region renderer")?;
        let query = input.query.take();
        let lua = &self.plugin.lua;
        if query.as_ref().is_some_and(|q| !q.is_empty()) {
            super::diagnostics::mark_input(lua);
        }
        let render = || -> Result<Layout> {
            lua::reset_budget(lua)?;
            if decl.threads {
                let threads = self.plugin.pane_threads(&input.threads)?;
                // Preserve the original arity for views without a filter.
                match query.as_deref() {
                    Some(q) => Painter::<true>::draw(self.plugin, callback, input, (threads, q)),
                    None => Painter::<true>::draw(self.plugin, callback, input, threads),
                }
            } else {
                Painter::<false>::draw(self.plugin, callback, input, ())
            }
        };
        render().map_err(|error| {
            self.errors
                .capture(self.plugin, "regions", callback, error, query.as_deref())
        })
    }
}
