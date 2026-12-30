//! A picker only draws the rows supplied by the plugin. Positions in a label
//! count Unicode characters, while the terminal and cursor use display cells.
use super::*;
use clap::builder::styling::Style;

pub(super) fn input(
    prompt: &str,
    query: &str,
    cursor: usize,
    width: usize,
    theme: Theme,
) -> (String, usize) {
    let prompt = clip(prompt, width / 3);
    let room = width - prompt.width();
    let (before, after) = query.split_at(cursor);
    // Keep some context to the right when editing the middle of a long query,
    // and leave a cell for the cursor even at the end of the line.
    let reserve = after.width().clamp(1, (room / 4).max(3).min(room));
    let mut col = 0;
    let mut start = cursor;
    for (i, glyph) in before.grapheme_indices(true).rev() {
        let cells = glyph.width();
        if col + cells > room - reserve {
            break;
        }
        col += cells;
        start = i;
    }
    let prefix = layout::paint(&prompt, theme.on_surface(theme.prompt).bold());
    let text = layout::paint(&layout::padded(&query[start..], room), theme.surface);
    (prefix + &text, prompt.width() + col)
}

fn choice(row: &PickerRow, selected: bool, width: usize, theme: Theme) -> String {
    let marker = if width < 4 {
        ""
    } else if selected {
        "› "
    } else {
        "  "
    };
    let base = if selected {
        theme.surface.bold()
    } else {
        Style::new()
    };
    let accent = if selected {
        theme.on_surface(theme.prompt)
    } else {
        theme.prompt
    };
    let matched = accent.bold().underline();
    let mut line = layout::paint(marker, base);
    let room = width - marker.width();
    let label = clip(&row.label, room);
    // Don't highlight a truncation mark in place of a hidden hit.
    let visible = if label != row.label {
        label.strip_suffix('…').unwrap_or(&label)
    } else {
        &label
    };
    let mut positions = row.highlights.as_slice();
    let mut next = 1;
    let mut start = 0;
    let mut style = base;
    for (i, glyph) in visible.grapheme_indices(true) {
        next += glyph.chars().count();
        let hits = positions.partition_point(|&pos| pos < next);
        positions = &positions[hits..];
        let target = if hits > 0 { matched } else { base };
        if style != target {
            if start < i {
                line.push_str(&layout::paint(&visible[start..i], style));
            }
            start = i;
            style = target;
        }
    }
    line.push_str(&layout::paint(&visible[start..], style));
    let tail = &label[visible.len()..];
    line.push_str(&layout::paint(
        &layout::padded(tail, room.saturating_sub(visible.width())),
        base,
    ));
    line
}

fn preview(row: &PickerRow, kind: PickerKind, width: usize, height: usize) -> Vec<String> {
    let lines = if row.preview.is_empty() {
        std::slice::from_ref(if kind == PickerKind::Thread {
            &row.address
        } else {
            &row.label
        })
    } else {
        &row.preview
    };
    lines
        .iter()
        .flat_map(|s| layout::wrap(s, width))
        .take(height)
        .collect()
}

pub(super) fn frame(
    panel: &Panel,
    picker: &Picker,
    notice: &str,
    w: usize,
    h: usize,
    theme: Theme,
) -> Frame {
    if w == 0 || h == 0 {
        return (vec![], None);
    }
    let margin = layout::gutter(w);
    let width = w - 2 * margin;
    let mut footer = Vec::new();
    if !notice.is_empty() && h >= 3 {
        footer.push(layout::paint(
            &clip(notice, width),
            theme.active_label.bold(),
        ));
    }
    let selected = (!panel.awaiting_selection).then_some(panel.selected);
    if h - footer.len() >= 4 && selected.is_none() {
        footer.push(layout::muted(&clip("↑/↓ select a row   Esc cancel", width)));
    } else if h - footer.len() >= 4 {
        let hints = [
            "↑/↓ or Ctrl-N/P move   Enter open   Esc cancel",
            "↑/↓ move   Enter open   Esc cancel",
            "↑↓  Enter open  Esc",
        ];
        let hint = hints
            .iter()
            .find(|s| s.width() <= width)
            .copied()
            .unwrap_or("↑↓ Enter Esc");
        footer.push(layout::muted(&clip(hint, width)));
    }
    let height = h - footer.len();
    let split = w >= 80 && height >= 3;
    let right = if split {
        (width * 2 / 5).min(52)
    } else {
        width
    };
    let left = if split { width - right - 3 } else { width };
    let mut lines = Vec::new();
    if height >= 3 {
        let count = if panel.pending {
            "…".into()
        } else if picker.rows.is_empty() {
            "0".into()
        } else if panel.awaiting_selection {
            format!("– / {}", picker.rows.len())
        } else {
            format!("{} / {}", panel.selected + 1, picker.rows.len())
        };
        let (title, gap, count) = layout::edges(&panel.title, &count, left);
        lines
            .push(layout::paint(&title, theme.active_label.bold()) + &gap + &layout::muted(&count));
    }
    let (prompt, col) = input(
        &picker.prompt,
        &picker.query.text,
        picker.query.cursor,
        left,
        theme,
    );
    let cursor = (lines.len(), margin + col);
    lines.push(prompt);

    let room = height - lines.len();
    let preview_room = if split {
        height - 1
    } else {
        (room / 2).saturating_sub(1)
    };
    let details = selected
        .and_then(|index| picker.rows.get(index))
        .map(|row| preview(row, picker.kind, right, preview_room))
        .unwrap_or_default();
    let stacked = !split && !details.is_empty();
    let results = if stacked {
        room - details.len() - 1
    } else {
        room
    };
    let skip = selected
        .unwrap_or(0)
        .saturating_sub(results / 2)
        .min(picker.rows.len().saturating_sub(results));
    for (i, row) in picker.rows.iter().enumerate().skip(skip).take(results) {
        lines.push(choice(row, selected == Some(i), left, theme));
    }
    if picker.rows.is_empty() && results > 0 {
        let message = if panel.pending {
            "Searching…"
        } else {
            match picker.kind {
                PickerKind::Thread => "No matching threads",
                PickerKind::Tab => "No matching tabs",
                PickerKind::Custom => "No matching results",
            }
        };
        lines.push(layout::muted(&layout::padded(message, left)));
    }
    if split {
        lines.resize(height, " ".repeat(left));
        let divider = layout::muted(" │ ");
        let label = layout::paint("Preview", theme.active_label.bold());
        let mut preview = std::iter::once(label).chain(details);
        for line in &mut lines {
            line.push_str(&divider);
            if let Some(text) = preview.next() {
                line.push_str(&text);
            }
        }
    } else if stacked {
        lines.resize(height - details.len() - 1, String::new());
        lines.push(layout::muted(&clip(
            &format!("Preview {}", "─".repeat(width.saturating_sub(8))),
            width,
        )));
        lines.extend(details);
    }
    lines.resize(height, String::new());
    lines.extend(footer);
    layout::inset(&mut lines, margin);
    (lines, Some(cursor))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> PickerRow {
        PickerRow {
            address: "host/thread".into(),
            label: "東e\u{301}京ABC".into(),
            highlights: vec![3, 4, 6],
            preview: vec![],
        }
    }

    #[test]
    fn query_scrolls_by_graphemes_and_keeps_caret_in_bounds() {
        let text = "abc東京e\u{301}def";
        let (line, col) = input("› ", text, text.len(), 9, Theme::default());
        assert!(line.contains("京e\u{301}def "));
        assert_eq!(col, 8);
        let (line, col) = input("› ", text, "abc東".len(), 10, Theme::default());
        assert!(line.contains("東京"));
        assert_eq!(col, 7);
        for width in 1..16 {
            assert!(input("Search ", text, text.len(), width, Theme::default()).1 < width);
        }
    }

    #[test]
    fn highlights_apply_to_whole_graphemes_and_exclude_the_ellipsis() {
        let accent = Style::new().bold().underline();
        for selected in [true, false] {
            let line = choice(&row(), selected, 9, Theme::default());
            assert!(line.contains(&layout::paint("e\u{301}京", accent)));
            assert!(!line.contains(&layout::paint("…", accent)));
            assert!(line.contains('…'));
        }
    }

    #[test]
    fn preview_uses_address_only_when_no_lines_were_provided() {
        let mut row = row();
        assert_eq!(preview(&row, PickerKind::Thread, 16, 3), ["host/thread"]);
        for kind in [PickerKind::Tab, PickerKind::Custom] {
            assert_eq!(preview(&row, kind, 16, 3), [row.label.as_str()]);
        }
        row.preview = vec!["東京都".into(), "next".into()];
        assert_eq!(preview(&row, PickerKind::Thread, 4, 2), ["東京", "都"]);
    }

    #[test]
    fn resizing_keeps_the_selection_and_its_preview_visible() {
        let query = "東京".repeat(20);
        let mut picker = Picker {
            prompt: "Find ".into(),
            query: Query {
                cursor: query.len(),
                text: query,
            },
            rows: vec![row(); 40],
            ..Picker::default()
        };
        picker.rows[39].label = "Selected".into();
        picker.rows[39].preview = vec!["Details".into()];
        let mut panel = Panel::new(1, "fixture.lua".into(), "Threads".into(), Some(picker));
        panel.selected = 39;
        panel.pending = false;
        for (w, h) in [(1, 1), (3, 5), (24, 8), (40, 16), (80, 24), (100, 32)] {
            let (lines, cursor) = panel.frame(&[], "Offline", w, h, Theme::default());
            assert_eq!(lines.len(), h);
            assert!(cursor.is_some_and(|(r, c)| r < h && c < w));
            let screen: String = lines
                .join("\n")
                .split('\x1b')
                .map(|s| {
                    s.strip_prefix('[')
                        .map_or(s, |sgr| sgr.split_once('m').unwrap().1)
                })
                .collect();
            assert!(screen.lines().all(|line| line.width() <= w));
            if w >= 24 {
                assert!(screen.contains("› Selected"));
                assert!(screen.contains("Details"));
                assert!(screen.contains("Offline"));
                assert!(screen.contains("40 / 40"));
                assert_eq!(screen.contains('│'), w >= 80);
            }
        }
    }
}
