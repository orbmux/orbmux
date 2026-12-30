//! The Lua worker records one bounded list of plain drawing operations.
//! Only the client knows the terminal theme or has access to the editor.
use super::{
    Callbacks, StatusCounts,
    api::{self, Callback},
    lua,
};
use anyhow::{Context, Result, ensure};
use mlua::{LuaSerdeExt, UserData, UserDataFields, UserDataMethods, Value};
use serde::Serialize;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Input {
    pub width: usize,
    pub height: usize,
    pub counts: StatusCounts,
}

impl Input {
    pub fn new(width: usize, height: usize, counts: StatusCounts) -> Self {
        // Leave the native mode line outside the plugin's drawing area.
        Self {
            width,
            height: height - usize::from(height > 1),
            counts,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub enum Highlight {
    Normal,
    Title,
    Accent,
    Comment,
    Visual,
    Success,
    Warning,
    Error,
}

impl Highlight {
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Title => "Title",
            Self::Accent => "Accent",
            Self::Comment => "Comment",
            Self::Visual => "Visual",
            Self::Success => "Success",
            Self::Warning => "Warning",
            Self::Error => "Error",
        }
    }

    pub(super) fn parse(value: &Value, default: Self) -> Result<Self> {
        if value.is_nil() {
            return Ok(default);
        }
        Ok(match api::text(value)?.as_ref() {
            "Normal" => Self::Normal,
            "Title" => Self::Title,
            "Accent" => Self::Accent,
            "Comment" => Self::Comment,
            "Visual" => Self::Visual,
            "Success" => Self::Success,
            "Warning" => Self::Warning,
            "Error" => Self::Error,
            _ => anyhow::bail!("unknown canvas highlight"),
        })
    }
}

/// Keep positions one-based through the fixture report and worker boundary.
#[derive(Debug, Serialize)]
pub struct Region {
    pub row: usize,
    pub column: usize,
    pub width: usize,
    pub height: usize,
}

#[derive(Debug, Serialize)]
pub struct Drawing {
    pub row: usize,
    pub column: usize,
    pub text: String,
    pub highlight: Highlight,
}

#[derive(Debug, Serialize)]
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub buffer: Region,
    pub drawings: Vec<Drawing>,
}

struct Painter {
    size: Input,
    buffer: Option<Region>,
    drawings: Drawings,
}

#[derive(Default)]
pub(super) struct Drawings {
    pub items: Vec<Drawing>,
    calls: usize,
    bytes: usize,
}

pub(super) fn positive(v: &Value) -> Result<usize> {
    v.as_integer()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|&n| n > 0)
        .context("expected a positive integer in cells")
}

impl Painter {
    fn place(&mut self, args: (Value, Value, Value, Value)) -> Result<()> {
        ensure!(
            self.buffer.is_none(),
            "canvas accepts only one buffer region"
        );
        let (row, column) = (positive(&args.0)?, positive(&args.1)?);
        ensure!(
            row <= self.size.height && column <= self.size.width,
            "buffer outside canvas"
        );
        self.buffer = Some(Region {
            row,
            column,
            width: positive(&args.2)?.min(self.size.width - column + 1),
            height: positive(&args.3)?.min(self.size.height - row + 1),
        });
        Ok(())
    }
}

pub(super) const MAX_CELL: usize = u16::MAX as usize;

impl Drawings {
    pub(super) fn reserve(&mut self) -> Result<()> {
        self.calls += 1;
        ensure!(self.calls <= 256, "too many canvas drawings");
        Ok(())
    }

    /// With a scrolling view the client will clip again at the viewport edges.
    pub fn text(
        &mut self,
        viewport: Option<&Input>,
        args: (Value, Value, Value, Value),
    ) -> Result<()> {
        self.reserve()?;
        let (row, column) = (positive(&args.0)?, positive(&args.1)?);
        let source = api::text(&args.2)?;
        self.bytes += source.len();
        ensure!(self.bytes <= api::MAX_STRING_BYTES, "canvas text too large");
        let highlight = Highlight::parse(&args.3, Highlight::Normal)?;
        let width = if let Some(size) = viewport {
            if row > size.height || column > size.width {
                return Ok(());
            }
            size.width
        } else {
            ensure!(
                row <= MAX_CELL && column <= MAX_CELL,
                "drawing outside 1..={MAX_CELL}"
            );
            MAX_CELL
        };
        let mut remaining = width - column + 1;
        let mut text = String::new();
        for cluster in source.graphemes(true) {
            let glyph = if cluster.chars().any(char::is_control) {
                " "
            } else if cluster.width() == 0 {
                "◌"
            } else {
                cluster
            };
            let width = glyph.width();
            if width > remaining {
                break;
            }
            text.push_str(glyph);
            remaining -= width;
        }
        if !text.is_empty() {
            self.items.push(Drawing {
                row,
                column,
                text,
                highlight,
            });
        }
        Ok(())
    }
}

impl UserData for Painter {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("width", |_, this| Ok(this.size.width));
        fields.add_field_method_get("height", |_, this| Ok(this.size.height));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("buffer", |_, this, args| {
            this.place(args).map_err(mlua::Error::external)
        });
        methods.add_method_mut("text", |_, this, args| {
            this.drawings
                .text(Some(&this.size), args)
                .map_err(mlua::Error::external)
        });
    }
}

impl Callbacks<'_> {
    pub fn render(&self, callback: &Callback, input: Input) -> Result<Canvas> {
        let lua = &self.plugin.lua;
        let render = || -> Result<Canvas> {
            lua::reset_budget(lua)?;
            let mut painter = Painter {
                size: input,
                buffer: None,
                drawings: Drawings::default(),
            };
            let counts = lua.to_value(&input.counts)?;
            // Even retained Lua references expire as soon as the callback returns.
            lua.scope(|scope| {
                let canvas = scope.create_userdata_ref_mut(&mut painter)?;
                callback.function.call::<()>((canvas, counts))
            })?;
            lua::check_budget(lua)?;
            Ok(Canvas {
                width: input.width,
                height: input.height,
                buffer: painter.buffer.context("missing canvas buffer region")?,
                drawings: painter.drawings.items,
            })
        };
        render().map_err(|error| {
            self.errors
                .capture(self.plugin, "render", callback, error, None)
        })
    }
}
