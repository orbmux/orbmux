//! A composer owns one draft. Opening a view moves its text into a native
//! buffer. Closing that view leaves the buffer's undo history intact.

use super::{Frame, Key, KeyEvent, KeyModifiers, Theme};
use crate::editor::{
    Buffer,
    vim::{self, View},
};
use anyhow::Result;
pub(super) use viewport::Viewport;

mod viewport;

pub(super) fn vim_key(event: KeyEvent) -> Option<vim::Key<'static>> {
    Some(match (event.code, event.modifiers) {
        (Key::Char('r'), KeyModifiers::CONTROL) => vim::Key::CtrlR,
        (Key::Char(c), mods) if (mods - KeyModifiers::SHIFT).is_empty() => vim::Key::Char(c),
        (Key::Tab, KeyModifiers::NONE) => vim::Key::Char('\t'),
        (Key::Esc, _) => vim::Key::Escape,
        (Key::Enter, _) => vim::Key::Enter,
        (Key::Backspace, _) => vim::Key::Backspace,
        (Key::Delete, _) => vim::Key::Delete,
        _ => return None,
    })
}

pub(super) enum Draft {
    Plain(String),
    Buffered(Box<Editor>),
}

pub(super) struct Editor {
    buffer: Buffer,
    focus: Option<(View, Viewport)>,
}

impl Default for Draft {
    fn default() -> Self {
        Self::Plain(String::new())
    }
}

impl std::ops::Deref for Draft {
    type Target = str;

    fn deref(&self) -> &str {
        match self {
            Self::Plain(text) => text,
            Self::Buffered(editor) => editor.buffer.text(),
        }
    }
}

impl Draft {
    /// Ordinary typing edits a String directly. After F3, compare the first
    /// outside edit so a cancelled or unchanged $EDITOR visit keeps undo.
    pub fn edit<T>(&mut self, edit: impl FnOnce(&mut String) -> T) -> T {
        if let Self::Plain(text) = self {
            return edit(text);
        }
        debug_assert!(!self.active());
        let mut next = self.to_string();
        let result = edit(&mut next);
        if next != **self {
            *self = Self::Plain(next);
        }
        result
    }

    pub fn active(&self) -> bool {
        matches!(self, Self::Buffered(editor) if editor.focus.is_some())
    }

    fn open(&mut self) -> Result<()> {
        if let Self::Plain(text) = self {
            *self = Self::Buffered(Box::new(Editor {
                buffer: Buffer::new(std::mem::take(text)),
                focus: None,
            }));
        }
        if let Self::Buffered(editor) = self {
            let view = View::new(&editor.buffer, editor.buffer.end_caret())?;
            editor.focus = Some((view, Viewport::default()));
        }
        Ok(())
    }

    /// Consume every keystroke while focused, except F5 which deliberately
    /// resumes the existing composer park path after closing the view.
    pub fn key(&mut self, event: KeyEvent) -> Result<bool> {
        if !self.active() {
            if event.code != Key::F(3) || !event.modifiers.is_empty() {
                return Ok(false);
            }
            self.open()?;
            return Ok(true);
        }
        if matches!(event.code, Key::F(3 | 5)) && event.modifiers.is_empty() {
            if let Self::Buffered(editor) = self {
                editor.focus = None;
            }
            return Ok(event.code == Key::F(3));
        }
        match vim_key(event) {
            Some(key) => self.input(key),
            None => Ok(true),
        }
    }

    pub fn paste(&mut self, text: &str) -> Result<bool> {
        self.input(vim::Key::Paste(text))
    }

    fn input(&mut self, key: vim::Key<'_>) -> Result<bool> {
        if let Self::Buffered(editor) = self
            && let Some((view, _)) = &mut editor.focus
        {
            view.input(&mut editor.buffer, key)?;
            return Ok(true);
        }
        Ok(false)
    }

    pub fn frame(
        &mut self,
        title: impl FnOnce() -> String,
        size: (usize, usize),
        theme: Theme,
    ) -> Option<Frame> {
        let Self::Buffered(editor) = self else {
            return None;
        };
        let (view, viewport) = editor.focus.as_mut()?;
        Some(viewport.frame(&editor.buffer, view, &title(), size, theme))
    }
}

#[cfg(test)]
mod tests;
