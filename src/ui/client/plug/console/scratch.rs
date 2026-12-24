//! One private Vim document. Only explicit commands hand source to the console.
use super::super::*;
use crate::{
    editor::vim::{self, Document, Mode},
    plugins::console::MAX_SOURCE as MAX_BYTES,
};

use super::Effect;

pub(super) struct Scratch {
    doc: Document,
    id: u64,
    viewport: native::Viewport,
}

impl Default for Scratch {
    fn default() -> Self {
        let mut doc = Document::bounded(MAX_BYTES);
        let id = doc.open();
        Self {
            doc,
            id,
            viewport: native::Viewport::default(),
        }
    }
}

impl Scratch {
    pub(super) fn input(&mut self, event: KeyEvent) -> Result<Effect> {
        if event.kind == KeyEventKind::Release {
            return Ok(Effect::Stay);
        }
        let Some(key) = native::vim_key(event) else {
            return Ok(Effect::Stay);
        };
        let view = self.doc.view(self.id);
        match key {
            vim::Key::Char('q') if view.idle_normal() => return Ok(Effect::Close),
            vim::Key::Char(':') if view.idle_normal() => return Ok(Effect::Command),
            vim::Key::Enter if view.mode() != Mode::Insert => {
                if event.kind != KeyEventKind::Press || !event.modifiers.is_empty() {
                    return Ok(Effect::Stay);
                }
                if let Some(text) = self.doc.selection_or_line(self.id)? {
                    let source = text.to_owned();
                    if matches!(view.mode(), Mode::Visual { .. }) {
                        self.doc.input(self.id, vim::Key::Escape)?;
                    }
                    return Ok(Effect::Eval(source));
                }
            }
            _ => {}
        }
        self.doc.input(self.id, key)?;
        Ok(Effect::Stay)
    }

    pub(super) fn paste(&mut self, text: &str) -> Result<()> {
        // Bound raw input before the editor normalizes line endings.
        ensure!(
            text.len() <= MAX_BYTES,
            "Buffer limit exceeded ({MAX_BYTES} bytes)"
        );
        self.doc.input(self.id, vim::Key::Paste(text))
    }

    pub(super) fn mode(&self) -> &'static str {
        match self.doc.view(self.id).mode() {
            Mode::Normal => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Visual { .. } => "VISUAL",
        }
    }

    pub(super) fn frame(&mut self, w: usize, h: usize, _theme: Theme) -> Frame {
        if w == 0 || h == 0 {
            return (vec![], None);
        }
        let (mut lines, cursor) =
            self.viewport
                .content(self.doc.buffer(), self.doc.view(self.id), w, h, false);
        lines.resize(h, String::new());
        (lines, cursor)
    }
}

#[cfg(test)]
mod tests;
