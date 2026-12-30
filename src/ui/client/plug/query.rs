//! Single-line input for command search and Lua pickers. Editing never mutates a draft.
use super::*;

pub(super) fn cancel(key: KeyEvent) -> bool {
    key.code == Key::Esc
        || (key.code == Key::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL))
}

pub(super) fn selection(key: KeyEvent) -> Option<Key> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        Key::Up | Key::Down | Key::Enter => Some(key.code),
        Key::Char('n') if ctrl => Some(Key::Down),
        Key::Char('p') if ctrl => Some(Key::Up),
        _ => None,
    }
}

pub(super) type Query = Input<512>;

#[derive(Default)]
pub(super) struct Input<const LIMIT: usize> {
    pub text: String,
    pub cursor: usize,
}

impl<const LIMIT: usize> Input<LIMIT> {
    pub(super) fn insert(&mut self, text: &str) -> bool {
        let remaining = LIMIT.saturating_sub(self.text.chars().count());
        let clean: String = text
            .chars()
            .filter(|c| !c.is_control())
            .take(remaining)
            .collect();
        if clean.is_empty() {
            return false;
        }
        self.text.insert_str(self.cursor, &clean);
        self.cursor += clean.len();
        // A pasted base character may join the next combining mark.
        self.cursor = self
            .text
            .grapheme_indices(true)
            .find(|(i, _)| *i >= self.cursor)
            .map_or(self.text.len(), |(i, _)| i);
        true
    }

    pub(super) fn edit(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let before = || {
            self.text[..self.cursor]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        let after = || {
            self.cursor
                + self.text[self.cursor..]
                    .graphemes(true)
                    .next()
                    .map_or(0, str::len)
        };
        match key.code {
            Key::Left => self.cursor = before(),
            Key::Right => self.cursor = after(),
            Key::Home => self.cursor = 0,
            Key::End => self.cursor = self.text.len(),
            Key::Backspace if self.cursor > 0 => {
                let start = before();
                self.text.replace_range(start..self.cursor, "");
                self.cursor = start;
                return true;
            }
            Key::Delete if self.cursor < self.text.len() => {
                self.text.replace_range(self.cursor..after(), "");
                return true;
            }
            Key::Char('u') if ctrl && !self.text.is_empty() => {
                self.text.clear();
                self.cursor = 0;
                return true;
            }
            Key::Char(c) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                return self.insert(c.encode_utf8(&mut [0; 4]));
            }
            _ => {}
        }
        false
    }
}

// A command can execute code. Never submit the prefix of a rejected paste
// or join its lines. Keep focus here until the operator explicitly leaves.
const COMMAND_LIMIT: usize = 1024;

#[derive(Default)]
pub(super) struct CommandLine {
    input: Input<COMMAND_LIMIT>,
    rejected: bool,
}

impl CommandLine {
    pub(super) fn paste(&mut self, text: &str) {
        let room = COMMAND_LIMIT.saturating_sub(self.input.text.chars().count());
        if text.chars().take(room + 1).count() > room || text.contains(char::is_control) {
            self.rejected = true;
        } else if !self.rejected {
            self.input.insert(text);
        }
    }

    pub(super) fn edit(&mut self, key: KeyEvent) {
        if let Key::Char(c) = key.code
            && !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            self.paste(c.encode_utf8(&mut [0; 4]));
        } else if !self.rejected {
            self.input.edit(key);
        }
    }

    pub(super) fn complete<'a>(
        &mut self,
        registry: &'a Registry,
        tabs: impl Iterator<Item = &'a str>,
    ) {
        if !self.rejected && self.input.cursor == self.input.text.len() {
            command_line::complete(&mut self.input.text, registry, tabs);
            self.input.cursor = self.input.text.len();
        }
    }

    pub(super) fn finish(self) -> Option<String> {
        (!self.rejected).then_some(self.input.text)
    }

    pub(super) fn frame(&self, width: usize, theme: Theme) -> (String, usize) {
        if width == 0 {
            return (String::new(), 0);
        }
        if self.rejected {
            return (
                clip("Use :Lua for long or multiline code · Esc cancel", width),
                0,
            );
        }
        picker::input(":", &self.input.text, self.input.cursor, width, theme)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_is_bounded_and_edits_whole_graphemes() {
        let mut picker = Query::default();
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        assert!(picker.insert("a\u{301}\n東\t京"));
        assert_eq!(picker.text, "a\u{301}東京");
        assert!(!picker.edit(key(Key::Home)));
        assert!(picker.edit(key(Key::Delete)));
        assert_eq!(picker.text, "東京");
        assert!(!picker.edit(key(Key::Right)));
        assert!(picker.edit(key(Key::Backspace)));
        assert!(picker.insert(&"é".repeat(600)));
        assert_eq!(picker.text, "é".repeat(511) + "京");
        assert!(!picker.insert("x"));
        assert!(picker.edit(KeyEvent::new(Key::Char('u'), KeyModifiers::CONTROL)));
        assert!(picker.text.is_empty());
        assert_eq!(picker.cursor, 0);
    }
}
