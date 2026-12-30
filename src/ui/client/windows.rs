//! Both :Window and user prefix mappings act on the current client tree.
use super::{Api, Axis, Config, Key, Panes, Rect, Result};
use crate::plugins::config::WindowAction;
use anyhow::ensure;

impl Panes {
    pub(super) async fn window_action(
        &mut self,
        action: WindowAction,
        area: Rect,
        api: &Api<'_>,
        config: &Config,
    ) -> Result<()> {
        use WindowAction::*;
        ensure!(
            self.active().native_reader.is_none(),
            "Window commands need a dashboard client"
        );
        self.active().plug.cancel_movement();
        self.active().notice.clear();
        match action {
            Focus(name) => self.focus_named(&name)?,
            Left => self.command(Key::Left, area),
            Right => self.command(Key::Right, area),
            Up => self.command(Key::Up, area),
            Down => self.command(Key::Down, area),
            Next => self.command(Key::Char('o'), area),
            Width(delta) => self.resize(Axis::Columns, delta, area)?,
            Height(delta) => self.resize(Axis::Rows, delta, area)?,
            Pin(pinned) => self.active().plug.pinned = pinned,
            Split | Vsplit => {
                let axis = if action == Split {
                    Axis::Rows
                } else {
                    Axis::Columns
                };
                self.split(axis, area, api, config).await;
            }
            Zoom | Close => {
                ensure!(self.items.len() > 1, "Only one window");
                self.command(Key::Char(if action == Close { 'x' } else { 'z' }), area);
            }
        }
        Ok(())
    }
}
