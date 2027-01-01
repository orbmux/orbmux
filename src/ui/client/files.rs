//! Native @ completion stays with the pane. Lua layouts see neither the
//! prompt fragment nor any local filenames.
mod search;

use super::{ClientWindow, Config, Key, KeyEvent, KeyModifiers, Screen, Theme, drafts, layout};
use search::{Matches, Search};
use std::{
    borrow::Cow,
    ops::Range,
    path::{Path, PathBuf},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
use uuid::Uuid;

pub(super) struct Picker {
    draft: Uuid,
    root: PathBuf,
    start: usize,
    // Only the remaining part of this reference may be replaced to the
    // right of the caret. Another pane can edit the same draft.
    remainder: String,
    search: Search,
    shown: Matches,
    selected: usize,
    manual: bool,
    visible: bool,
}

fn boundary(prefix: &str) -> bool {
    prefix.chars().next_back().is_none_or(|c| {
        c.is_whitespace() || matches!(c, '(' | '[' | '{' | '"' | '\'' | '`' | ',' | ';')
    })
}

// Match the quoting and escaping used by reference(). A quoted filename
// can contain spaces, punctuation and even another word starting with @.
fn quote_end(text: &str) -> Option<usize> {
    let mut chars = text.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some(i),
            '\\' => {
                chars.next();
            }
            _ => {}
        }
    }
    None
}

const TRAILING_PUNCTUATION: &[char] =
    &[')', ']', '}', '"', '\'', '`', ',', ';', ':', '!', '?', '.'];

fn unquoted_path(path: &str) -> &str {
    // Keep commas in filenames, but split lists like @one,@two.
    for (i, c) in path.char_indices() {
        if c.is_whitespace() || (matches!(c, ',' | ';') && path[i + 1..].starts_with('@')) {
            return &path[..i];
        }
    }
    path
}

fn reference_at(text: &str, caret: usize) -> Option<Range<usize>> {
    let line = text[..caret].rfind('\n').map_or(0, |i| i + 1);
    for (offset, _) in text[line..caret].match_indices('@') {
        let start = line + offset;
        if !boundary(&text[..start]) {
            continue;
        }
        let path = &text[start + 1..];
        let end = if let Some(quoted) = path.strip_prefix('"')
            && let Some(i) = quote_end(quoted.split('\n').next().unwrap())
        {
            start + 3 + i
        } else {
            let raw = unquoted_path(path).trim_end_matches(TRAILING_PUNCTUATION);
            start + 1 + raw.len()
        };
        if caret <= end {
            return Some(start..end);
        }
    }
    None
}

fn query_at(prefix: &str) -> Option<Cow<'_, str>> {
    let raw = prefix.strip_prefix('@')?;
    if raw.len() > 1024 || raw.contains('\n') {
        return None;
    }
    let Some(quoted) = raw.strip_prefix('"') else {
        return (unquoted_path(raw) == raw).then_some(Cow::Borrowed(raw));
    };
    let inner = match quote_end(quoted) {
        Some(i) if i + 1 == quoted.len() => &quoted[..i],
        Some(_) => return None,
        None => quoted,
    };
    Some(Cow::Owned(
        inner.replace("\\\"", "\"").replace("\\\\", "\\"),
    ))
}

fn reference(path: &str, suffix: &str) -> String {
    let mut text = if unquoted_path(path) != path
        || path.ends_with(TRAILING_PUNCTUATION)
        || path.contains(['"', '\\'])
    {
        format!("@\"{}\"", path.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        format!("@{path}")
    };
    if suffix.is_empty() || suffix.starts_with(char::is_alphanumeric) {
        text.push(' ');
    }
    text
}

impl ClientWindow {
    fn file_context(&self, config: &Config) -> Option<(&drafts::View, &Path)> {
        let view = self.composer()?;
        if config.via_profile
            || !view.live()
            || !matches!(view.vim_mode(), None | Some("INSERT"))
            || !view.selection().is_empty()
        {
            return None;
        }
        let root = match &self.screen {
            Screen::New {
                directory,
                commands: None,
                ..
            } if view
                .placement()
                .2
                .as_deref()
                .is_none_or(|host| host == config.host())
                && !view
                    .text()
                    .strip_prefix("/cd")
                    .is_some_and(|s| s.starts_with(char::is_whitespace)) =>
            {
                directory.as_path()
            }
            Screen::Thread(reader)
                if !reader.view.selecting_command
                    && reader.data.summary.execution_host == config.host() =>
            {
                reader.data.working_directory.as_deref()?
            }
            _ => return None,
        };
        Some((view, root))
    }

    // Open on explicit input only. Redraws, pastes, undo and draft recovery
    // must never capture Enter or reopen a dismissed picker.
    pub(super) fn edit_composer(&mut self, config: &Config, key: KeyEvent) -> std::io::Result<()> {
        let mut active = self.files.take();
        let view = self.composer().expect("active composer");
        let before = view.caret();
        let separator = key.code == Key::Backspace
            && active.is_none()
            && view.text()[..before].ends_with(char::is_whitespace);
        let normal = view.vim_mode() == Some("NORMAL");
        view.key(key);
        let caret = view.caret();
        let moved = before != caret
            && matches!(
                key.code,
                Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End
            );
        let entered = normal && view.vim_mode() == Some("INSERT");
        let typed = key.code == Key::Char('@')
            && !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let erased = key.code == Key::Backspace && caret < before;

        if let Some(p) = &mut active {
            if moved {
                let end = before + p.remainder.len();
                let text = view.text();
                if caret <= end
                    && let Some(range) = reference_at(&text, caret)
                    && range.start == p.start
                {
                    p.remainder = text[caret..range.end.min(end)].into();
                } else {
                    active = None;
                }
            } else if key.code == Key::Delete
                && let Some(g) = p.remainder.graphemes(true).next()
            {
                p.remainder.drain(..g.len());
            }
        }
        self.files = active;
        self.sync_files(config);
        if self.files.is_some() || !(typed || moved || entered || erased) {
            return Ok(());
        }
        let Some((view, root)) = self.file_context(config) else {
            return Ok(());
        };
        let text = view.text();
        // A newly typed @ or a removed space may be immediately before prose.
        let input = if typed || separator {
            &text[..caret]
        } else {
            &text
        };
        let Some(range) = reference_at(input, caret) else {
            return Ok(());
        };
        let Some(query) = query_at(&text[range.start..caret]) else {
            return Ok(());
        };
        let mut picker = Picker {
            draft: view.id(),
            root: root.into(),
            start: range.start,
            remainder: text[caret..range.end].into(),
            search: Search::start(root.into())?,
            shown: Matches {
                scanning: true,
                ..Default::default()
            },
            selected: 0,
            manual: false,
            visible: false,
        };
        picker.update(&query);
        self.files = Some(picker);
        Ok(())
    }

    pub(super) fn sync_files(&mut self, config: &Config) {
        let Some(mut picker) = self.files.take() else {
            return;
        };
        if self.help
            || self.recovery.is_some()
            || self.plug.overlay()
            || self.plug.composer_blocked()
        {
            return;
        }
        let Some((view, root)) = self.file_context(config) else {
            return;
        };
        if view.id() != picker.draft || root != picker.root {
            return;
        }
        let text = view.text();
        let caret = view.caret();
        let Some(query) = text.get(picker.start..caret).and_then(query_at) else {
            return;
        };
        if !text[caret..].starts_with(&picker.remainder) || !boundary(&text[..picker.start]) {
            return;
        }
        picker.update(&query);
        self.files = Some(picker);
    }

    pub(super) async fn file_key(&mut self, key: KeyEvent) -> anyhow::Result<bool> {
        let Some(picker) = &mut self.files else {
            return Ok(false);
        };
        if !key.modifiers.is_empty() && !matches!(key.code, Key::Char(_)) {
            self.files = None;
            return Ok(false);
        }
        // A fast keystroke can arrive before the first result for the new
        // query. Never use a previous query's top matches as a substitute.
        if matches!(key.code, Key::Tab | Key::Enter | Key::Up | Key::Down)
            && picker.shown.scanning
            && picker.shown.paths.is_empty()
        {
            let pending = picker.search.output.wait_for(|page| {
                page.query == picker.shown.query && (!page.scanning || !page.paths.is_empty())
            });
            match tokio::time::timeout(std::time::Duration::from_millis(250), pending).await {
                Ok(Ok(page)) => picker.shown = page.clone(),
                _ => {
                    self.notice = "File search still pending · retry or press Esc".into();
                    return Ok(true);
                }
            }
        }
        match key.code {
            Key::Esc => self.files = None,
            Key::Up | Key::Down => {
                let delta = if key.code == Key::Up { -1 } else { 1 };
                picker.selected = picker
                    .selected
                    .saturating_add_signed(delta)
                    .min(picker.shown.paths.len().saturating_sub(1));
                picker.manual = !picker.shown.paths.is_empty();
            }
            Key::Tab | Key::Enter => {
                if picker.visible
                    && let Some(path) = picker.shown.paths.get(picker.selected)
                {
                    let start = picker.start;
                    let remainder = std::mem::take(&mut picker.remainder);
                    let path = path.clone();
                    self.files = None;
                    if let Some(view) = self.composer() {
                        let text = view.text();
                        let Some(suffix) = text[view.caret()..].strip_prefix(&remainder) else {
                            return Ok(true);
                        };
                        let mut end = text.len() - suffix.len();
                        // Keep typing after the separator at the end of the draft.
                        if suffix == " " {
                            end += 1;
                        }
                        let replacement = reference(&path, &text[end..]);
                        view.complete(start..end, replacement)?;
                    }
                }
            }
            Key::Char(_)
            | Key::Backspace
            | Key::Delete
            | Key::Left
            | Key::Right
            | Key::Home
            | Key::End
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                return Ok(false);
            }
            _ => {
                self.files = None;
                return Ok(false);
            }
        }
        Ok(true)
    }
}

impl Picker {
    pub fn loading(&self) -> bool {
        self.shown.scanning
    }

    fn update(&mut self, query: &str) {
        if query != self.shown.query {
            self.selected = 0;
            self.manual = false;
            let _ = self.search.input.send(query.into());
            self.shown = Matches {
                query: query.into(),
                scanning: true,
                ..Default::default()
            };
        }
        match self.search.output.has_changed() {
            Ok(true) => {
                let mut latest = self.search.output.borrow_and_update().clone();
                if latest.query == query {
                    if self.manual {
                        self.selected =
                            keep_selected(&self.shown.paths, self.selected, &mut latest.paths);
                    }
                    self.shown = latest;
                }
            }
            Ok(false) => {}
            Err(_) => {
                self.shown.scanning = false;
                self.shown.unavailable = true;
            }
        }
    }

    pub fn rows(&mut self, width: usize, height: usize, theme: Theme) -> Vec<String> {
        let room = (height / 2).min(7);
        self.visible = room > 0 && width > 2;
        if !self.visible {
            return Vec::new();
        }
        let count = room.saturating_sub(1).max(1);
        let paths = &self.shown.paths;
        let first = (self.selected + 1).saturating_sub(count);
        let mut rows = Vec::new();
        for (i, path) in paths.iter().enumerate().skip(first).take(count) {
            let label = path_label(path, width - 2, paths);
            rows.push(layout::choice(
                &label,
                i == self.selected,
                width,
                theme.on_surface(theme.prompt),
            ));
        }
        if paths.is_empty() {
            let message = if self.shown.unavailable {
                "File search unavailable"
            } else if self.shown.scanning {
                "Searching files…"
            } else {
                "No matching files"
            };
            rows.push(layout::muted(&layout::clip(message, width)));
        }
        // Keep the draft and cursor still while results stream in.
        rows.resize(count, String::new());
        if room > 1 {
            let hint = if paths.is_empty() {
                "Esc keep text"
            } else if width < 45 {
                "Tab insert · Esc close"
            } else {
                "↑/↓ choose · Tab/Enter insert · Esc close"
            };
            let status = if self.shown.limited {
                "Partial results · ".into()
            } else if paths.len() > count && width >= 62 {
                format!("Files {}/{} · ", self.selected + 1, paths.len())
            } else {
                String::new()
            };
            rows.push(layout::muted(&layout::clip(
                &format!("{status}{hint}"),
                width,
            )));
        }
        rows
    }
}

// New files may push a manually selected match out of the top results.
// It still matches this query. Keep it selectable until the query changes.
fn keep_selected(shown: &[String], selected: usize, latest: &mut Vec<String>) -> usize {
    let path = &shown[selected];
    if let Some(at) = latest.iter().position(|p| p == path) {
        return at;
    }
    let at = selected.min(latest.len());
    latest.insert(at, path.clone());
    latest.truncate(search::MAX_RESULTS);
    at
}

// Keep the filename visible in narrow splits, without splitting a grapheme.
fn path_label(path: &str, width: usize, candidates: &[String]) -> String {
    if path.width() <= width {
        return path.into();
    }
    let head = if width >= 12 { width / 3 } else { 0 };
    let mut remaining = width.saturating_sub(1 + head);
    let mut start = path.len();
    for (i, g) in path.grapheme_indices(true).rev() {
        let Some(next) = remaining.checked_sub(g.width()) else {
            break;
        };
        remaining = next;
        start = i;
    }
    let suffix = &path[start..];
    if head == 0 {
        return format!("…{suffix}");
    }

    // When the clipped ends coincide, spend the prefix on the first
    // differing part, e.g. services/dev/config vs services/prod/config.
    let prefix = layout::clip(path, head + 1);
    let visible = prefix.trim_end_matches('…');
    let common = candidates
        .iter()
        .filter(|p| *p != path && p.starts_with(visible) && p.ends_with(suffix))
        .map(|p| {
            path.graphemes(true)
                .zip(p.graphemes(true))
                .take_while(|(a, b)| a == b)
                .map(|(g, _)| g.len())
                .sum::<usize>()
        })
        .max()
        .unwrap_or(0);
    if common == 0 || common >= start {
        return format!("{prefix}{suffix}");
    }
    let middle = layout::clip(&path[common..start], head);
    format!("…{middle}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returning_uses_the_prefix_for_search_and_the_entire_reference_for_replacement() {
        let text = "read @one\ncompare (@src/α.rs), then @two";
        let caret = text.find("α").unwrap();
        let range = reference_at(text, caret).unwrap();
        assert_eq!(query_at(&text[range.start..caret]).unwrap(), "src/");
        assert_eq!(&text[range], "@src/α.rs");
        for prefix in [
            "joe@ma",
            "https://@ma",
            "@first ",
            "@first\n",
            "(@ma)",
            "@ma,",
            "",
        ] {
            assert!(reference_at(prefix, prefix.len()).is_none(), "{prefix:?}");
        }
    }

    #[test]
    fn quoted_references_round_trip_escapes_and_spaces() {
        let path = r#"dir/a "b"\c @notes.md"#;
        let quoted = reference(path, " today");
        let text = format!("See {quoted} today");
        let end = 4 + quoted.len();
        for caret in [5, text.find("notes").unwrap(), end - 1, end] {
            assert_eq!(reference_at(&text, caret), Some(4..end));
        }
        assert_eq!(query_at(&quoted).unwrap(), path);
        assert_eq!(reference_at(&text, end + 1), None);
        assert_eq!(query_at(&text[4..end + 1]), None);
        for path in ["data(1)", "file,@tag", "test!", "abc;@def", "a,b.rs"] {
            let word = reference(path, " today");
            let text = format!("{word}, today");
            assert_eq!(reference_at(&text, word.len()), Some(0..word.len()));
            assert_eq!(query_at(&word).unwrap(), path);
        }
    }

    #[test]
    fn references_quote_special_names_and_respect_text_after_the_caret() {
        assert_eq!(reference("a.rs", ""), "@a.rs ");
        assert_eq!(reference("a.rs", " now"), "@a.rs");
        assert_eq!(reference("a.rs", ")"), "@a.rs");
        assert_eq!(reference("a.rs", "now"), "@a.rs ");
        assert_eq!(
            reference(r#"dir/a "b"\c.md"#, ""),
            r#"@"dir/a \"b\"\\c.md" "#
        );
        for prefix in ["", "look ", "a\n", "("] {
            assert!(boundary(prefix));
        }
        for prefix in ["name", "git", "https://", "@"] {
            assert!(!boundary(prefix));
        }
    }

    #[test]
    fn explicit_choices_survive_reordering_and_eviction() {
        let visible = ["one".into(), "two".into()];
        let mut reordered = vec!["two".into(), "one".into()];
        assert_eq!(keep_selected(&visible, 1, &mut reordered), 0);
        let mut replaced = vec!["other".into(); search::MAX_RESULTS];
        let index = keep_selected(&reordered, 0, &mut replaced);
        assert_eq!(replaced[index], "two");
        assert_eq!(replaced.len(), search::MAX_RESULTS);
    }

    #[test]
    fn long_paths_show_the_filename_without_splitting_graphemes() {
        assert_ne!(
            path_label("dev/config/mysettings.toml", 16, &[]),
            path_label("prod/config/mysettings.toml", 16, &[])
        );
        let paths = ["dev", "prod"].map(|env| format!("services/{env}/config/mysettings.toml"));
        for (path, env) in paths.iter().zip(["dev", "prod"]) {
            let label = path_label(path, 18, &paths);
            assert!(label.contains(env) && label.ends_with(".toml"), "{label}");
            assert!(label.width() <= 18);
        }
        let paths = ["a", "b"].map(|env| format!("services/{env}/config.toml"));
        assert_eq!(path_label(&paths[0], 18, &paths), "…a/config.toml");
        let path = "source/another folder/💻é.rs";
        assert_eq!(path_label(path, 7, &[]), "…💻é.rs");
        for width in 1..40 {
            assert!(path_label(path, width, &[]).width() <= width);
        }
    }
}
