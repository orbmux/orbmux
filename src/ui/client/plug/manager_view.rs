use super::*;
use crate::plugins::{git::plain, graph::Graph};

pub(super) enum Choice {
    Stay,
    Close,
    Preview(Action, Option<String>),
    Confirm(Box<Plan>),
}

struct Row {
    name: String,
    state: &'static str,
    independent: bool,
    details: Vec<String>,
}

enum Page {
    List,
    Text(Vec<String>),
    Review(Box<Plan>),
}

pub(super) struct ManagerView {
    init: PathBuf,
    registry: Rc<Registry>,
    rows: Vec<Row>,
    selected: usize,
    expanded: bool,
    page: Page,
    scroll: usize,
    diff: bool,
    diagnostics: Vec<String>,
    pub request: u64,
    pub newer: bool,
    pub stay_open: bool,
    pub open_diff: bool,
    clean: bool,
}

impl ManagerView {
    pub fn new(
        roots: &Roots,
        registry: Rc<Registry>,
        settings: &Settings,
        newer: bool,
        clean: bool,
    ) -> Self {
        let mut view = Self {
            init: roots.config.join("init.lua"),
            registry: Rc::default(),
            rows: vec![],
            selected: 0,
            expanded: false,
            page: Page::List,
            scroll: 0,
            diff: false,
            diagnostics: vec![],
            request: 0,
            newer,
            stay_open: false,
            open_diff: false,
            clean,
        };
        view.refresh(registry, settings);
        view
    }

    pub fn refresh(&mut self, registry: Rc<Registry>, settings: &Settings) {
        self.registry = registry.clone();
        self.diagnostics = registry.diagnostics.clone();
        for lhs in registry.tabs.keys.keys() {
            if let Some(builtin) = terminal::reserved(settings, lhs) {
                self.diagnostics.push(format!(
                    "{lhs} · built-in {builtin} takes priority over plug.tabs"
                ));
            }
        }
        if let Some(layout) = &registry.layout {
            for lhs in layout.keys.keys() {
                if let Some(builtin) = terminal::reserved(settings, lhs) {
                    self.diagnostics.push(format!(
                        "{lhs} · built-in {builtin} takes priority over plug.layout"
                    ));
                } else if registry.tabs.keys.contains_key(lhs) {
                    self.diagnostics
                        .push(format!("{lhs} · plug.tabs takes priority over plug.layout"));
                }
            }
        }
        for (lhs, binding) in &registry.keys {
            let winner = if let Some(builtin) = terminal::reserved(settings, lhs) {
                format!("built-in {builtin}")
            } else if registry.tabs.keys.contains_key(lhs) {
                "plug.tabs".into()
            } else if registry
                .layout
                .as_ref()
                .is_some_and(|layout| layout.keys.contains_key(lhs))
            {
                "plug.layout".into()
            } else {
                continue;
            };
            self.diagnostics.push(format!(
                "{lhs} · {winner} takes priority over {}",
                binding.owner
            ));
        }
        self.rebuild(&registry.graph);
    }

    fn rebuild(&mut self, graph: &Graph) {
        let selected = self.rows.get(self.selected).map(|row| row.name.clone());
        let registry = &self.registry;
        let mut rows = Vec::new();
        for node in &graph.nodes {
            let name = &node.name;
            let source = match &node.source {
                Source::Git(url) => url.clone(),
                Source::Script { source, path } => format!("{source}/{}", path.display()),
                Source::Bundled => crate::plugins::BUNDLED_DASHBOARD_ID.into(),
                Source::Local(path) | Source::Personal(path) => path.display().to_string(),
            };
            let entry = match &node.source {
                Source::Script { source, .. } => registry.lock.distributions.get(source),
                _ => registry.lock.plugins.get(name),
            };
            let error = node
                .error
                .as_ref()
                .or_else(|| registry.diagnostics.iter().find(|line| line.contains(name)));
            let state = if !node.enabled {
                "Disabled"
            } else if !matches!(node.source, Source::Script { .. })
                && entry.is_some_and(|entry| {
                    entry.source != source || entry.requested != node.requested
                })
            {
                "Replacement pending"
            } else if node.error.is_some() {
                "Blocked"
            } else if registry.loaded.contains_key(name) {
                "Loaded"
            } else if registry.deferred.contains(name) {
                "On demand"
            } else if matches!(node.source, Source::Git(_)) && entry.is_none() {
                "Missing"
            } else if matches!(node.source, Source::Local(_))
                && error.is_none_or(|e| e.contains("approval"))
            {
                "Local review"
            } else {
                "Blocked"
            };
            let mut details = vec![
                format!("Source  {source}"),
                format!("Config  {}", node.origin.display()),
            ];
            if let Some(entry) = entry {
                details.push(format!(
                    "Locked  {} {} {}",
                    entry.source, entry.requested, entry.commit
                ));
            }
            let tracking = manager::explain::tracking(graph, &registry.lock, node);
            if let Some(mode) = tracking {
                details.push(format!("Requested  {}", node.requested));
                details.push(format!("Tracking  {}", mode.label));
                if mode.can_follow {
                    details.push(format!("u upstream · f follow · :Plug follow {name}"));
                }
            }
            if !node.dependencies.is_empty() {
                details.push(format!("Dependencies  {}", node.dependencies.join(", ")));
            }
            let triggers: Vec<_> = node
                .cmd
                .iter()
                .chain(&node.event)
                .chain(node.keys.iter().map(|k| &k.lhs))
                .cloned()
                .collect();
            if !triggers.is_empty() {
                details.push(format!("Triggers  {}", triggers.join(", ")));
            }
            if let Some(elapsed) = registry.loaded.get(name) {
                details.push(format!("Loaded in {:.2} ms", elapsed.as_secs_f64() * 1000.));
                if registry
                    .previews
                    .get(name)
                    .is_some_and(|access| access.granted())
                {
                    details.push(format!("Excerpts enabled · :Plug revoke {name}"));
                } else {
                    details.push(format!("Excerpts off · :Plug previews {name}"));
                }
            }
            if let Some(reason) = error {
                details.push(reason.clone());
            }
            rows.push(Row {
                name: name.clone(),
                state,
                independent: tracking.is_some_and(|mode| mode.independent),
                details,
            });
        }
        for (name, entry) in &registry.lock.plugins {
            if graph.get(name).is_none() {
                rows.push(Row {
                    name: name.clone(),
                    state: "Unused",
                    independent: false,
                    details: vec![format!("Source  {}", entry.source), entry.commit.clone()],
                });
            }
        }
        rows.sort_by_key(|row| match row.state {
            "Replacement pending" | "Missing" | "Local review" => 0,
            "Blocked" => 1,
            "On demand" => 2,
            "Loaded" => 3,
            "Disabled" => 4,
            _ => 5,
        });
        self.selected = rows
            .iter()
            .position(|row| Some(&row.name) == selected.as_ref())
            .unwrap_or_default();
        self.rows = rows;
    }

    fn page(&mut self, page: Page) {
        self.page = page;
        self.scroll = 0;
        self.diff = false;
        self.request = 0;
    }

    pub fn busy(&mut self, request: u64, action: Action) {
        self.page(Page::Text(vec![format!("{action:?}…")]));
        self.request = request;
    }

    pub fn explanation(&mut self, lines: Vec<String>) {
        // Runtime diagnostics can contain Lua errors and private paths.
        self.page(Page::Text(lines));
    }

    pub fn report(&mut self, mut lines: Vec<String>) {
        lines.extend(self.diagnostics.clone());
        self.page(Page::Text(lines));
    }

    pub fn health(&mut self, mut lines: Vec<String>, profile: Vec<String>) {
        if !lines.is_empty() {
            lines.push("Fix the callback at the reported location, then :Plug reload".into());
        }
        let registry = &self.registry;
        if let Some(layout) = &registry.layout {
            for (window, choice) in layout.windows() {
                lines.push(format!(
                    "Window {window} · {} / {}",
                    choice.plugin, choice.view
                ));
            }
        }
        for (role, choice) in [
            ("Dashboard", &registry.dashboard),
            ("Reader", &registry.reader),
            ("Composer", &registry.composer),
        ] {
            if let Some(Ok(choice)) = choice {
                lines.push(format!("{role} · {} / {}", choice.plugin, choice.view));
            }
        }
        lines.extend(
            registry
                .watching
                .iter()
                .map(|name| format!("Watching · {name}")),
        );
        lines.extend(self.diagnostics.iter().cloned());
        if self
            .diagnostics
            .iter()
            .any(|d| d.contains("takes priority over"))
        {
            lines.push("Rename the losing command or remap the shortcut, then :Plug reload".into());
        }
        lines.extend(profile);
        lines.extend(registrations(registry));
        self.page(Page::Text(lines));
    }

    pub fn review(&mut self, plan: Box<Plan>) {
        if plan.action != Action::Log {
            self.rebuild(&plan.graph);
        }
        let fetching = plan.awaiting_fetch();
        self.page(Page::Review(plan));
        self.diff = !fetching && std::mem::take(&mut self.open_diff);
    }

    pub fn list(&mut self) {
        self.open_diff = false;
        self.page(Page::List);
    }

    pub fn key(&mut self, key: KeyEvent) -> Choice {
        let mut delta = 0;
        match key.code {
            Key::Esc | Key::Char('q') => return Choice::Close,
            Key::Char('n' | 'N') | Key::Backspace => self.list(),
            Key::Char('y' | 'Y') if matches!(&self.page,Page::Review(p) if p.needs_confirmation()) => {
                if let Page::Review(plan) = std::mem::replace(&mut self.page, Page::List) {
                    return Choice::Confirm(plan);
                }
            }
            Key::Char('d') if matches!(&self.page, Page::Review(p) if !p.awaiting_fetch()) => {
                self.diff = !self.diff;
                self.scroll = 0;
            }
            Key::Char('d') if matches!(self.page, Page::List) => {
                if let Some(row) = self.rows.get(self.selected) {
                    self.open_diff = true;
                    return Choice::Preview(Action::Check, Some(row.name.clone()));
                }
            }
            Key::Enter if matches!(self.page, Page::List) => {
                self.expanded = !self.expanded;
                self.scroll = 0;
            }
            Key::Char('?') => self.page(Page::Text(vec![
                "I install · U update · S sync · C check · X clean · R restore".into(),
                "Lowercase i/u/c/x/r acts on the selected plugin and its dependencies.".into(),
                "u review upstream · f follow the recommendation or declared ref · :help follow"
                    .into(),
                "e explain settings · :Plug explain NAME · :help explain".into(),
                "Enter details · d diff · j/k move · PgUp/PgDn scroll · Backspace list".into(),
                "L log · b review rollback · h health · :Plug reload".into(),
                "Review exact revisions. y confirms the whole batch. n cancels.".into(),
            ])),
            Key::Char('j') | Key::Down => delta = 1,
            Key::Char('k') | Key::Up => delta = -1,
            Key::PageDown => self.scroll = self.scroll.saturating_add(5),
            Key::PageUp => self.scroll = self.scroll.saturating_sub(5),
            Key::Home => {
                self.scroll = 0;
                if matches!(self.page, Page::List) {
                    self.selected = 0;
                }
            }
            Key::Char(k) if self.request == 0 => {
                let action = match k {
                    'I' | 'i' => Action::Install,
                    'C' | 'c' => Action::Check,
                    'U' | 'u' => Action::Update,
                    'R' | 'r' => Action::Restore,
                    'X' | 'x' => Action::Clean,
                    'S' => Action::Sync,
                    'L' => Action::Log,
                    'b' => Action::Rollback,
                    'h' => Action::Health,
                    'e' if matches!(self.page, Page::List) => Action::Explain,
                    'f' if matches!(self.page, Page::List) => Action::Follow,
                    _ => return Choice::Stay,
                };
                let name = if matches!(k, 'i' | 'u' | 'c' | 'r' | 'x' | 'e' | 'f') {
                    let Some(row) = self.rows.get(self.selected) else {
                        return Choice::Stay;
                    };
                    Some(row.name.clone())
                } else {
                    None
                };
                return Choice::Preview(action, name);
            }
            _ => {}
        }
        if delta != 0 {
            if matches!(self.page, Page::List) {
                self.selected = self
                    .selected
                    .saturating_add_signed(delta)
                    .min(self.rows.len().saturating_sub(1));
                self.scroll = 0;
            } else {
                self.scroll = self.scroll.saturating_add_signed(delta);
            }
        }
        Choice::Stay
    }

    pub fn frame(&self, w: usize, h: usize, theme: Theme) -> Frame {
        let headline = if self.clean {
            "Plug · Clean mode".into()
        } else if self.newer {
            "Plug · New lock available · :Plug reload".into()
        } else {
            format!(
                "Plug   {} loaded   {} on demand   {} missing",
                self.registry.loaded.len(),
                self.registry.deferred.len(),
                self.rows.iter().filter(|r| r.state == "Missing").count()
            )
        };
        let wrap = |text: &str| layout::wrap(&plain(text, 10 * 1024), w);
        let mut lines = vec![layout::paint(
            &clip(&headline, w),
            theme.active_label.bold(),
        )];
        let room = h.saturating_sub(2);
        let footer = match &self.page {
            Page::List => {
                if self.rows.is_empty() {
                    let mut empty = vec![
                        format!("Config  {}", self.init.display()),
                        "Run orbmux plug init in a shell for starter files · :help config".into(),
                        r#"require("plug").setup({ "alice/waiting.orbmux" })"#.into(),
                    ];
                    empty.extend(self.diagnostics.clone());
                    lines.extend(empty.iter().flat_map(|s| wrap(s)).take(room));
                } else {
                    let selected = &self.rows[self.selected];
                    let details: Vec<_> = if self.expanded {
                        selected.details.iter().flat_map(|s| wrap(s)).collect()
                    } else {
                        vec![]
                    };
                    let count = room.saturating_sub(details.len()).max(1);
                    let first = (self.selected + 1).saturating_sub(count);
                    for (i, row) in self.rows.iter().enumerate().skip(first).take(count) {
                        let state = clip(row.state, w.saturating_sub(6).min(20));
                        let name = clip(&row.name, w.saturating_sub(state.width() + 2));
                        let mut label = format!("{state}  {name}");
                        if w >= 55 {
                            if let Some(entry) = self.registry.lock.plugins.get(&row.name) {
                                label.push_str(&format!("  {}", &entry.commit[..8]));
                            }
                            if row.independent {
                                label.push_str("  independent");
                            }
                            if let Some(node) = self.registry.graph.get(&row.name) {
                                label.push_str(&format!(
                                    "  {} {}",
                                    node.cmd.join(" "),
                                    node.event.join(" ")
                                ));
                            }
                        }
                        if i == self.selected {
                            lines.push(layout::highlight(&label, w));
                            if self.expanded {
                                let offset = self
                                    .scroll
                                    .min(details.len().saturating_sub(room.saturating_sub(1)));
                                lines.extend(
                                    details
                                        .iter()
                                        .skip(offset)
                                        .take(room.saturating_sub(1))
                                        .cloned(),
                                );
                            }
                        } else {
                            lines.push(clip(&label, w))
                        }
                    }
                }
                "I install  U update  f follow  e explain  S sync  C check  X clean  R restore  L log  Enter details  ? help  q close"
            }
            page => {
                let (content, footer) = match page {
                    Page::Text(lines) => (lines, "j/k scroll  Backspace list  q close"),
                    Page::Review(plan) => {
                        let text = if self.diff { &plan.diff } else { &plan.lines };
                        let footer = if plan.awaiting_fetch() {
                            "Fetch [y/N]  j/k scroll  q close"
                        } else if plan.needs_confirmation() {
                            "Confirm [y/N]  d diff  j/k scroll  q close"
                        } else if plan.action == Action::Log {
                            "b review rollback  j/k scroll  q close"
                        } else {
                            "d diff  j/k scroll  Backspace list  q close"
                        };
                        (text, footer)
                    }
                    Page::List => unreachable!(),
                };
                let body: Vec<_> = content.iter().flat_map(|s| wrap(s)).collect();
                if body.is_empty() {
                    lines.push(
                        if self.diff {
                            "No changes to show"
                        } else {
                            "No changes"
                        }
                        .into(),
                    );
                }
                let offset = self.scroll.min(body.len().saturating_sub(room));
                lines.extend(body.into_iter().skip(offset).take(room));
                footer
            }
        };
        lines.resize(h.saturating_sub(1), String::new());
        lines.push(layout::muted(&clip(footer, w)));
        (lines, None)
    }
}

// Use the resolved names and owners only. Descriptions, arguments and
// buffer contents are not required to diagnose a missing registration.
pub(super) fn registrations(registry: &Registry) -> Vec<String> {
    let mut lines = Vec::new();
    for (name, binding) in &registry.commands {
        lines.push(format!(":{name} · {}", binding.owner));
    }
    for (key, binding) in &registry.keys {
        lines.push(format!("{key} · {}", binding.owner));
    }
    if let Some(owner) = &registry.statusline {
        lines.push(format!("Statusline · {owner}"));
    }
    for (owner, handlers) in &registry.handlers {
        lines.extend(handlers.iter().map(|name| format!("{name} · {owner}")));
    }
    for name in &registry.deferred {
        lines.push(format!("On demand · {name} · waiting for a trigger"));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::{config, graph};

    #[test]
    fn follow_completes_only_eligible_names_and_previews_the_selected_row() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().to_owned(),
            state: home.path().join("state"),
            data: home.path().join("data"),
        };
        std::fs::write(
            roots.config.join("init.lua"),
            "require('plug').setup({'team/cards','team/calendar',{dir='canvas'}})",
        )?;
        // A personal declaration can outlive its original distribution.
        let registry = Registry {
            graph: graph::resolve(&config::read(&roots)?),
            lock: serde_json::from_value(serde_json::json!({
                "version":3, "independent":["cards"],
                "plugins":{"cards":{
                    "source":"https://github.com/team/cards.git",
                    "requested":"HEAD", "commit":"a".repeat(40)
                }}
            }))?,
            ..Registry::default()
        };
        let mut input = "Plug follow ca".to_owned();
        command_line::complete(&mut input, &registry, std::iter::empty());
        assert_eq!(input, "Plug follow cards");
        let mut view = ManagerView::new(
            &roots,
            Rc::new(registry),
            &Settings::default(),
            false,
            false,
        );
        view.selected = view
            .rows
            .iter()
            .position(|row| row.name == "cards")
            .unwrap();
        let details = view.rows[view.selected].details.join("\n");
        assert!(details.contains("independent upstream") && details.contains(":Plug follow cards"));
        let follow = KeyEvent::new(Key::Char('f'), KeyModifiers::NONE);
        assert!(
            matches!(view.key(follow), Choice::Preview(Action::Follow, Some(name)) if name == "cards")
        );
        view.report(vec!["Review".into()]);
        assert!(matches!(view.key(follow), Choice::Stay));
        Ok(())
    }
}
