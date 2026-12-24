//! Cell-based layout shared by the Orbmux screens and tmux popups.
use clap::builder::styling::Style;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Theme {
    /// Effective current-window style of the viewing client.
    pub active_label: Style,
    /// Effective active-pane border style of the viewing client.
    pub prompt: Style,
    pub surface: Style,
    /// Use the terminal's color palette for thread states.
    pub status_colors: bool,
}

impl Theme {
    pub fn on_surface(self, accent: Style) -> Style {
        accent
            .fg_color(accent.get_fg_color().or(self.surface.get_fg_color()))
            .bg_color(accent.get_bg_color().or(self.surface.get_bg_color()))
    }
}

pub(crate) const NUMBER_LABEL_WIDTH: usize = "[0] ".len();

/// Single-key shortcuts occupy a fixed column so longer lists stay aligned.
pub(crate) fn numbered_label(number: usize, label: &str) -> String {
    if number < 10 {
        format!("[{number}] {label}")
    } else {
        format!("    {label}")
    }
}

// Lay out plain text in terminal cells first. Only the renderer may add terminal controls.
pub(crate) fn inline(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

pub(crate) fn clip(text: &str, width: usize) -> String {
    let text = inline(text);
    if text.width() <= width {
        return text;
    }
    if width == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut remaining = width - 1;
    for cluster in text.graphemes(true) {
        if cluster.width() > remaining {
            break;
        }
        remaining -= cluster.width();
        out.push_str(cluster);
    }
    out.push('…');
    out
}

pub(crate) fn wrap(text: &str, width: usize) -> Vec<String> {
    wrap_lines(text, width, true)
}

pub(crate) fn wrap_lines(text: &str, width: usize, word_wrap: bool) -> Vec<String> {
    wrap_with_breaks(text, width, word_wrap, |_| {})
}

fn wrap_with_breaks(
    text: &str,
    width: usize,
    word_wrap: bool,
    mut line_break: impl FnMut(usize),
) -> Vec<String> {
    let mut lines = Vec::new();
    if width == 0 {
        return lines;
    }
    for paragraph in text.split('\n') {
        if !lines.is_empty() {
            line_break(lines.len() - 1);
        }
        let clean = inline(&paragraph.replace('\t', "    "));
        if clean.width() <= width {
            lines.push(clean);
            continue;
        }
        let mut rest = clean.as_str();
        loop {
            let mut used = 0;
            let mut end = 0;
            let mut last_space = None;
            let mut has_word = false;
            for (i, cluster) in rest.grapheme_indices(true) {
                if word_wrap && cluster == " " && has_word {
                    last_space = Some(i);
                }
                if cluster.width() > width - used {
                    break;
                }
                used += cluster.width();
                has_word |= cluster != " ";
                end = i + cluster.len();
            }
            if end == rest.len() {
                lines.push(rest.to_owned());
                break;
            } else if end == 0 {
                // A double-cell glyph in a one-cell pane.
                lines.push("…".into());
                rest = &rest[rest.graphemes(true).next().unwrap().len()..];
            } else if let Some(space) = last_space {
                lines.push(rest[..space].trim_end_matches(' ').into());
                rest = rest[space..].trim_start_matches(' ');
            } else {
                lines.push(rest[..end].into());
                rest = &rest[end..];
            }
            if rest.is_empty() {
                break;
            }
        }
    }
    lines
}

/// Keep each field together when moving it to a continuation line.
pub(crate) fn fields(parts: impl IntoIterator<Item = String>, width: usize) -> Vec<String> {
    separated(parts, width, " | ")
}

pub(crate) fn shortcuts(parts: impl IntoIterator<Item = String>, width: usize) -> Vec<String> {
    separated(parts, width, "   ")
        .iter()
        .map(|s| muted(s))
        .collect()
}

fn separated(
    parts: impl IntoIterator<Item = String>,
    width: usize,
    separator: &str,
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for part in parts {
        let part = inline(&part);
        if let Some(last) = lines.last_mut()
            && last.width() + separator.width() + part.width() <= width
        {
            last.push_str(separator);
            last.push_str(&part);
        } else if part.width() <= width {
            lines.push(part);
        } else {
            lines.extend(wrap(&part, width));
        }
    }
    lines
}

pub(crate) fn paint(text: &str, style: Style) -> String {
    format!("{style}{text}{style:#}")
}

pub(crate) fn muted(text: &str) -> String {
    paint(text, Style::new().dimmed())
}

/// These helpers take plain text. Padding and clipping always precede styling.
pub(crate) fn padded(text: &str, width: usize) -> String {
    let text = clip(text, width);
    let gap = width.saturating_sub(text.width());
    format!("{text}{}", " ".repeat(gap))
}

pub(crate) fn highlight(text: &str, width: usize) -> String {
    paint(&padded(text, width), Style::new().invert())
}

pub(crate) fn choice(label: &str, selected: bool, width: usize, surface: Style) -> String {
    if selected {
        paint(&padded(&format!("› {label}"), width), surface.bold())
    } else {
        clip(&format!("  {label}"), width)
    }
}

pub(crate) fn chooser(
    headings: &[String],
    choices: &[String],
    selected: usize,
    details: &[String],
    keys: &[&str],
    size: (usize, usize),
    theme: Theme,
) -> Vec<String> {
    let (width, height) = size;
    let mut lines = Vec::new();
    for (i, heading) in headings.iter().enumerate() {
        let style = if i == 0 {
            theme.active_label.bold()
        } else {
            Style::new().dimmed()
        };
        lines.push(paint(&clip(heading, width), style));
    }
    let mut footer: Vec<_> = details.iter().map(|s| muted(&clip(s, width))).collect();
    footer.extend(
        fields(keys.iter().map(|s| s.to_string()), width)
            .iter()
            .map(|s| muted(s)),
    );
    let gaps = height >= lines.len() + footer.len() + 3;
    if gaps {
        lines.push(String::new());
        footer.insert(0, String::new());
    }
    footer.truncate(height.saturating_sub(2));
    lines.truncate(height.saturating_sub(footer.len() + 1));
    let room = height.saturating_sub(lines.len() + footer.len());
    let skip = (selected + 1).saturating_sub(room);
    for (i, label) in choices.iter().enumerate().skip(skip).take(room) {
        lines.push(choice(label, i == selected, width, theme.surface));
    }
    lines.extend(footer);
    lines.resize(height, String::new());
    lines
}

pub(crate) fn gutter(width: usize) -> usize {
    match width {
        0..=31 => 0,
        32..=63 => 1,
        _ => 2,
    }
}

/// Given two labels, leave a gap between them and keep both ends inside the pane.
pub(crate) fn edges(left: &str, right: &str, width: usize) -> (String, String, String) {
    let right = clip(right, width / 2);
    let left = clip(
        left,
        width.saturating_sub(right.width() + usize::from(!right.is_empty())),
    );
    let gap = " ".repeat(width.saturating_sub(left.width() + right.width()));
    (left, gap, right)
}

pub(crate) fn inset(lines: &mut [String], margin: usize) {
    if margin > 0 {
        let spaces = " ".repeat(margin);
        for line in lines.iter_mut().filter(|l| !l.is_empty()) {
            line.insert_str(0, &spaces);
        }
    }
}

/// Wrap and scroll the editable text before painting its full-width background.
pub(crate) fn prompt_band(
    text: &str,
    editing: bool,
    width: usize,
    room: usize,
    theme: Theme,
) -> (Vec<String>, Option<(usize, usize)>) {
    if editing {
        prompt_band_at(text, text.len(), width, room, theme)
    } else {
        prompt_rows(text, None, 0..0, width, room, theme)
    }
}

pub(crate) fn prompt_band_at(
    text: &str,
    byte: usize,
    width: usize,
    room: usize,
    theme: Theme,
) -> (Vec<String>, Option<(usize, usize)>) {
    prompt_band_selected(text, byte, 0..0, width, room, theme)
}

pub(crate) fn prompt_band_selected(
    text: &str,
    byte: usize,
    selection: Range<usize>,
    width: usize,
    room: usize,
    theme: Theme,
) -> (Vec<String>, Option<(usize, usize)>) {
    prompt_rows(text, Some(byte), selection, width, room, theme)
}

fn prompt_rows(
    text: &str,
    caret: Option<usize>,
    selection: Range<usize>,
    width: usize,
    room: usize,
    theme: Theme,
) -> (Vec<String>, Option<(usize, usize)>) {
    if width == 0 || room == 0 {
        return (vec![], None);
    }
    let mut breaks = Vec::new();
    let mut rows = wrap_with_breaks(&format!("› {text}"), width, caret.is_none(), |i| {
        if !selection.is_empty() {
            breaks.push(i);
        }
    });
    let mut row = rows.len() - 1;
    let mut col = rows[row].width();
    let mut extra_row = None;
    if let Some(byte) = caret {
        let (before, after) = text.split_at_checked(byte).unwrap_or((text, ""));
        if !after.is_empty() {
            // Use the same tab, control and grapheme rules as the full input.
            let prefix = wrap_lines(&format!("› {before}"), width, false);
            row = prefix.len() - 1;
            col = prefix[row].width();
        }
        if col == width {
            row += 1;
            if row == rows.len() || after.starts_with('\n') {
                rows.insert(row, String::new());
                extra_row = Some(row);
                for end in &mut breaks {
                    if *end >= row - 1 {
                        *end += 1;
                    }
                }
            }
            col = 0;
        } else if col > 0
            && after
                .graphemes(true)
                .next()
                .is_some_and(|g| g.width() > width - col)
        {
            // A wide grapheme wrapped before using the last cell.
            row += 1;
            col = 0;
        }
    }
    // Measure both ends in the sanitized, wrapped text. Source byte
    // offsets cannot index rows after expanding tabs or replacing controls.
    let endpoint = |byte: usize| {
        let prefix = wrap_lines(&format!("› {}", &text[..byte]), width, false);
        let row = prefix.len() - 1;
        (
            row + usize::from(extra_row.is_some_and(|extra| extra <= row)),
            prefix[row].len(),
        )
    };
    let selected = (!selection.is_empty() && text.get(selection.clone()).is_some())
        .then(|| endpoint(selection.start)..endpoint(selection.end));
    let ruled = room >= 3 && width >= 20;
    let available = room - 2 * usize::from(ruled);
    let skip = row
        .saturating_sub(available / 2)
        .min(rows.len().saturating_sub(available));
    let mut lines = Vec::new();
    if ruled {
        lines.push(paint(&"─".repeat(width), theme.prompt));
    }
    for (i, line) in rows.into_iter().enumerate().skip(skip).take(available) {
        let row = padded(&line, width);
        let mut start = 0;
        let mut painted = String::new();
        if i == 0 {
            let accent = theme.on_surface(theme.prompt);
            painted = paint("›", accent.bold());
            start = "›".len();
        }
        if let Some(bounds) = &selected
            && (bounds.start.0..=bounds.end.0).contains(&i)
        {
            let from = if i == bounds.start.0 {
                bounds.start.1
            } else {
                start
            };
            // Invert the first padding cell for a selected line break.
            let to = if i == bounds.end.0 {
                bounds.end.1
            } else if breaks.binary_search(&i).is_ok() {
                (line.len() + 1).min(row.len())
            } else {
                line.len()
            };
            if from < to
                && let Some(part) = row.get(from..to)
            {
                painted.push_str(&paint(&row[start..from], theme.surface));
                painted.push_str(&paint(part, theme.surface.invert()));
                start = to;
            }
        }
        painted.push_str(&paint(&row[start..], theme.surface));
        lines.push(painted);
    }
    let cursor = caret.map(|_| (usize::from(ruled) + row - skip, col));
    if ruled {
        lines.push(muted(&"─".repeat(width)));
    }
    (lines, cursor)
}

pub(crate) fn name_form(
    title: &str,
    label: &str,
    text: &str,
    hint: &str,
    width: usize,
    height: usize,
    theme: Theme,
) -> (Vec<String>, Option<(usize, usize)>) {
    if width == 0 || height == 0 {
        return (vec![], None);
    }
    let mut header = vec![
        choice(title, true, width, theme.surface),
        String::new(),
        clip(label, width),
    ];
    let mut keys = wrap(hint, width);
    keys.truncate(height.saturating_sub(2));
    header.truncate(height.saturating_sub(keys.len() + 1));
    let row = header.len();
    let (input, cursor) = prompt_band(text, true, width, 1, theme);
    header.extend(input);
    header.extend(keys.iter().map(|s| muted(s)));
    header.resize(height, String::new());
    (header, cursor.map(|(_, col)| (row, col)))
}

pub(crate) fn age(at: u64, now: u64) -> String {
    let seconds = now.saturating_sub(at);
    let (amount, unit) = match seconds {
        0..60 => (seconds, "s"),
        60..3600 => (seconds / 60, "m"),
        3600..86400 => (seconds / 3600, "h"),
        _ => (seconds / 86400, "d"),
    };
    format!("{amount}{unit} ago")
}

#[cfg(test)]
mod prompt_tests {
    use super::*;

    #[test]
    fn prompt_selection_tracks_sanitized_cells_and_wraps_without_moving_the_caret() {
        let text = "a\t界e\u{301}\x1b[2J\nnext";
        let end = "a\t界e\u{301}\x1b".len();
        let (rows, cursor) = prompt_band_selected(text, end, 1..end, 7, 4, Theme::default());
        assert_eq!(cursor, prompt_band_at(text, end, 7, 4, Theme::default()).1);
        assert!(rows[0].ends_with(&highlight("", 4)));
        assert!(rows[1].starts_with(&highlight("界e\u{301} ", 4)));
        assert!(!rows.iter().any(|line| line.contains("\x1b[2J")));
        assert!(!rows[2].contains("\x1b"));
    }

    #[test]
    fn selection_highlights_newlines_and_scrolls_with_the_active_end() {
        let text = "abcd\nx\nlast";
        let (rows, cursor) = prompt_band_selected(text, 4, 4..7, 6, 3, Theme::default());
        assert_eq!(cursor, Some((1, 0)));
        assert!(rows[1].starts_with(&highlight(" ", 1)));
        assert!(rows[2].starts_with(&highlight("x ", 2)));
        let (rows, cursor) = prompt_band_selected(text, 7, 4..7, 6, 1, Theme::default());
        assert_eq!(cursor, Some((0, 0)));
        assert_eq!(rows, ["last  "]);
    }

    #[test]
    fn cursor_stays_inside_short_panes_on_every_grapheme_boundary() {
        for text in [
            "a\u{200b}b\t👩‍💻\n",
            "ab\u{200b}",
            "لام\r\n界e\u{301}",
            "\x1b[2J\n\nend",
        ] {
            for byte in text.grapheme_indices(true).map(|p| p.0).chain([text.len()]) {
                for width in 1..=12 {
                    for room in 1..=4 {
                        let (rows, cursor) =
                            prompt_band_at(text, byte, width, room, Theme::default());
                        let (row, col) = cursor.unwrap();
                        assert!(
                            row < rows.len() && col < width,
                            "{text:?} {byte} {width} {room} {cursor:?}"
                        );
                        assert!(!rows[row].contains("\x1b[2J"));
                    }
                }
            }
        }
    }

    #[test]
    fn prompt_scrolls_to_the_selected_line_and_measurements_use_terminal_cells() {
        let text = "top\n界e\u{301}\tX\nmiddle\nbottom";
        let (rows, cursor) =
            prompt_band_at(text, "top\n界e\u{301}\t".len(), 20, 3, Theme::default());
        assert_eq!(cursor, Some((1, 7)));
        assert_eq!(rows[1].trim_end(), "界e\u{301}    X");
        let (rows, cursor) = prompt_band_at(text, 0, 20, 3, Theme::default());
        assert_eq!(cursor, Some((1, 2)));
        assert!(rows[1].contains("top"));
    }

    #[test]
    fn a_caret_before_a_wrapped_wide_character_follows_that_character() {
        let text = "ab界text";
        let (rows, cursor) = prompt_band_at(text, 2, 5, 1, Theme::default());
        assert_eq!(cursor, Some((0, 0)));
        assert!(rows[0].starts_with("界"));
        let (_, cursor) = prompt_band_at(text, 2, 6, 3, Theme::default());
        assert_eq!(cursor, Some((0, 4)));
    }

    #[test]
    fn selecting_only_a_wrapped_wide_character_does_not_invert_the_preceding_gap() {
        let text = "ab界text";
        let (rows, _) = prompt_band_selected(text, 2, 2..5, 5, 3, Theme::default());
        assert_eq!(
            rows[0],
            prompt_band_at(text, 2, 5, 3, Theme::default()).0[0]
        );
        assert!(rows[1].starts_with(&highlight("界", 2)));
    }

    #[test]
    fn full_input_rows_leave_a_cursor_cell_before_the_line_break() {
        let (rows, cursor) = prompt_band_at("ab\ny", 2, 4, 3, Theme::default());
        assert_eq!(cursor, Some((1, 0)));
        assert_eq!(rows[1].trim(), "");
        assert_eq!(rows[2].trim(), "y");
    }
}
