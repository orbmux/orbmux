//! Pane-local plugin help. Browsing uses only data embedded at build time.
mod topics;

use super::*;
use topics::{TOPICS, Topic};

fn tags(topic: &Topic) -> impl Iterator<Item = &'static str> {
    std::iter::once(topic.name).chain(topic.aliases.iter().copied())
}

fn normalize(text: &str) -> String {
    text.trim().trim_start_matches(':').to_ascii_lowercase()
}

fn tag_prefix(topic: &Topic, query: &str) -> bool {
    tags(topic).any(|tag| tag.to_ascii_lowercase().starts_with(query))
}

fn rank(topic: &Topic, query: &str) -> Option<u8> {
    if tags(topic).any(|tag| tag.eq_ignore_ascii_case(query)) {
        return Some(0);
    }
    if tag_prefix(topic, query) {
        return Some(1);
    }
    let text = format!(
        "{} {} {} {}",
        topic.name,
        topic.aliases.join(" "),
        topic.summary,
        topic.body
    )
    .to_ascii_lowercase();
    query
        .split_whitespace()
        .all(|word| text.contains(word))
        .then_some(2)
}

pub(in crate::ui::client) fn completion(query: &str) -> Option<&'static str> {
    let query = normalize(query);
    let mut options = TOPICS.iter().filter(|topic| tag_prefix(topic, &query));
    let first = options.next()?;
    options.next().is_none().then_some(first.name)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Search,
    Topic,
    Example,
}

pub(super) struct Help {
    bindings: Vec<String>,
    query: Query,
    matches: Vec<&'static Topic>,
    selected: usize,
    page: Page,
    scroll: usize,
    room: usize,
}

impl Help {
    pub fn new(input: &str) -> Self {
        let mut help = Self {
            bindings: Vec::new(),
            query: Query::default(),
            matches: Vec::new(),
            selected: 0,
            page: Page::Search,
            scroll: 0,
            room: 1,
        };
        help.query.insert(input);
        help.filter();
        if !input.is_empty()
            && (help.matches.len() == 1
                || help
                    .matches
                    .first()
                    .is_some_and(|t| rank(t, &normalize(input)) == Some(0)))
        {
            help.page = Page::Topic;
        }
        help
    }

    pub(super) fn for_window(input: &str, app: &ClientWindow) -> Self {
        let mut help = Self::new(input);
        let state = &app.plug;
        let dashboard = state.at_dashboard()
            || (matches!(app.screen, Screen::Home) && state.panels().is_some() && !state.overlay());
        let style = dashboard
            .then(|| state.home_style(&state.registry.styles))
            .flatten();
        let owner = if state.buffer_open() {
            state.buffer.as_ref().map(|b| b.owner.as_str())
        } else if dashboard {
            state.home(&state.registry).map(|d| d.plugin.as_str())
        } else {
            None
        };
        if let Some(owner) = owner {
            let name = if dashboard {
                state.layout_window.as_deref().unwrap_or("dashboard")
            } else {
                "buffer"
            };
            help.bindings.push(format!("{name} · {owner}"));
            let keys = if state.buffer_open() {
                state
                    .buffer
                    .as_ref()
                    .unwrap()
                    .mappings
                    .iter()
                    .map(|(key, desc)| format!("{key} {desc}"))
                    .collect()
            } else {
                app.panel_help()
            };
            for binding in keys {
                let lhs = binding.split_whitespace().next().unwrap_or_default();
                let target = lhs
                    .parse::<char>()
                    .ok()
                    .and_then(|c| style?.keys.get(&c).copied().flatten());
                let label = match target {
                    Some(key) => format!("{binding} · plug.style from {key}"),
                    None => binding,
                };
                help.bindings.push(label);
            }
        } else {
            help.bindings
                .push("Host input · no dashboard mappings active".into())
        }
        help
    }

    fn filter(&mut self) {
        let query = normalize(&self.query.text);
        let mut hits: Vec<_> = TOPICS
            .iter()
            .filter_map(|topic| rank(topic, &query).map(|score| (score, topic)))
            .collect();
        hits.sort_by_key(|&(score, _)| score);
        self.matches = hits.into_iter().map(|(_, topic)| topic).collect();
        self.selected = 0;
    }

    pub fn paste(&mut self, text: &str) {
        if self.page == Page::Search && self.query.insert(text) {
            self.filter();
        }
    }

    fn show(&mut self, page: Page) {
        self.page = page;
        self.scroll = 0;
    }

    /// Return true to close the whole overlay, including a nested example.
    pub fn key(&mut self, key: KeyEvent) -> bool {
        if query::cancel(key) {
            return true;
        }
        if self.page == Page::Search {
            match query::selection(key) {
                Some(Key::Enter) if !self.matches.is_empty() => self.show(Page::Topic),
                Some(Key::Up) => self.selected = self.selected.saturating_sub(1),
                Some(Key::Down) => {
                    self.selected = (self.selected + 1).min(self.matches.len().saturating_sub(1))
                }
                _ if self.query.edit(key) => self.filter(),
                _ => {}
            }
            return false;
        }
        match key.code {
            Key::Char('q') => return true,
            Key::Char('/') => {
                self.query = Query::default();
                self.filter();
                self.show(Page::Search);
            }
            Key::Backspace if self.page == Page::Example => self.show(Page::Topic),
            Key::Backspace => self.show(Page::Search),
            Key::Char('e') if self.page == Page::Topic => self.show(Page::Example),
            Key::Down | Key::Char('j') => self.scroll = self.scroll.saturating_add(1),
            Key::Up | Key::Char('k') => self.scroll = self.scroll.saturating_sub(1),
            Key::PageDown => self.scroll = self.scroll.saturating_add(self.room),
            Key::PageUp => self.scroll = self.scroll.saturating_sub(self.room),
            Key::Home | Key::Char('g') => self.scroll = 0,
            Key::End | Key::Char('G') => self.scroll = usize::MAX,
            _ => {}
        }
        false
    }

    pub fn frame(&mut self, w: usize, h: usize, theme: Theme) -> Frame {
        if w == 0 || h == 0 {
            return (vec![], None);
        }
        let margin = layout::gutter(w);
        let width = w - 2 * margin;
        let (mut lines, cursor) = if self.page == Page::Search {
            self.search_frame(width, h, theme)
        } else {
            self.read_frame(width, h, theme)
        };
        layout::inset(&mut lines, margin);
        (lines, cursor.map(|(row, col)| (row, col + margin)))
    }

    fn search_frame(&self, width: usize, h: usize, theme: Theme) -> Frame {
        let mut lines = Vec::new();
        if h >= 3 {
            let count = if self.matches.is_empty() {
                "0".into()
            } else {
                format!("{} / {}", self.selected + 1, self.matches.len())
            };
            let (title, gap, count) = layout::edges("Plugin help", &count, width);
            lines.push(
                layout::paint(&title, theme.active_label.bold()) + &gap + &layout::muted(&count),
            );
        }
        let (prompt, col) =
            picker::input("Find ", &self.query.text, self.query.cursor, width, theme);
        let cursor = (lines.len(), col);
        lines.push(prompt);
        let footer = h >= 5;
        let room = h - lines.len() - usize::from(footer);
        let start = self
            .selected
            .saturating_sub(room / 2)
            .min(self.matches.len().saturating_sub(room));
        for (i, topic) in self.matches.iter().enumerate().skip(start).take(room) {
            let label = if width >= 45 {
                format!("{:<21}  {}", topic.name, topic.summary)
            } else {
                topic.name.to_owned()
            };
            lines.push(layout::choice(
                &label,
                i == self.selected,
                width,
                theme.surface,
            ));
        }
        if self.matches.is_empty() && room > 0 {
            lines.push(layout::muted(&clip("No matching topics", width)));
        }
        lines.resize(h - usize::from(footer), String::new());
        if footer {
            let hint = if width >= 45 {
                "↑/↓ or Ctrl-N/P move  Enter read  Esc close"
            } else {
                "↑↓  Enter read  Esc"
            };
            lines.push(layout::muted(&clip(hint, width)));
        }
        (lines, Some(cursor))
    }

    fn read_frame(&mut self, width: usize, h: usize, theme: Theme) -> Frame {
        let topic = self.matches[self.selected];
        let example = self.page == Page::Example;
        let footer = h >= 4;
        self.room = h - usize::from(h >= 2) - usize::from(footer);
        let body = if example {
            layout::wrap_lines(topic.example.text.trim_end(), width, false)
        } else {
            let mut rows: Vec<_> = layout::wrap(topic.example.path, width)
                .iter()
                .map(|s| layout::muted(s))
                .collect();
            rows.push(String::new());
            if topic.name == "bindings" {
                for binding in &self.bindings {
                    rows.extend(layout::wrap(binding, width));
                }
                rows.push(String::new());
            }
            rows.extend(layout::wrap(topic.body, width));
            rows
        };
        self.scroll = self.scroll.min(body.len().saturating_sub(self.room));
        let mut lines = Vec::new();
        if h >= 2 {
            let title = if example {
                topic
                    .example
                    .path
                    .rsplit('/')
                    .next()
                    .unwrap_or(topic.example.path)
            } else {
                topic.name
            };
            let right = if body.len() > self.room {
                format!("{}/{}", self.scroll + self.room, body.len())
            } else if !example
                && topic.summary.width() <= width / 2
                && title.width() + topic.summary.width() + 3 <= width
            {
                topic.summary.to_owned()
            } else {
                String::new()
            };
            let (left, gap, right) = layout::edges(title, &right, width);
            lines.push(
                layout::paint(&left, theme.active_label.bold()) + &gap + &layout::muted(&right),
            );
        }
        lines.extend(body.into_iter().skip(self.scroll).take(self.room));
        lines.resize(h - usize::from(footer), String::new());
        if footer {
            let hint = match (example, width) {
                (true, 40..) => "j/k scroll  Backspace back  Esc close",
                (false, 56..) => "e example  / search  j/k scroll  BSpace back  Esc close",
                (false, 44..) => "e example  / search  j/k scroll  Esc close",
                (true, _) => "j/k  BS back  Esc",
                (false, _) => "e example  / find  Esc",
            };
            lines.push(layout::muted(&clip(hint, width)));
        }
        (lines, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dev_help_uses_columns_and_documents_the_local_luals_flag() {
        let help = Help::new(":Plug dev");
        assert!(help.page == Page::Topic);
        let topic = help.matches[0];
        assert_eq!(topic.name, "dev");
        assert_eq!(
            topic.example.path,
            "examples/columns.orbmux/plugin/columns.lua"
        );
        assert_eq!(completion("watch"), Some("dev"));
        let guide = include_str!("../../../../docs/plugins.md");
        let config = include_str!("../../../../docs/lua/plug.lua");
        assert!(config.contains("---@field dev? boolean"));
        for token in [
            "dev = true",
            ":Plug dev columns off",
            ":Plug health",
            ":Plug reload columns",
        ] {
            assert!(
                topic.body.contains(token) && guide.contains(token),
                "{token}"
            );
        }
    }

    #[test]
    fn authoring_guide_and_generated_plugin_use_only_documented_apis() {
        let guide = include_str!("../../../../docs/plugin-authoring.md");
        let api = include_str!("../../../../docs/lua/orb.lua");
        let config = include_str!("../../../../docs/lua/plug.lua");
        let help = Help::new("authoring");
        assert_eq!(help.matches[0].body, guide);
        for tag in guide
            .split('`')
            .filter_map(|s| s.strip_prefix(":help "))
            .chain(["checkhealth", "Plug health"])
        {
            let help = Help::new(tag);
            assert!(
                help.page == Page::Topic
                    && tags(help.matches[0]).any(|t| t.eq_ignore_ascii_case(tag)),
                "{tag}"
            );
        }
        for source in [
            include_str!("../../../plugins/templates/plugin.lua"),
            include_str!("../../../plugins/templates/module.lua"),
            include_str!("../../../plugins/templates/setup.lua"),
            guide,
        ] {
            let source = source.replace(r#"require("plug")."#, "plug.");
            for (i, _) in source.match_indices('(') {
                let name = source[..i]
                    .trim_end()
                    .rsplit(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '.' | ':'))
                    .next()
                    .unwrap();
                if let Some(method) = name.strip_prefix("canvas:") {
                    assert!(api.contains(&format!("---@field {method} fun(")), "{name}");
                } else if name.starts_with("orb.") || name.starts_with("plug.") {
                    let definitions = if name.starts_with("orb.") {
                        api
                    } else {
                        config
                    };
                    assert!(definitions.contains(&format!("function {name}(")), "{name}");
                } else {
                    continue;
                }
                assert!(guide.contains(name), "{name}");
                let help = Help::new(name);
                assert!(
                    help.page == Page::Topic && tags(help.matches[0]).any(|tag| tag == name),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn interface_examples_use_documented_calls_and_ship_offline() {
        let guide = include_str!("../../../../docs/plugins.md");
        let api = include_str!("../../../../docs/lua/orb.lua");
        let config = include_str!("../../../../docs/lua/plug.lua");
        let check_help = |token: &str| {
            let help = Help::new(token);
            assert!(
                help.page == Page::Topic && tags(help.matches[0]).any(|t| t == token),
                "missing help for {token}"
            );
            assert!(guide.contains(token), "missing guide entry for {token}");
        };
        for token in ["canvas:text", "canvas:thread", "view.text"] {
            let field = token.split_once([':', '.']).unwrap().1;
            assert!(
                api.contains(&format!("---@field {field} fun(")),
                "missing type for {token}"
            );
            check_help(token);
        }
        for event in ["ThreadSelected", "OrbAttached"] {
            assert!(api.contains(&format!("fun(event: \"{event}\"")));
            check_help(event);
        }
        for path in [
            "examples/layout/init.lua",
            "examples/placement/init.lua",
            "examples/tabs/init.lua",
            "examples/interface-style/init.lua",
            "examples/interfaces/init.lua",
            "examples/interfaces/dashboard.lua",
            "examples/interfaces/plugin/route.lua",
            "examples/columns.orbmux/plugin/columns.lua",
            "examples/dashboard.orbmux/plugin/dashboard.lua",
            "examples/reading.orbmux/plugin/reading.lua",
            "examples/reply.orbmux/plugin/reply.lua",
        ] {
            let topic = TOPICS
                .iter()
                .find(|t| t.example.path == path)
                .unwrap_or_else(|| panic!("no offline example for {path}"));
            // These examples use direct calls on orb and plug. Catch a new
            // API used in a sample before its help and type stub are added.
            let source = topic.example.text.replace(r#"require("plug")."#, "plug.");
            for line in source.lines() {
                for token in line
                    .split("--")
                    .next()
                    .unwrap()
                    .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '.'))
                {
                    let definitions = if token.starts_with("orb.") {
                        api
                    } else if token.starts_with("plug.") {
                        config
                    } else {
                        continue;
                    };
                    assert!(
                        definitions.contains(&format!("function {token}(")),
                        "{path}: missing type for {token}"
                    );
                    check_help(token);
                }
            }
        }
    }

    #[test]
    fn plugin_help_resolves_every_tag_and_covers_the_luals_api() {
        let definitions = include_str!("../../../../docs/lua/orb.lua");
        let guide = include_str!("../../../../docs/plugins.md");
        for topic in TOPICS {
            assert!(
                !topic.example.text.trim().is_empty(),
                "{}",
                topic.example.path
            );
            for tag in tags(topic) {
                let help = Help::new(tag);
                assert!(help.page == Page::Topic, "{tag}");
                assert_eq!(help.matches[0].name, topic.name, "{tag}");
            }
        }
        let functions = definitions
            .lines()
            .filter_map(|line| line.strip_prefix("function "))
            .filter_map(|signature| signature.split_once('(').map(|(name, _)| name));
        for name in functions.chain(["orb.api_version"]) {
            let help = Help::new(name);
            assert!(help.page == Page::Topic, "{name}");
            assert_eq!(help.matches[0].name, name);
            assert!(help.matches[0].example.text.contains(name), "{name}");
            assert!(guide.contains(name), "{name}");
        }
    }

    #[test]
    fn plugin_help_keeps_search_and_scrolling_in_bounds_after_resize() {
        let mut help = Help::new("orb.ui.");
        assert!(help.page == Page::Search);
        assert_eq!(completion("orb.ui."), None);
        assert_eq!(completion("ORB.UI.STA"), Some("orb.ui.statusline"));
        for page in [Page::Search, Page::Topic, Page::Example] {
            help.show(page);
            help.scroll = usize::MAX;
            for (w, h) in [(0, 0), (1, 1), (8, 2), (25, 4), (50, 18), (120, 80)] {
                let (lines, cursor) = help.frame(w, h, Theme::default());
                assert_eq!(lines.len(), h);
                if page == Page::Search && h > 0 {
                    assert!(cursor.is_some_and(|(r, c)| r < h && c < w));
                } else {
                    assert_eq!(cursor, None);
                }
            }
            if page != Page::Search {
                assert_eq!(help.scroll, 0);
            }
        }
    }
}
