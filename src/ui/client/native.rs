//! Terminal input and rendering for plugin buffers.

use super::{Key, KeyEvent, KeyModifiers};
use crate::editor::vim;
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
