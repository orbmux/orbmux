//! A tab owns its panes for their entire lifetime. Only the active tree receives
//! input, catalog updates and drawing callbacks. Pane IDs are unique across
//! every tab, independently of tab order and user-visible names.
use super::{Api, Config, Frame, Panes, Rect, Result, Screen, Theme, layout, plug, refresh};
use crate::plugins::{
    config::TabAction,
    runtime::{PickerTab, Summary},
};
use anyhow::{Context, ensure};

const MAX_TABS: usize = 16;

struct Page {
    id: String,
    name: String,
    panes: Panes,
    resume: Option<usize>,
}

pub(super) struct Tabs {
    pages: Vec<Page>,
    next_id: u64,
    current: usize,
    pub closing: bool,
}

impl Tabs {
    pub fn new(panes: Panes, name: String) -> Self {
        let mut tabs = Self {
            pages: Vec::new(),
            next_id: 1,
            current: 0,
            closing: false,
        };
        tabs.push(name, panes, None);
        tabs
    }

    fn push(&mut self, name: String, panes: Panes, resume: Option<usize>) {
        self.pages.push(Page {
            id: format!("tab-{}", self.next_id),
            name,
            panes,
            resume,
        });
        self.next_id += 1;
    }

    pub fn panes(&mut self) -> &mut Panes {
        &mut self.pages[self.current].panes
    }

    pub fn all(&mut self) -> impl Iterator<Item = &mut Panes> {
        self.pages.iter_mut().map(|page| &mut page.panes)
    }

    pub fn name(&self) -> &str {
        &self.pages[self.current].name
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.pages.iter().map(|page| page.name.as_str())
    }

    pub(super) fn active_panes(&self) -> &Panes {
        &self.pages[self.current].panes
    }

    pub(super) fn picker_tabs(&self, visible: &[Summary]) -> Vec<PickerTab> {
        self.pages
            .iter()
            .enumerate()
            .map(|(index, page)| {
                let focus = &page.panes.items[page.panes.focus].app;
                // Other tabs may be suspended in a different workspace. Only
                // use their session key to look up the invoking pane's labels.
                let (workspace_name, session_name) = focus
                    .current_session()
                    .and_then(|(key, _)| {
                        let (host, id) = key.split_once('/')?;
                        visible
                            .iter()
                            .find(|row| row.session_host == host && row.session_id == id)
                    })
                    .map(|row| (row.workspace_name.clone(), row.session_name.clone()))
                    .unwrap_or_default();
                PickerTab {
                    id: page.id.clone(),
                    name: page.name.clone(),
                    workspace_name,
                    session_name,
                    active: index == self.current,
                    windows: page.panes.items.len(),
                }
            })
            .collect()
    }

    pub(super) fn picker_tab_name(&self, id: &str) -> Option<String> {
        self.pages
            .iter()
            .find(|page| page.id == id)
            .map(|page| page.name.clone())
    }

    pub fn draft_windows(&self) -> Vec<Option<String>> {
        // A named attachment layout can have slots with the same names
        // as the ordinary home. Qualify those before checking a reload.
        let mut keep = Vec::new();
        let mut max_unnamed = 0;
        for page in &self.pages {
            let mut unnamed = 0;
            for pane in &page.panes.items {
                if pane.app.has_private_input() {
                    if let Some(layout) = &pane.app.plug.layout_name {
                        keep.push(Some(format!(
                            "{layout}/{}",
                            pane.name.as_deref().unwrap_or_default()
                        )));
                    } else if let Some(name) = &pane.name {
                        keep.push(Some(name.clone()));
                    } else {
                        unnamed += 1;
                    }
                }
            }
            max_unnamed = max_unnamed.max(unnamed);
        }
        keep.extend(std::iter::repeat_n(None, max_unnamed));
        keep
    }

    fn header(&self, height: usize) -> bool {
        height > 1 && (self.pages.len() > 1 || self.pages[0].name != "main")
    }

    pub fn area(&self, width: usize, height: usize) -> Rect {
        Rect::new(width, height - usize::from(self.header(height)))
    }

    pub fn frame(
        &mut self,
        config: &Config,
        width: usize,
        height: usize,
        theme: Theme,
        plugins: &plug::Client,
    ) -> (Frame, usize) {
        let area = self.area(width, height);
        let ((mut lines, mut cursor), h) = self.panes().frame(config, area, theme, plugins);
        if self.header(height) {
            let name = &self.pages[self.current].name;
            let title = if self.closing {
                cursor = None;
                format!("Close tab? [y/N] · {name}")
            } else {
                let mut title = format!("Tab {} · {name}", self.current + 1);
                if self.pages[self.current].resume.is_some() {
                    title.push_str("   :Tab resume");
                }
                for (i, page) in self.pages.iter().enumerate() {
                    if i != self.current {
                        title.push_str(&format!("   {} {}", i + 1, page.name));
                    }
                }
                title
            };
            lines.insert(
                0,
                layout::paint(&layout::clip(&title, width), theme.active_label.bold()),
            );
            cursor = cursor.map(|(row, col)| (row + 1, col));
        }
        ((lines, cursor), h)
    }

    fn find(&self, name: &str) -> Option<usize> {
        self.pages.iter().position(|page| page.name == name)
    }

    fn automatic_name(&self) -> String {
        (2..)
            .map(|i| format!("tab{i}"))
            .find(|name| self.find(name).is_none())
            .unwrap()
    }

    // Keep an attachment's return path on its own tab. Repeated visits
    // can reuse that dashboard until the user opens something over it.
    pub fn reuse_dashboard(
        &mut self,
        layout: Option<&str>,
        config: &Config,
        list: &refresh::List,
    ) -> Result<bool> {
        let active = &self.pages[self.current].panes;
        let workspace = &active.items[active.focus].app.workspace;
        let reusable = |page: &Page| {
            !page.panes.closing
                && page.panes.items.iter().all(|pane| {
                    let app = &pane.app;
                    app.plug.layout_name.as_deref() == layout
                        && app.workspace == *workspace
                        && app.at_attachment_home()
                })
        };
        let index = if reusable(&self.pages[self.current]) {
            self.current
        } else if let Some(index) = self
            .pages
            .iter()
            .position(|page| page.resume == Some(self.current) && reusable(page))
        {
            index
        } else {
            ensure!(self.pages.len() < MAX_TABS, "Tab limit reached");
            return Ok(false);
        };
        Self::reconcile(&mut self.pages[index].panes, config, list)?;
        if index != self.current {
            self.suspend();
            self.current = index;
        }
        Ok(true)
    }

    pub fn open_dashboard(&mut self, panes: Panes) {
        let name = self.automatic_name();
        self.suspend();
        self.push(name, panes, Some(self.current));
        self.current = self.pages.len() - 1;
    }

    pub async fn action(
        &mut self,
        action: TabAction,
        plugins: &plug::Client,
        api: &Api<'_>,
        config: &Config,
    ) -> Result<()> {
        let app = self.panes().active();
        ensure!(
            app.native_reader.is_none(),
            "Tab commands need a dashboard client"
        );
        app.notice.clear();
        let count = self.pages.len();
        let restoring = matches!(action, TabAction::Resume);
        let index = match action {
            TabAction::New(name) => {
                let name = name.unwrap_or_else(|| self.automatic_name());
                ensure!(self.find(&name).is_none(), "Tab {name} already exists");
                ensure!(count < MAX_TABS, "Tab limit reached");
                let mut app = self.panes().active().sibling(config);
                plugins.bind(&mut app);
                app.refresh(api, config).await?;
                let mut panes = Panes::new(app);
                plugins.arrange(&mut panes, config);
                self.push(name, panes, None);
                count
            }
            TabAction::Rename(name) => {
                ensure!(
                    self.find(&name).is_none_or(|i| i == self.current),
                    "Tab {name} already exists"
                );
                self.pages[self.current].name = name;
                return Ok(());
            }
            TabAction::Select(name) => self
                .find(&name)
                .with_context(|| format!("Unknown tab {name}"))?,
            TabAction::Resume => self.pages[self.current]
                .resume
                .context("No suspended tab")?,
            TabAction::Next => (self.current + 1) % count,
            TabAction::Prev => (self.current + count - 1) % count,
            TabAction::Close => {
                ensure!(
                    count > 1,
                    "Only one tab · {}",
                    self.panes().active().home_exit_hint()
                );
                ensure!(
                    !self
                        .panes()
                        .items
                        .iter()
                        .any(|pane| pane.app.has_private_input()),
                    "Tab has an unsent draft"
                );
                self.closing = true;
                return Ok(());
            }
        };
        if index != self.current {
            if restoring {
                self.restore_suspended(index, api, config).await;
            } else if index < count {
                self.resume(index, api, config).await?;
            }
            self.suspend();
            self.current = index;
        }
        Ok(())
    }

    fn suspend(&mut self) {
        for pane in &mut self.panes().items {
            pane.app.pending = None;
            pane.app.plug.suspend();
        }
    }

    // :Tab resume must be able to recover the local editor even when one
    // of the suspended readers or the catalog has gone away. Drop stale
    // targets until the regular refresh can verify them again.
    async fn restore_suspended(&mut self, index: usize, api: &Api<'_>, config: &Config) {
        let refresh = self.resume(index, api, config);
        if matches!(
            tokio::time::timeout(std::time::Duration::from_secs(1), refresh).await,
            Ok(Ok(()))
        ) {
            return;
        }
        for pane in &mut self.pages[index].panes.items {
            let app = &mut pane.app;
            if let Some(list) = &mut app.list {
                list.rows.clear();
                list.empty_sessions.clear();
                list.awaiting_selection = true;
            }
            app.clear_dashboard_data();
            app.plug.observe(Vec::new());
            app.plug.reconcile_panel();
            app.connection_error = "Disconnected · retrying".into();
        }
    }

    // Reconcile all scopes against one fresh snapshot before dispatching
    // queued keys. A failed read leaves the current tab usable.
    async fn resume(&mut self, index: usize, api: &Api<'_>, config: &Config) -> Result<()> {
        let panes = &mut self.pages[index].panes;
        let readers = panes
            .items
            .iter_mut()
            .filter_map(|pane| match &mut pane.app.screen {
                Screen::Thread(reader) => Some(reader.refresh(api, false)),
                _ => None,
            });
        let (list, _) = tokio::try_join!(
            refresh::List::load(api),
            futures_util::future::try_join_all(readers)
        )?;
        Self::reconcile(panes, config, &list)
    }

    pub fn reconcile(panes: &mut Panes, config: &Config, list: &refresh::List) -> Result<()> {
        for pane in &mut panes.items {
            let app = &mut pane.app;
            app.pending = None;
            let selected = app
                .list
                .as_ref()
                .and_then(|list| list.selection())
                .map(super::address);
            app.apply_list(config, app.list_mode, list.clone())?;
            if let Some(previous) = selected
                && let Some(native) = &mut app.list
                && (native.selected != previous || native.index().is_none())
            {
                // A queued Enter must never open the replacement row.
                native.selected.clear();
                native.awaiting_selection = true;
                app.notice = "Thread no longer visible · j/k select".into();
            }
            app.plug.reconcile_panel();
            app.connection_error.clear();
        }
        Ok(())
    }

    pub async fn confirm_close(
        &mut self,
        plugins: &plug::Client,
        api: &Api<'_>,
        config: &Config,
    ) -> Result<()> {
        let next = if self.current + 1 < self.pages.len() {
            self.current + 1
        } else {
            self.current - 1
        };
        self.resume(next, api, config).await?;
        plugins.close_tab(self.panes())?;
        self.pages.remove(self.current);
        for page in &mut self.pages {
            page.resume = page
                .resume
                .filter(|&i| i != self.current)
                .map(|i| i - usize::from(i > self.current));
        }
        self.current = self.current.min(next);
        Ok(())
    }
}
