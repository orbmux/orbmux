use crate::{
    catalog::Session,
    config::Config,
    ui::{
        layout::{self, Theme},
        terminal::list_index,
    },
};
use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use orbmux_protocol::workspaces::{Projects, UNASSIGNED};
use std::collections::BTreeMap;

fn workspace_rows(
    mut titles: Vec<String>,
    selected: usize,
    details: &[String],
    width: usize,
    height: usize,
    theme: Theme,
) -> Vec<String> {
    titles.push(if selected == titles.len() {
        "New workspace…".into()
    } else {
        "+ New workspace…".into()
    });
    layout::chooser(
        &["Workspaces".into()],
        &titles,
        selected,
        details,
        &["↑/↓ select", "digit / Enter switch", "q/Esc cancel"],
        (width, height),
        theme,
    )
}

fn workspace_name(
    text: &str,
    width: usize,
    height: usize,
    theme: Theme,
) -> (Vec<String>, Option<(usize, usize)>) {
    layout::name_form(
        "New workspace…",
        "Workspace name",
        text,
        "Enter create | Esc back",
        width,
        height,
        theme,
    )
}

/// Each terminal browses the shared workspaces with its own selection.
pub struct Browser {
    projects: Projects,
    names: BTreeMap<String, String>,
    current: Option<String>,
    active: Option<String>,
    selected: usize,
    name: Option<String>,
}

pub enum Choice {
    Stay,
    Cancel,
    Select(Option<String>),
}

impl Browser {
    pub fn open(
        config: &Config,
        active: Option<&str>,
        current: Option<String>,
        sessions: &BTreeMap<String, Session>,
    ) -> Result<Self> {
        let projects = Projects::load(config)?;
        let selected = match active {
            None => 0,
            Some(UNASSIGNED) => 1,
            Some(project) => projects
                .names()
                .position(|p| p == project)
                .map_or(0, |i| i + 2),
        };
        Ok(Self {
            projects,
            selected,
            current,
            active: active.map(str::to_owned),
            names: sessions
                .iter()
                .filter(|(_, s)| !s.archived)
                .map(|(key, s)| (key.clone(), s.session_name.clone()))
                .collect(),
            name: None,
        })
    }

    pub fn start_create(&mut self) {
        self.name = Some(String::new());
    }

    fn project(&self) -> Option<&str> {
        match self.selected {
            0 => None,
            1 => Some(UNASSIGNED),
            n => self.projects.names().nth(n - 2).map(String::as_str),
        }
    }

    pub fn frame(
        &self,
        w: usize,
        h: usize,
        theme: Theme,
        base_index: usize,
    ) -> (Vec<String>, Option<(usize, usize)>) {
        if let Some(name) = &self.name {
            return workspace_name(name, w, h, theme);
        }
        let titles = ["All sessions", "Unassigned"]
            .into_iter()
            .chain(self.projects.names().map(String::as_str))
            .enumerate()
            .map(|(i, name)| {
                let current = match self.active.as_deref() {
                    None => i == 0,
                    Some(UNASSIGNED) => i == 1,
                    Some(active) => i >= 2 && active == name,
                };
                let title = if current {
                    format!("{name} (current)")
                } else {
                    name.to_owned()
                };
                layout::numbered_label(base_index + i, &title)
            })
            .collect();
        let mut details = Vec::new();
        if let Some(project) = self.project() {
            let names: Vec<_> = self
                .names
                .iter()
                .filter(|(key, _)| self.projects.owner(key) == project)
                .map(|(_, name)| name.as_str())
                .collect();
            details.push(if names.is_empty() {
                "No sessions".into()
            } else {
                format!("Sessions: {}", names.join(", "))
            });
            if project != UNASSIGNED
                && self
                    .current
                    .as_ref()
                    .is_some_and(|key| self.projects.owner(key) == UNASSIGNED)
            {
                details.push("m add current session".into());
            }
        }
        (
            workspace_rows(titles, self.selected, &details, w, h, theme),
            None,
        )
    }

    pub fn key(&mut self, config: &Config, key: KeyEvent, base_index: usize) -> Result<Choice> {
        if let Some(name) = &mut self.name {
            match key.code {
                KeyCode::Esc => self.name = None,
                KeyCode::Backspace => {
                    name.pop();
                }
                KeyCode::Char(c)
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    name.push(c)
                }
                KeyCode::Enter => {
                    let name = name.trim();
                    let lock = config.lock_navigation()?;
                    let mut projects = Projects::load(config)?;
                    projects.create(name)?;
                    projects.save(config, &lock)?;
                    return Ok(Choice::Select(Some(name.into())));
                }
                _ => {}
            }
            return Ok(Choice::Stay);
        }
        let last = self.projects.names().len() + 2;
        if let Some(index) = list_index(key, base_index).filter(|i| *i < last) {
            self.selected = index;
            return Ok(Choice::Select(self.project().map(str::to_owned)));
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => return Ok(Choice::Cancel),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = last,
            KeyCode::Up | KeyCode::Char('k') => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.selected = (self.selected + 1).min(last),
            KeyCode::Enter if self.selected == last => self.name = Some(String::new()),
            KeyCode::Enter => return Ok(Choice::Select(self.project().map(str::to_owned))),
            KeyCode::Char('m') => {
                if let (Some(key), Some(project)) =
                    (&self.current, self.project().filter(|p| *p != UNASSIGNED))
                {
                    Projects::add(config, key, project)?;
                    return Ok(Choice::Select(Some(project.into())));
                }
            }
            _ => {}
        }
        Ok(Choice::Stay)
    }
}
