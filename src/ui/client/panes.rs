use super::{Api, ClientWindow, Config, Frame, Key, Theme, layout, plug};
use crate::plugins::config::{
    Layout, MAX_SPLIT_DEPTH, MAX_WINDOWS, MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH,
};
use anyhow::{Context, Result, ensure};
use crossterm::cursor::MoveToColumn;
use tree::Tree;

#[cfg(test)]
mod tests;
mod tree;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Axis {
    Columns,
    Rows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Rect {
    pub fn new(w: usize, h: usize) -> Self {
        Self { x: 0, y: 0, w, h }
    }

    fn length(self, axis: Axis) -> usize {
        match axis {
            Axis::Columns => self.w,
            Axis::Rows => self.h,
        }
    }

    fn adjacent(self, other: Self, key: Key) -> bool {
        let horizontal = self.x < other.x + other.w && other.x < self.x + self.w;
        let vertical = self.y < other.y + other.h && other.y < self.y + self.h;
        match key {
            Key::Left => vertical && other.x + other.w == self.x,
            Key::Right => vertical && self.x + self.w == other.x,
            Key::Up => horizontal && other.y + other.h == self.y,
            Key::Down => horizontal && self.y + self.h == other.y,
            _ => false,
        }
    }
}

pub(super) struct Pane {
    pub(super) name: Option<String>,
    pub app: ClientWindow,
}

pub(super) struct Panes {
    // Keep windows in declaration order. Only the geometry tree changes size.
    root: Tree,
    pub items: Vec<Pane>,
    pub focus: usize,
    pub closing: bool,
    zoom: bool,
}

// Keep a stable identity because other panes may split or close before q.
#[derive(Clone, Copy)]
pub(super) struct SplitOrigin {
    pane: u64,
    zoom: bool,
}

impl Panes {
    pub fn new(app: ClientWindow) -> Self {
        Self {
            root: Tree::Leaf(app.plug.id),
            items: vec![Pane { name: None, app }],
            focus: 0,
            closing: false,
            zoom: false,
        }
    }

    pub fn active(&mut self) -> &mut ClientWindow {
        &mut self.items[self.focus].app
    }

    pub fn install(&mut self, layout: &Layout, windows: Vec<ClientWindow>) {
        let mut items = Vec::with_capacity(windows.len());
        let root = Tree::configured(&layout.root, &mut windows.into_iter(), &mut items);
        let focus = items
            .iter()
            .position(|pane| pane.name.as_deref() == Some(&layout.focus))
            .expect("validated layout focus");
        *self = Self {
            root,
            items,
            focus,
            closing: false,
            zoom: false,
        };
    }

    pub fn focus_named(&mut self, name: &str) -> Result<()> {
        self.focus = self
            .items
            .iter()
            .position(|pane| pane.name.as_deref() == Some(name))
            .with_context(|| format!("Unknown window {name}"))?;
        Ok(())
    }

    pub fn resize(&mut self, axis: Axis, delta: i32, area: Rect) -> Result<()> {
        ensure!(self.root.fits(area), "Terminal too small to resize");
        self.root
            .resize(self.items[self.focus].app.plug.id, axis, delta, area)
    }

    fn rects(&self, area: Rect) -> Vec<Rect> {
        let mut rects = Vec::with_capacity(self.items.len());
        self.root.place(area, &mut rects);
        rects
    }

    pub async fn split(
        &mut self,
        axis: Axis,
        area: Rect,
        api: &Api<'_>,
        config: &Config,
    ) -> Option<SplitOrigin> {
        let min = match axis {
            Axis::Columns => MIN_WINDOW_WIDTH,
            Axis::Rows => MIN_WINDOW_HEIGHT,
        };
        if !self.root.fits(area) || self.rects(area)[self.focus].length(axis) < 2 * min {
            self.active().notice = "Pane too small to split".into();
            return None;
        }
        if self.items.len() >= MAX_WINDOWS
            || self.root.path(self.items[self.focus].app.plug.id).len() >= MAX_SPLIT_DEPTH
        {
            self.active().notice = "Window or split depth limit reached".into();
            return None;
        }
        let pane = &mut self.items[self.focus];
        let mut app = pane.app.sibling(config);
        if let Err(e) = app.refresh(api, config).await {
            pane.app.notice = e.to_string();
            return None;
        }
        Some(self.insert_split(axis, app))
    }

    fn insert_split(&mut self, axis: Axis, app: ClientWindow) -> SplitOrigin {
        let origin = SplitOrigin {
            pane: self.items[self.focus].app.plug.id,
            zoom: self.zoom,
        };
        self.root.split(origin.pane, axis, app.plug.id);
        self.focus += 1;
        self.items.insert(self.focus, Pane { name: None, app });
        self.zoom = false;
        origin
    }

    pub fn dismiss_split(&mut self, origin: SplitOrigin) {
        self.close();
        if let Some(index) = self.items.iter().position(|p| p.app.plug.id == origin.pane) {
            self.focus = index;
            self.zoom = origin.zoom && self.items.len() > 1;
        }
    }

    pub fn close(&mut self) {
        if self.items.len() == 1 {
            return;
        }
        let removed = self.items.remove(self.focus);
        let previous = self.root.remove(removed.app.plug.id);
        self.focus -= usize::from(previous);
        self.zoom &= self.items.len() > 1;
        self.closing = false;
    }

    pub fn command(&mut self, key: Key, area: Rect) {
        match key {
            Key::Char('x') => self.closing = self.items.len() > 1,
            Key::Char('z') => self.zoom = !self.zoom && self.items.len() > 1,
            Key::Char('o') => self.focus = (self.focus + 1) % self.items.len(),
            _ => {
                // Arrow navigation still needs a complete, aligned tree when
                // the terminal is too small to draw all of its windows.
                let rects = self.rects(self.root.expand(area));
                let current = rects[self.focus];
                if let Some(index) = rects.into_iter().position(|r| current.adjacent(r, key)) {
                    self.focus = index;
                }
            }
        }
    }

    pub fn waiting_for_dashboard(&self, area: Rect) -> bool {
        if area.h == 0 || area.w == 0 {
            return false;
        }
        if self.zoom || !self.root.fits(area) {
            return self.items[self.focus].app.plug.waiting_for_dashboard();
        }
        self.items
            .iter()
            .any(|p| p.app.plug.waiting_for_dashboard())
    }

    fn unframed(&self, area: Rect) -> bool {
        (self.items.len() == 1 && self.items[0].name.is_none()) || area.h < 2 || area.w == 0
    }

    fn visible_rects(&self, area: Rect) -> impl Iterator<Item = (usize, Rect)> + use<> {
        let all = !self.unframed(area) && !self.zoom && self.root.fits(area);
        let rects = all.then(|| self.rects(area));
        let focus = self.focus;
        (0..self.items.len()).filter_map(move |i| match &rects {
            Some(rects) => Some((i, rects[i])),
            None => (i == focus).then_some((i, area)),
        })
    }

    pub(super) fn visible_windows(&self, area: Rect) -> Vec<crate::plugins::console::Window> {
        if area.w == 0 || area.h == 0 {
            return Vec::new();
        }
        let header = usize::from(!self.unframed(area));
        self.visible_rects(area)
            .map(|(i, rect)| {
                let pane = &self.items[i];
                crate::plugins::console::Window {
                    id: pane.app.plug.id,
                    name: pane.name.clone(),
                    focused: i == self.focus,
                    width: rect.w - usize::from(rect.x > 0),
                    height: rect.h - header,
                }
            })
            .collect()
    }

    pub fn frame(
        &mut self,
        config: &Config,
        area: Rect,
        theme: Theme,
        plugins: &plug::Client,
    ) -> (Frame, usize) {
        if self.unframed(area) {
            return (
                self.active()
                    .frame(config, (area.w, area.h), theme, plugins, 0, false),
                area.h,
            );
        }
        let small = !self.root.fits(area);
        let mut lines = vec![String::new(); area.h];
        let mut cursor = None;
        let mut height = 0;
        for (i, rect) in self.visible_rects(area) {
            let pane = &mut self.items[i];
            let active = i == self.focus;
            let border = usize::from(rect.x > 0);
            let w = rect.w - border;
            let h = rect.h - 1;
            let closing = active && self.closing;
            let (body, caret) =
                pane.app
                    .frame(config, (w, h), theme, plugins, rect.x + border, closing);
            let label = if closing {
                "Close pane? [y/N]".into()
            } else {
                let mode = if self.zoom {
                    " · zoom"
                } else if small {
                    " · small terminal"
                } else {
                    ""
                };
                let name = pane
                    .name
                    .as_ref()
                    .map(|name| format!(" · {name}"))
                    .unwrap_or_default();
                let pin = if pane.app.plug.pinned {
                    " · pinned"
                } else {
                    ""
                };
                format!(
                    "{} Pane {}{name}{pin}{mode}",
                    if active { "▶" } else { " " },
                    i + 1
                )
            };
            let header = if active {
                layout::highlight(&label, w)
            } else {
                layout::muted(&layout::clip(&label, w))
            };
            if active {
                height = h;
                if !self.closing {
                    cursor = caret
                        .filter(|&(r, c)| r < h && c < w)
                        .map(|(r, c)| (rect.y + 1 + r, rect.x + border + c));
                }
            }
            // Position styled cells directly so ANSI codes and wide text never
            // contribute to the next pane's horizontal offset.
            for (row, line) in std::iter::once(header).chain(body).take(rect.h).enumerate() {
                let out = &mut lines[rect.y + row];
                if border > 0 {
                    out.push_str(&format!("{}│", MoveToColumn(rect.x as u16)));
                }
                out.push_str(&line);
            }
        }
        ((lines, cursor), height)
    }
}
