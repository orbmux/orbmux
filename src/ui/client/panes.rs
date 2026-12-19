use super::{Api, Config, Dashboard, Frame, Key, Theme, layout, plug};
use crossterm::cursor::MoveToColumn;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Axis {
    Columns,
    Rows,
}

#[derive(Clone, Copy)]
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

    fn half(mut self, axis: Axis, second: bool) -> Self {
        let (offset, size) = match axis {
            Axis::Columns => (&mut self.x, &mut self.w),
            Axis::Rows => (&mut self.y, &mut self.h),
        };
        let first = *size / 2;
        if second {
            *offset += first;
            *size -= first;
        } else {
            *size = first;
        }
        self
    }

    fn fits(self) -> bool {
        self.w >= 25 && self.h >= 9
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
    // Each step selects the first or second half of a parent split.
    path: Vec<(Axis, bool)>,
    pub app: Dashboard,
}

impl Pane {
    fn rect(&self, area: Rect) -> Rect {
        self.path
            .iter()
            .fold(area, |r, &(axis, second)| r.half(axis, second))
    }
}

pub(super) struct Panes {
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
    pub fn new(app: Dashboard) -> Self {
        Self {
            items: vec![Pane { path: vec![], app }],
            focus: 0,
            closing: false,
            zoom: false,
        }
    }

    pub fn active(&mut self) -> &mut Dashboard {
        &mut self.items[self.focus].app
    }

    pub async fn split(
        &mut self,
        axis: Axis,
        area: Rect,
        api: &Api<'_>,
        config: &Config,
    ) -> Option<SplitOrigin> {
        let pane = &mut self.items[self.focus];
        if !pane.rect(area).half(axis, false).fits()
            || self.items.iter().any(|p| !p.rect(area).fits())
        {
            self.active().notice = "Pane too small to split".into();
            return None;
        }
        let pane = &mut self.items[self.focus];
        let mut app = pane.app.sibling(config);
        if let Err(e) = app.refresh(api, config).await {
            pane.app.notice = e.to_string();
            return None;
        }
        let origin = SplitOrigin {
            pane: pane.app.plug.id,
            zoom: self.zoom,
        };
        let mut path = pane.path.clone();
        pane.path.push((axis, false));
        path.push((axis, true));
        self.focus += 1;
        self.items.insert(self.focus, Pane { path, app });
        self.zoom = false;
        Some(origin)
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
        let mut parent = self.items.remove(self.focus).path;
        let (_, second) = parent.pop().unwrap();
        // Promote the entire sibling subtree into the vacated parent.
        for pane in &mut self.items {
            if pane.path.starts_with(&parent) {
                pane.path.remove(parent.len());
            }
        }
        self.focus -= usize::from(second);
        self.zoom = false;
    }

    pub fn command(&mut self, key: Key, area: Rect) {
        let current = self.items[self.focus].rect(area);
        match key {
            Key::Char('x') => self.closing = self.items.len() > 1,
            Key::Char('z') => self.zoom = !self.zoom && self.items.len() > 1,
            Key::Char('o') => self.focus = (self.focus + 1) % self.items.len(),
            _ => {
                if let Some(index) = self
                    .items
                    .iter()
                    .position(|p| current.adjacent(p.rect(area), key))
                {
                    self.focus = index;
                }
            }
        }
    }

    pub fn frame(
        &mut self,
        config: &Config,
        area: Rect,
        theme: Theme,
        plugins: &plug::Client,
    ) -> (Frame, usize) {
        if self.items.len() == 1 || area.h < 2 || area.w == 0 {
            return (
                self.active()
                    .frame(config, (area.w, area.h), theme, plugins, 0, false),
                area.h,
            );
        }
        let small = self.items.iter().any(|p| !p.rect(area).fits());
        let mut lines = vec![String::new(); area.h];
        let mut cursor = None;
        let mut height = 0;
        for (i, pane) in self.items.iter_mut().enumerate() {
            let active = i == self.focus;
            let rect = if small || self.zoom {
                if !active {
                    continue;
                }
                area
            } else {
                pane.rect(area)
            };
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
                format!("{} Pane {}{mode}", if active { "▶" } else { " " }, i + 1)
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
