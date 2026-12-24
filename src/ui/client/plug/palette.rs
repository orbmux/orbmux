//! Search the client registry without asking the worker to load a plugin.
use super::*;

struct Entry {
    name: String,
    desc: String,
    source: String,
    shortcuts: String,
}

#[derive(Default)]
pub(super) struct Palette {
    query: Query,
    entries: Vec<Entry>,
    matches: Vec<usize>,
    selected: usize,
}

impl Palette {
    fn current(&self) -> Option<&Entry> {
        self.matches.get(self.selected).map(|&i| &self.entries[i])
    }

    pub fn refresh(&mut self, registry: &Registry, settings: Option<&Settings>) {
        let selected = self.current().map(|entry| entry.name.clone());
        let mut keys = HashMap::<_, Vec<_>>::new();
        if let Some(chord) = settings.and_then(terminal::new_thread_hint) {
            keys.insert(Builtin::ThreadNew.name(), vec![chord]);
        }
        let mut descriptions = HashMap::new();
        for (key, binding) in command_line::shortcuts(registry, settings) {
            if let Some(target) = binding.target.as_deref() {
                keys.entry(target).or_default().push(key);
                // Deferred commands can have a description in the user's
                // key declaration before the plugin registers its own.
                if !binding.desc.is_empty() {
                    descriptions.entry(target).or_insert(binding.desc.as_str());
                }
            }
        }
        self.entries = command_line::commands(registry)
            .map(|cmd| Entry {
                name: cmd.name.into(),
                desc: if cmd.desc.is_empty() {
                    descriptions.get(cmd.name).copied().unwrap_or_default()
                } else {
                    cmd.desc
                }
                .into(),
                source: cmd.source.into(),
                shortcuts: keys.remove(cmd.name).unwrap_or_default().join(", "),
            })
            .collect();
        self.filter();
        if let Some(name) = selected {
            self.selected = self
                .matches
                .iter()
                .position(|&i| self.entries[i].name == name)
                .unwrap_or_default();
        }
    }

    fn filter(&mut self) {
        let needle = self
            .query
            .text
            .trim()
            .trim_start_matches(':')
            .to_lowercase();
        self.matches.clear();
        for (i, entry) in self.entries.iter().enumerate() {
            if needle.is_empty()
                || entry.name.to_ascii_lowercase().contains(&needle)
                || entry.desc.to_lowercase().contains(&needle)
            {
                self.matches.push(i);
            }
        }
        self.selected = 0;
    }

    pub fn edit(&mut self, edit: impl FnOnce(&mut Query) -> bool) {
        if edit(&mut self.query) {
            self.filter();
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Option<String> {
        match query::selection(key) {
            Some(Key::Enter) => return self.current().map(|entry| entry.name.clone()),
            Some(Key::Up) => self.selected = self.selected.saturating_sub(1),
            Some(Key::Down) => {
                self.selected = (self.selected + 1).min(self.matches.len().saturating_sub(1))
            }
            _ => self.edit(|query| query.edit(key)),
        }
        None
    }

    pub fn frame(&self, w: usize, h: usize, theme: Theme) -> Frame {
        if w == 0 || h == 0 {
            return (vec![], None);
        }
        let margin = layout::gutter(w);
        let width = w - 2 * margin;
        let mut lines = Vec::new();
        if h >= 3 {
            let count = if self.matches.is_empty() {
                "0".into()
            } else {
                format!("{} / {}", self.selected + 1, self.matches.len())
            };
            let (title, gap, count) = layout::edges("Commands", &count, width);
            lines.push(
                layout::paint(&title, theme.active_label.bold()) + &gap + &layout::muted(&count),
            );
        }
        let (prompt, col) =
            picker::input("Find ", &self.query.text, self.query.cursor, width, theme);
        let cursor = (lines.len(), margin + col);
        lines.push(prompt);

        let compact = width < 60;
        let mut footer = Vec::new();
        if compact && let Some(entry) = self.current() {
            footer.push(layout::muted(&clip(&entry.source, width)));
            if !entry.shortcuts.is_empty() {
                footer.push(layout::muted(&clip(&entry.shortcuts, width)));
            }
            if !entry.desc.is_empty() {
                footer.push(clip(&entry.desc, width));
            }
        }
        let room = h - lines.len();
        footer.truncate(room.saturating_sub(2));
        if room >= footer.len() + 3 {
            let hint = if width >= 45 {
                "↑/↓ or Ctrl-N/P move   Enter run   Esc cancel"
            } else {
                "↑↓  Enter run  Esc"
            };
            footer.push(layout::muted(&clip(hint, width)));
        }
        let results = room - footer.len();
        let start = self
            .selected
            .saturating_sub(results / 2)
            .min(self.matches.len().saturating_sub(results));
        for (i, &index) in self.matches.iter().enumerate().skip(start).take(results) {
            let entry = &self.entries[index];
            let label = if compact {
                format!(":{}", entry.name)
            } else {
                let info = if entry.shortcuts.is_empty() {
                    entry.source.clone()
                } else {
                    format!("{}   {}", entry.shortcuts, entry.source)
                };
                let text = format!(":{}  {}", entry.name, entry.desc);
                let (left, gap, right) = layout::edges(&text, &info, width - 2);
                left + &gap + &right
            };
            lines.push(layout::choice(
                &label,
                i == self.selected,
                width,
                theme.surface,
            ));
        }
        if self.matches.is_empty() && results > 0 {
            lines.push(layout::muted(&clip("No matching commands", width)));
        }
        lines.resize(h - footer.len(), String::new());
        lines.extend(footer);
        layout::inset(&mut lines, margin);
        (lines, Some(cursor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::runtime::Binding;

    #[test]
    fn refresh_preserves_search_and_selection_until_a_command_disappears() {
        let settings = Settings::default();
        let mut registry = Registry::default();
        let binding = Binding {
            owner: "tools.lua".into(),
            desc: "Inspect result".into(),
            target: None,
        };
        registry.commands.insert("Review".into(), binding.clone());
        let mut palette = Palette::default();
        palette.refresh(&registry, Some(&settings));
        palette.edit(|query| query.insert("INspect result"));
        assert_eq!(palette.current().unwrap().name, "Review");
        registry.commands.insert("Audit".into(), binding);
        palette.refresh(&registry, Some(&settings));
        assert_eq!(palette.current().unwrap().name, "Review");
        assert_eq!(palette.selected, 1);
        registry.commands.clear();
        palette.refresh(&registry, Some(&settings));
        assert!(
            palette
                .key(KeyEvent::new(Key::Enter, KeyModifiers::NONE))
                .is_none()
        );
        assert_eq!(palette.query.text, "INspect result");
    }

    #[test]
    fn thread_new_shows_the_effective_new_window_chord() {
        let mut settings = Settings {
            prefix: "C-g".into(),
            new_window: "F3".into(),
            ..Settings::default()
        };
        let mut palette = Palette::default();
        palette.edit(|query| query.insert("ThreadNew"));
        let registry = Registry::default();
        palette.refresh(&registry, Some(&settings));
        assert_eq!(palette.current().unwrap().shortcuts, "Ctrl+g F3");
        settings.new_window.clone_from(&settings.toggle);
        palette.refresh(&registry, Some(&settings));
        assert!(palette.current().unwrap().shortcuts.is_empty());
        palette.refresh(&registry, None);
        assert!(palette.current().unwrap().shortcuts.is_empty());
    }

    #[test]
    fn shortcuts_need_an_active_prefix_and_an_explicit_command_target() {
        let mut registry = Registry::default();
        let mut binding = Binding {
            owner: "tools.lua".into(),
            desc: "Search".into(),
            target: None,
        };
        registry.commands.insert("Lookup".into(), binding.clone());
        registry.keys.insert("<prefix>Q".into(), binding.clone());
        binding.target = Some("Lookup".into());
        registry.keys.insert("<prefix> ".into(), binding);
        let mut palette = Palette::default();
        palette.edit(|query| query.insert(":Lookup"));
        let mut settings = Settings {
            prefix: "None".into(),
            prefix2: "C-j".into(),
            ..Settings::default()
        };
        palette.refresh(&registry, Some(&settings));
        assert_eq!(palette.current().unwrap().shortcuts, "Ctrl+j Space");
        settings.prefix2 = "None".into();
        for prefix in [Some(&settings), None] {
            palette.refresh(&registry, prefix);
            assert!(palette.current().unwrap().shortcuts.is_empty());
        }
    }
}
