//! A popup occupies cells of its host pane. The pane still owns focus and its
//! screen offset, and the plugin still renders an ordinary bounded frame.
use crate::ui::{
    client::Frame,
    layout::{self, Theme},
};
use crossterm::cursor::MoveToColumn;

pub(in crate::ui::client) struct Popup {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

impl Popup {
    pub fn fit(w: usize, h: usize) -> Option<Self> {
        if w < 24 || h < 8 {
            return None;
        }
        let x = w / 10;
        let y = (h / 10).max(1);
        Some(Self {
            x,
            y,
            width: w - 2 * (x + 1),
            height: h - 2 * (y + 1),
        })
    }

    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    pub fn compose(
        &self,
        (mut lines, _): Frame,
        (body, cursor): Frame,
        origin_x: usize,
        theme: Theme,
    ) -> Frame {
        lines.resize_with(2 * (self.y + 1) + self.height, String::new);
        let left = (origin_x + self.x) as u16;
        let outline = "─".repeat(self.width);
        let edge = |a: char, b: char| {
            let rule = layout::paint(&format!("{a}{outline}{b}"), theme.prompt);
            format!("{}{rule}", MoveToColumn(left))
        };
        lines[self.y].push_str(&edge('┌', '┐'));
        let top = self.y + 1;
        let bottom = top + self.height;
        lines[bottom].push_str(&edge('└', '┘'));

        // Clear each interior row before printing the already clipped editor
        // rows. Absolute moves preserve styled runs and wide glyphs intact.
        let side = layout::paint("│", theme.prompt);
        let blank = format!(
            "{}{side}{}{side}",
            MoveToColumn(left),
            " ".repeat(self.width)
        );
        let start = MoveToColumn(left + 1).to_string();
        for (i, line) in lines[top..bottom].iter_mut().enumerate() {
            line.push_str(&blank);
            if let Some(text) = body.get(i).filter(|s| !s.is_empty()) {
                line.push_str(&start);
                line.push_str(text);
            }
        }

        let cursor = cursor
            .filter(|&(row, col)| row < self.height && col < self.width)
            .map(|(row, col)| (top + row, self.x + 1 + col));
        (lines, cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::builder::styling::Style;

    #[test]
    fn popup_allows_room_for_the_outline_and_falls_back_in_tiny_panes() {
        for (w, h) in [(0, 0), (23, 24), (120, 7)] {
            assert!(Popup::fit(w, h).is_none());
        }
        for (w, h, inner) in [(24, 8, (18, 4)), (50, 14, (38, 10)), (120, 24, (94, 18))] {
            assert_eq!(Popup::fit(w, h).unwrap().size(), inner);
        }
    }

    #[test]
    fn popup_clears_the_interior_and_keeps_styled_rows_in_the_right_pane() {
        let popup = Popup::fit(24, 8).unwrap();
        let backdrop = "界".repeat(12);
        let title = layout::paint("編輯", Style::new().bold());
        let theme = Theme {
            prompt: Style::new().dimmed(),
            ..Theme::default()
        };
        let (lines, caret) = popup.compose(
            (vec![backdrop.clone(); 8], Some((0, 0))),
            (vec![title.clone()], Some((0, 4))),
            26,
            theme,
        );
        assert_eq!(lines.len(), 8);
        assert_eq!(lines[0], backdrop);
        assert_eq!(lines[7], backdrop);
        assert!(lines[1].contains(&layout::paint("┌──────────────────┐", theme.prompt)));
        assert!(lines[6].contains("└──────────────────┘"));
        let left = format!("{backdrop}{}", MoveToColumn(28));
        for line in &lines[1..7] {
            assert!(line.starts_with(&left), "{line:?}");
        }
        assert!(lines[2].ends_with(&format!("{}{title}", MoveToColumn(29))));
        for line in &lines[2..6] {
            assert!(line.contains(&" ".repeat(18)));
        }
        // The parent adds the pane offset when it places the terminal cursor.
        assert_eq!(caret, Some((2, 7)));
    }

    #[test]
    fn popup_never_shows_the_underlying_cursor_or_a_cursor_on_the_border() {
        let popup = Popup::fit(50, 14).unwrap();
        for invalid in [None, Some((10, 0)), Some((0, 38))] {
            let (lines, cursor) = popup.compose(
                (vec![], Some((0, 0))),
                (vec![], invalid),
                0,
                Theme::default(),
            );
            assert_eq!(cursor, None);
            assert_eq!(lines.len(), 14);
        }
    }
}
