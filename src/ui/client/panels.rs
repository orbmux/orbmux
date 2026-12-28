//! Materialize a dashboard's declarative slots against the focused window.
//! Only the operator can use row numbers, open a target or change an archive.
//! Lua never receives row contents, sort order, settings or input events.
use super::*;
use crate::plugins::runtime::dashboard::panels::{Key as Binding, Page, Panels};
use crate::ui::sessions::SessionPanel;
use std::borrow::Cow;

impl ListMode {
    fn page(self, panels: Option<&Panels>, archived: bool) -> Cow<'_, Page> {
        if let Some(panels) = panels {
            let pages = match self {
                Self::Active => &panels.active,
                Self::Hosts => &panels.hosts,
                Self::Members => &panels.members,
                Self::Sessions => &panels.sessions,
            };
            return Cow::Borrowed(pages.page(archived));
        }
        // --clean and direct reader navigation are usable even when the
        // entire plugin runtime is unavailable.
        let mut keys = std::collections::BTreeMap::from([
            ("j".into(), Binding::Next),
            ("k".into(), Binding::Previous),
            ("n".into(), Binding::New),
        ]);
        let mut hints = vec!["@open", "@archive"];
        let (title, empty) = if self == Self::Sessions {
            keys.insert("Tab".into(), Binding::Archives);
            keys.insert("Esc".into(), Binding::Back);
            hints = vec![
                "@archive",
                "@delete",
                "@open",
                if archived {
                    "Tab active"
                } else {
                    "Tab archived"
                },
                "n new session",
                "Esc all threads",
                "@switch",
            ];
            if archived {
                (Some("Archived sessions"), "No archived sessions")
            } else {
                (Some("Active sessions"), "No active sessions")
            }
        } else {
            keys.insert("A".into(), Binding::Archives);
            keys.insert("p".into(), Binding::Pairs);
            hints.extend([if archived { "A active" } else { "A archived" }, "@switch"]);
            if self == Self::Members {
                keys.insert("Esc".into(), Binding::Back);
                hints.extend(["Esc sessions", "@new"]);
            } else {
                keys.insert("s".into(), Binding::Sessions);
                keys.insert("Tab".into(), Binding::Panels);
                hints.extend(["s sessions", "@new", "@tab"]);
            }
            hints.extend(["@pairs", "? keys"]);
            if archived {
                (Some("Archived threads"), "No archived threads")
            } else {
                (None, "No active sessions")
            }
        };
        Cow::Owned(Page {
            keys,
            hints: hints.into_iter().map(str::to_owned).collect(),
            title: title.map(str::to_owned),
            empty: empty.into(),
            empty_session: Some("No threads".into()),
            activity: true,
            model: true,
        })
    }
}

impl Page {
    fn binding(&self, code: Key) -> Option<Binding> {
        match code {
            Key::Down => Some(Binding::Next),
            Key::Up => Some(Binding::Previous),
            Key::Tab => self.keys.get("Tab").copied(),
            Key::Esc => self.keys.get("Esc").copied(),
            Key::Char(c) => self.keys.get(&c.to_string()).copied(),
            _ => None,
        }
    }

    fn key_for(&self, action: Binding) -> Option<&str> {
        self.keys
            .iter()
            .find_map(|(lhs, &rhs)| (rhs == action).then_some(lhs.as_str()))
    }
}

impl ClientWindow {
    fn archived_page(&self) -> bool {
        if self.list_mode == ListMode::Sessions {
            self.sessions.archived
        } else {
            self.list.as_ref().is_some_and(|s| s.archived_threads)
        }
    }

    pub(super) fn panel_help(&self) -> Vec<String> {
        let page = self
            .list_mode
            .page(self.plug.panels(), self.archived_page());
        let mut keys = vec!["a archive · r restore".to_owned()];
        if self.list_mode == ListMode::Sessions {
            keys.push("d delete session".into());
            keys.push("F2 edit session directory".into());
        }
        for (lhs, binding) in &page.keys {
            let action = match binding {
                Binding::Next => "next row",
                Binding::Previous => "previous row",
                Binding::Sessions => "sessions",
                Binding::Archives => "active / archived",
                Binding::New => "new",
                Binding::Pairs => "pairs",
                Binding::Panels => "hosts / sessions",
                Binding::Back => "back",
            };
            keys.push(format!("{lhs} {action}"));
        }
        keys
    }

    fn panel_hints(&self, page: &Page, width: usize) -> Vec<String> {
        let sessions = self.list_mode == ListMode::Sessions;
        let count = self.list.as_ref().map_or(0, |list| list.rows.len());
        let populated = if sessions {
            self.sessions.current().is_some()
        } else {
            count != 0
        };
        page.hints
            .iter()
            .filter_map(|s| {
                Some(match s.as_str() {
                    "@open" if populated => if sessions {
                        "digit / Enter threads"
                    } else {
                        "digit / Enter open"
                    }
                    .into(),
                    "@delete" if sessions && populated => "d delete".into(),
                    "@archive" if populated && self.archived_page() => "r restore".into(),
                    "@archive" if populated => {
                        terminal::archive_hint(&self.settings).unwrap_or_else(|| "a archive".into())
                    }
                    "@switch" if self.has_tmux_target => format!(
                        "{} switch view",
                        self.settings.sequence(&self.settings.toggle)
                    ),
                    "@new" => {
                        let item = if sessions || self.current_session().is_none() {
                            "session"
                        } else {
                            "thread"
                        };
                        let key = if !sessions && self.has_tmux_target {
                            self.settings.sequence(&self.settings.new_window)
                        } else {
                            page.key_for(Binding::New)?.to_owned()
                        };
                        format!("{key} new {item}")
                    }
                    "@tab" if width >= 60 => {
                        let target = if self.list_mode == ListMode::Hosts {
                            "sessions"
                        } else {
                            "host"
                        };
                        format!("{} {target}", page.key_for(Binding::Panels)?)
                    }
                    "@pairs" if width >= 80 && count > 1 => {
                        format!("{} pairs", page.key_for(Binding::Pairs)?)
                    }
                    _ if s.starts_with('@') => return None,
                    _ => s.clone(),
                })
            })
            .chain(
                (sessions
                    && self
                        .sessions
                        .current()
                        .is_some_and(|s| s.deletion_pending.is_none()))
                .then(|| "F2 directory".to_owned()),
            )
            .collect()
    }

    pub(super) async fn panel_keypress(
        &mut self,
        api: &Api<'_>,
        config: &Config,
        key: KeyEvent,
    ) -> Result<()> {
        // Local mappings are single printable keys. A modified key is a
        // host chord and must not invoke the mapping for its base character.
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            && matches!(key.code, Key::Char(_))
        {
            return Ok(());
        }
        let binding = self
            .list_mode
            .page(self.plug.panels(), self.archived_page())
            .binding(key.code);
        let sessions = self.list_mode == ListMode::Sessions;
        let Some(list) = &mut self.list else {
            return Ok(());
        };
        match (key.code, binding) {
            (Key::Enter, _) if sessions => {
                if self.sessions.current().is_some() {
                    self.open_session(api, config).await?;
                }
            }
            (Key::Enter, _) if list.index().is_some() => {
                let target = list.selected.clone();
                self.open(api, target).await?;
            }
            (Key::Char('d'), _) if sessions && self.sessions.current().is_some() => {
                self.screen =
                    Screen::Delete(Deletion::preview(api, self.sessions.selected.clone()).await?);
            }
            (_, Some(Binding::New)) if sessions => self.create_session_form(config),
            (_, Some(Binding::New)) => self.new_thread(api, config).await?,
            (_, Some(Binding::Pairs)) if list.index().is_some() => {
                self.screen = Screen::Pairs(
                    super::super::pairs::Picker::open(api, list.selected.clone()).await?,
                );
            }
            (_, Some(Binding::Archives)) if sessions => {
                self.sessions.archived = !self.sessions.archived;
                self.sessions.reconcile();
            }
            (_, Some(Binding::Archives)) => {
                list.archived_threads = !list.archived_threads;
                list.scroll = 0;
                self.refresh(api, config).await?;
            }
            (_, Some(Binding::Next | Binding::Previous)) => {
                let up = binding == Some(Binding::Previous);
                if sessions {
                    self.sessions.move_selection(up);
                } else {
                    if let Some(i) = list.index() {
                        let next = if up {
                            i.saturating_sub(1)
                        } else {
                            (i + 1).min(list.rows.len() - 1)
                        };
                        list.selected = address(&list.rows[next]);
                    } else if let Some(first) = list.rows.first() {
                        list.selected = address(first);
                    }
                    list.awaiting_selection = false;
                }
            }
            (_, Some(Binding::Back)) => {
                if sessions {
                    self.list_mode = ListMode::Active;
                } else {
                    list.archived_threads = false;
                    self.list_mode = ListMode::Sessions;
                    if let Some(s) = self.sessions.records.get(&self.sessions.selected) {
                        self.sessions.archived = s.archived;
                    }
                }
                self.refresh(api, config).await?;
            }
            (_, Some(Binding::Sessions)) => {
                self.show_sessions();
                self.refresh(api, config).await?;
            }
            (_, Some(Binding::Panels)) => {
                self.list_mode = if self.list_mode == ListMode::Hosts {
                    ListMode::Active
                } else {
                    ListMode::Hosts
                };
                list.scroll = 0;
                self.refresh(api, config).await?;
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn list_frame(&mut self, host: &str, w: usize, h: usize, theme: Theme) -> Frame {
        let page = self
            .list_mode
            .page(self.plug.panels(), self.archived_page());
        let hints = self.panel_hints(&page, w);
        let list = self.list.as_mut().expect("a panel view has row slots");
        let at = now();
        let offline = |name: &str| {
            let host = self.hosts.iter().find(|h| h.host == name && !h.online)?;
            Some(match host.last_contact {
                Some(t) => format!("offline · last contact {}", layout::age(t, at)),
                None => "offline · never contacted".into(),
            })
        };
        if self.list_mode == ListMode::Sessions {
            return (
                self.sessions.frame(
                    SessionPanel {
                        host,
                        threads: &list.rows,
                        base_index: self.settings.base_index,
                        title: page.title.as_deref(),
                        empty: &page.empty,
                        hints,
                    },
                    (w, h),
                    theme,
                    offline,
                ),
                None,
            );
        }
        let focus = dashboard::ThreadFocus {
            selected: list.selected.split_once('/'),
            current: self.current_thread.split_once('/'),
        };
        let mut body = Vec::new();
        let empty_session = page.empty_session.as_deref().unwrap_or("No threads");
        if list.archived_threads && list.rows.is_empty() {
            body.push(clip(&page.empty, w));
        } else if let Some(title) = &page.title {
            body.push(clip(title, w));
        }
        let mut highlight = None;
        let mut numbers = self.settings.base_index..;
        let mut panel = |threads: &[ThreadSummary], scope: Panel| {
            if !body.is_empty() {
                body.push(String::new());
            }
            let rows = scope.threads(threads).zip(&mut numbers);
            let (lines, range) = dashboard::RowSlots {
                width: w,
                activity: page.activity,
                model: page.model,
                empty: empty_session,
            }
            .render(rows, scope, focus, at, theme, offline);
            if let Some(range) = range {
                highlight = Some(body.len() + range.start..body.len() + range.end);
            }
            body.extend(lines);
        };
        if self.list_mode == ListMode::Hosts {
            for host in &self.hosts {
                panel(&list.rows, Panel::Host(&host.host));
            }
        } else {
            for group in list.rows.chunk_by(|a, b| {
                session_panel(a, &self.ancestors) == session_panel(b, &self.ancestors)
            }) {
                panel(group, session_panel(&group[0], &self.ancestors));
            }
            for session in &list.empty_sessions {
                if !body.is_empty() {
                    body.push(String::new());
                }
                body.push(layout::muted(&clip(
                    &format!("{} / {}", session.session_host, session.session_name),
                    w,
                )));
                body.push(layout::muted(&clip(&format!("  {empty_session}"), w)));
            }
        }
        if !list.archived_threads
            && list.rows.is_empty()
            && list.empty_sessions.is_empty()
            && self.list_mode != ListMode::Hosts
        {
            let empty = match &self.workspace {
                Some(project) => format!(
                    "{} · No sessions",
                    if project.is_empty() {
                        "Unassigned"
                    } else {
                        project
                    }
                ),
                None => page.empty.clone(),
            };
            body.push(clip(&empty, w));
        }
        let mut footer = layout::shortcuts(hints, w);
        footer.truncate(h.saturating_sub(1));
        let room = h.saturating_sub(footer.len());
        if let Some(range) = highlight {
            list.scroll = list
                .scroll
                .max(range.end.saturating_sub(room))
                .min(range.start);
        }
        list.scroll = list.scroll.min(body.len().saturating_sub(room));
        let mut lines: Vec<_> = body.into_iter().skip(list.scroll).take(room).collect();
        lines.resize(room, String::new());
        lines.extend(footer);
        lines.truncate(h);
        (lines, None)
    }
}
