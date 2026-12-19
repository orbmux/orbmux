use super::super::Frame;
use crate::editor::{
    Buffer, Position,
    vim::{Mode, View},
};
use crate::ui::layout::{self, Theme};
use clap::builder::styling::Style;
use std::{collections::VecDeque, ops::Range};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Default)]
pub(in crate::ui::client) struct Viewport {
    // Keep the first visible character anchored across resizes.
    top: Option<Position>,
}

impl Viewport {
    pub(super) fn frame(
        &mut self,
        buffer: &Buffer,
        view: &View,
        title: &str,
        size: (usize, usize),
        theme: Theme,
    ) -> Frame {
        self.draw(buffer, view, title, size, theme, None)
    }

    pub(in crate::ui::client) fn draw(
        &mut self,
        buffer: &Buffer,
        view: &View,
        title: &str,
        (w, h): (usize, usize),
        theme: Theme,
        buffer_hint: Option<&str>,
    ) -> Frame {
        if w == 0 || h == 0 {
            return (vec![], None);
        }
        let header = usize::from(h >= 3);
        let footer = usize::from(h >= 2);
        let mut lines = Vec::with_capacity(h);
        if header > 0 {
            lines.push(layout::paint(
                &layout::clip(title, w),
                theme.active_label.bold(),
            ));
        }
        let (body, cursor) = self.content(buffer, view, w, h - header - footer, false);
        lines.extend(body);
        lines.resize(h - footer, String::new());
        if footer > 0 {
            lines.push(Self::footer(view, w, theme, buffer_hint));
        }
        (lines, cursor.map(|(row, col)| (row + header, col)))
    }

    pub(in crate::ui::client) fn footer(
        view: &View,
        w: usize,
        theme: Theme,
        buffer_hint: Option<&str>,
    ) -> String {
        let mode = match view.mode() {
            Mode::Normal => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Visual { .. } => "VISUAL",
        };
        let hint = if let Some(keys) = buffer_hint {
            if w < 8 {
                mode[..1].to_owned()
            } else {
                format!("{mode} · {keys}")
            }
        } else {
            match w {
                28.. => format!("{mode} · F3 return · F5 park"),
                24.. => format!("{mode} F3 return F5 park"),
                16.. => format!("{mode} F3 return"),
                9.. => format!("{mode} F3"),
                4.. => format!("{} F3", &mode[..1]),
                _ => mode[..1].to_owned(),
            }
        };
        layout::paint(
            &layout::padded(&hint, w),
            theme.on_surface(theme.prompt).bold(),
        )
    }

    pub(in crate::ui::client) fn content(
        &mut self,
        buffer: &Buffer,
        view: &View,
        w: usize,
        h: usize,
        pad: bool,
    ) -> Frame {
        let text = buffer.text();
        let caret = view.caret().position;
        let selected = view
            .selection(buffer)
            .ok()
            .flatten()
            .unwrap_or(caret..caret);
        // Skip entire logical lines that cannot fit above the caret. As we wrap,
        // keep only offsets for a screenful of rows and stop once it is full.
        let top = self
            .top
            .unwrap_or(Position {
                line: 0,
                grapheme: 0,
            })
            .min(caret);
        let line = top.line.max(caret.line.saturating_sub(h - 1));
        let text = text.splitn(line + 1, '\n').last().unwrap_or_default();
        let mut pos = Position { line, grapheme: 0 };
        let mut rows = VecDeque::with_capacity(h);
        let mut end = text.len();
        let mut col = 0;
        let mut cursor = None;
        for (byte, cluster) in text.grapheme_indices(true).chain([(text.len(), "")]) {
            let boundary = matches!(cluster, "\n" | "\r\n" | "");
            // A selected break or insertion point needs a real terminal cell.
            let width = if boundary {
                usize::from(pos == caret || selected.contains(&pos))
            } else {
                glyph(cluster, w).1
            };
            if col == 0 || col + width > w {
                if pos <= top {
                    rows.clear();
                }
                if rows.len() == h {
                    if cursor.is_some() {
                        end = byte;
                        break;
                    }
                    rows.pop_front();
                }
                rows.push_back((pos, byte));
                col = 0;
            }
            if pos == caret {
                cursor = Some((rows.len() - 1, col));
            }
            if boundary {
                pos.line += 1;
                pos.grapheme = 0;
                col = 0;
            } else {
                pos.grapheme += 1;
                col += width;
            }
        }
        self.top = rows.front().map(|&(pos, _)| pos);
        let mut body = Vec::with_capacity(rows.len());
        while let Some((pos, start)) = rows.pop_front() {
            let next = rows.front().map_or(end, |&(_, byte)| byte);
            body.push(paint_row(&text[start..next], pos, &selected, w, pad));
        }
        (body, cursor)
    }
}

fn glyph(cluster: &str, w: usize) -> (&str, usize) {
    if cluster == "\t" {
        return (&"    "[..w.min(4)], w.min(4));
    }
    if cluster.chars().any(char::is_control) {
        return (" ", 1);
    }
    match cluster.width() {
        0 => ("◌", 1),
        width if width > w => ("…", 1),
        width => (cluster, width),
    }
}

fn paint_row(
    text: &str,
    mut pos: Position,
    selected: &Range<Position>,
    w: usize,
    pad: bool,
) -> String {
    let mut row = String::new();
    let mut highlight = None;
    for cluster in text.graphemes(true) {
        let active = selected.contains(&pos);
        if !active && matches!(cluster, "\n" | "\r\n") {
            break;
        }
        let start = row.len();
        row.push_str(glyph(cluster, w).0);
        if active {
            highlight.get_or_insert(start..row.len()).end = row.len();
        }
        pos.grapheme += 1;
    }
    // Measure visible cells before adding selection escapes. Text drawn to
    // the right of an embedded editor must keep its requested column.
    if pad {
        row.extend(std::iter::repeat_n(' ', w.saturating_sub(row.width())));
    }
    if let Some(range) = highlight {
        let painted = layout::paint(&row[range.clone()], Style::new().invert());
        row.replace_range(range, &painted);
    }
    row
}

#[cfg(test)]
mod tests;
