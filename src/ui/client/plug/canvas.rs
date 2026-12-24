//! Background drawing has its own revision so rendering cannot consume a
//! command reply or interrupt typing. Each renderer belongs to one open view.
use super::{Frame, Theme, layout};
use crate::{
    model::lifecycle::Status,
    plugins::runtime::{
        Route,
        canvas::{Canvas, Drawing, Highlight, Input},
        regions::Layout,
    },
    ui::dashboard::status_style,
};
use anyhow::Result;
use clap::builder::styling::Style;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Default)]
pub(super) struct Renderer {
    input: Option<Input>,
    revision: u64,
    pending: Option<Route>,
    pub result: Option<Result<Canvas, String>>,
}

impl Renderer {
    pub(super) fn install(
        &mut self,
        canvas: Canvas,
        counts: crate::plugins::runtime::StatusCounts,
    ) {
        self.input = Some(Input {
            width: canvas.width,
            height: canvas.height,
            counts,
        });
        self.result = Some(Ok(canvas));
    }

    pub fn suspend(&mut self) {
        self.pending = None;
        self.revision += 1;
        self.result = None;
    }

    pub fn request(
        &mut self,
        route: Route,
        input: Input,
        submit: impl FnOnce(Route) -> Result<()>,
    ) {
        if self.input.replace(input) != Some(input) {
            self.revision += 1;
            self.result = None;
        }
        let route = Route {
            revision: self.revision,
            ..route
        };
        if input.width > 0
            && input.height > 0
            && self.pending.is_none()
            && self.result.is_none()
            && submit(route).is_ok()
        {
            self.pending = Some(route);
        }
    }

    pub fn finish(&mut self, route: Route, result: Result<Canvas, String>) {
        if self.pending == Some(route) {
            self.pending = None;
            if self.revision == route.revision {
                self.result = Some(result);
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Palette<'a> {
    pub theme: Theme,
    custom: Option<&'a crate::plugins::config::ViewStyle>,
}

impl<'a> Palette<'a> {
    pub fn new(theme: Theme, style: &'a crate::plugins::config::ViewStyle) -> Self {
        Self {
            theme,
            custom: theme.status_colors.then_some(style),
        }
    }

    fn resolve(self, group: Highlight) -> Style {
        if let Some(custom) = self.custom
            && let Some(value) = custom.highlights.get(group.name())
        {
            return *value;
        }
        style(group, self.theme)
    }
}

#[cfg(test)]
impl From<Theme> for Palette<'_> {
    fn from(theme: Theme) -> Self {
        Self {
            theme,
            custom: None,
        }
    }
}

fn style(highlight: Highlight, theme: Theme) -> Style {
    match highlight {
        Highlight::Normal => Style::new(),
        Highlight::Title => theme.active_label.bold(),
        Highlight::Accent => theme.on_surface(theme.prompt).bold(),
        Highlight::Comment => Style::new().dimmed(),
        Highlight::Visual => Style::new().invert(),
        Highlight::Success => status_style(Status::Done, theme),
        Highlight::Warning => status_style(Status::WaitingForYou, theme),
        Highlight::Error => status_style(Status::Failed, theme),
    }
}

// Each occupied cell points back to its whole grapheme. The padded editor
// row is one opaque span so selection escapes never affect column positions.
#[derive(Clone, Copy)]
struct Span<'a> {
    start: usize,
    end: usize,
    text: &'a str,
    highlight: Highlight,
}

// Only allocate cells for the viewport. A clipped glyph still erases the
// visible part of any earlier drawing underneath it.
fn draw_row<'a>(
    cells: &mut [Option<Span<'a>>],
    drawings: &'a [Drawing],
    row: usize,
    left: usize,
) -> usize {
    let right = left + cells.len();
    let mut used = 0;
    for drawing in drawings.iter().filter(|d| d.row == row) {
        let mut column = drawing.column - 1;
        for text in drawing.text.graphemes(true) {
            if column >= right {
                break;
            }
            let next = column + text.width();
            if next > left {
                let start = column.saturating_sub(left);
                let end = next.min(right) - left;
                cells[start..end].fill((column >= left && next <= right).then_some(Span {
                    start,
                    end,
                    text,
                    highlight: drawing.highlight,
                }));
                used = used.max(end);
            }
            column = next;
        }
    }
    used
}

fn paint(
    cells: &[Option<Span<'_>>],
    selection: Option<(Range<usize>, Highlight)>,
    palette: Palette<'_>,
) -> String {
    let mut line = String::new();
    let mut group = Highlight::Normal;
    let mut run = String::new();
    let mut x = 0;
    while x < cells.len() {
        let (text, mut highlight, end) = match cells[x] {
            Some(span)
                if span.start == x
                    && cells[x..span.end]
                        .iter()
                        .all(|cell| cell.is_some_and(|s| s.start == x)) =>
            {
                (span.text, span.highlight, span.end)
            }
            // A later span covered part of this glyph. Blank the rest.
            _ => (" ", Highlight::Normal, x + 1),
        };
        // A wide grapheme takes one style even if a region edge crosses it.
        if let Some((columns, active)) = &selection
            && x < columns.end
            && end > columns.start
        {
            highlight = *active;
        }
        if group != highlight {
            line.push_str(&layout::paint(&run, palette.resolve(group)));
            run.clear();
            group = highlight;
        }
        run.push_str(text);
        x = end;
    }
    line.push_str(&layout::paint(&run, palette.resolve(group)));
    line
}

pub(super) fn compose<'a>(
    canvas: &Canvas,
    (editor, cursor): Frame,
    palette: impl Into<Palette<'a>>,
) -> Frame {
    let palette = palette.into();
    let region = &canvas.buffer;
    let (top, left) = (region.row - 1, region.column - 1);
    let mut lines = Vec::with_capacity(canvas.height);
    let mut cells = vec![None; canvas.width];
    let blank = " ".repeat(region.width);
    for y in 0..canvas.height {
        let mut used = draw_row(&mut cells, &canvas.drawings, y + 1, 0);
        if (top..top + region.height).contains(&y) {
            let end = left + region.width;
            let text = editor.get(y - top).unwrap_or(&blank);
            cells[left..end].fill(Some(Span {
                start: left,
                end,
                text,
                highlight: Highlight::Normal,
            }));
            used = used.max(end);
        }
        lines.push(paint(&cells[..used], None, palette));
        cells[..used].fill(None);
    }
    (
        lines,
        cursor.map(|(row, column)| (top + row, left + column)),
    )
}

fn reveal(offset: usize, start: usize, size: usize, extent: usize) -> usize {
    // An oversized item leaves no room before its first cell.
    let room = extent.saturating_sub(size);
    offset.clamp(start.saturating_sub(room), start)
}

pub(super) fn compose_regions<'a>(
    layout: &Layout,
    scroll: &mut (usize, usize),
    palette: impl Into<Palette<'a>>,
) -> Frame {
    let palette = palette.into();
    if layout.width == 0 || layout.height == 0 {
        return (vec![], None);
    }
    let active = layout
        .regions
        .iter()
        .find(|r| Some(&r.id) == layout.selected.as_ref());
    let cursor = active.map(|item| {
        let (row, column) = (item.row - 1, item.column - 1);
        scroll.0 = reveal(scroll.0, row, item.height, layout.height);
        scroll.1 = reveal(scroll.1, column, item.width, layout.width);
        (row - scroll.0, column - scroll.1)
    });

    let (top, left) = *scroll;
    let mut lines = Vec::with_capacity(layout.height);
    let mut cells = vec![None; layout.width];
    for row in top + 1..=top + layout.height {
        let mut used = draw_row(&mut cells, &layout.drawings, row, left);
        let selection = active
            .filter(|item| (item.row..item.row + item.height).contains(&row))
            .map(|item| {
                let start = item.column - 1 - left;
                let end = (start + item.width).min(layout.width);
                used = used.max(end);
                (start..end, item.highlight)
            });
        lines.push(paint(&cells[..used], selection, palette));
        cells[..used].fill(None);
    }
    (lines, cursor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{
        Buffer, Caret,
        vim::{Key, View},
    };
    use crate::plugins::runtime::{StatusCounts, canvas::Region, regions::Item};
    use crate::ui::client::native::Viewport;

    fn text(row: usize, column: usize, value: &str) -> Drawing {
        Drawing {
            row,
            column,
            text: value.into(),
            highlight: Highlight::Normal,
        }
    }

    fn card(row: usize, column: usize, width: usize, height: usize) -> Item {
        Item {
            id: "card".into(),
            thread: None,
            row,
            column,
            width,
            height,
            highlight: Highlight::Visual,
        }
    }

    #[test]
    fn regions_scroll_just_enough_to_reveal_a_distant_card_including_blank_cells() {
        let board = Layout {
            private_selection: false,
            titles: vec![],
            action: None,
            width: 7,
            height: 3,
            selected: Some("card".into()),
            regions: vec![
                Item {
                    id: "other".into(),
                    ..card(1, 1, 6, 1)
                },
                card(65_534, 65_533, 3, 2),
            ],
            drawings: vec![
                text(1, 1, "hidden"),
                text(65_533, 65_529, "Heading"),
                text(65_534, 65_534, "界"),
            ],
        };
        let mut scroll = (0, 0);
        let (lines, cursor) = compose_regions(&board, &mut scroll, Theme::default());
        assert_eq!(scroll, (65_532, 65_528));
        assert_eq!(cursor, Some((1, 4)));
        assert_eq!(lines[0], "Heading");
        let visual = Style::new().invert();
        assert_eq!(lines[1], format!("    {}", layout::paint(" 界", visual)));
        assert_eq!(lines[2], format!("    {}", layout::paint("   ", visual)));
    }

    #[test]
    fn regions_anchor_oversized_cards_and_keep_visible_selections_stationary() {
        let mut board = Layout {
            private_selection: false,
            titles: vec![],
            action: None,
            width: 4,
            height: 2,
            selected: Some("card".into()),
            regions: vec![card(5, 6, 6, 3)],
            drawings: vec![],
        };
        let mut scroll = (0, 0);
        let theme = Theme::default();
        let (lines, cursor) = compose_regions(&board, &mut scroll, theme);
        assert_eq!(scroll, (4, 5));
        assert_eq!(cursor, Some((0, 0)));
        assert_eq!(lines, vec![layout::paint("    ", Style::new().invert()); 2]);

        board.regions[0] = card(6, 8, 1, 1);
        assert_eq!(compose_regions(&board, &mut scroll, theme).1, Some((1, 2)));
        assert_eq!(scroll, (4, 5));
        board.regions[0] = card(4, 3, 1, 1);
        assert_eq!(compose_regions(&board, &mut scroll, theme).1, Some((0, 0)));
        assert_eq!(scroll, (3, 2));
    }

    #[test]
    fn regions_keep_the_surrounding_drawing_style_when_highlighting_a_card() {
        let mut item = card(1, 2, 3, 1);
        item.highlight = Highlight::Title;
        let mut drawing = text(1, 1, "L界 R");
        drawing.highlight = Highlight::Comment;
        let board = Layout {
            private_selection: false,
            titles: vec![],
            action: None,
            width: 5,
            height: 1,
            selected: Some("card".into()),
            regions: vec![item],
            drawings: vec![drawing],
        };
        let theme = Theme {
            active_label: Style::new().underline(),
            ..Theme::default()
        };
        let (lines, _) = compose_regions(&board, &mut (0, 0), theme);
        let comment = Style::new().dimmed();
        assert_eq!(
            lines[0],
            [
                layout::paint("L", comment),
                layout::paint("界 ", theme.active_label.bold()),
                layout::paint("R", comment),
            ]
            .concat()
        );
    }

    #[test]
    fn regions_clip_wide_graphemes_at_both_edges_and_clear_overwritten_halves() {
        let board = Layout {
            private_selection: false,
            titles: vec![],
            action: None,
            width: 5,
            height: 2,
            selected: None,
            regions: vec![card(1, 2, 1, 1)],
            drawings: vec![
                text(1, 1, "abcdefg"),
                text(1, 1, "界e\u{301}👩‍💻界"),
                text(2, 2, "界a👩‍💻"),
                text(2, 2, "!"),
                text(2, 6, "?"),
            ],
        };
        let (lines, cursor) = compose_regions(&board, &mut (0, 1), Theme::default());
        assert_eq!(cursor, None);
        assert_eq!(lines, [" e\u{301}👩‍💻 ", "! a ?"]);
        assert!(lines.iter().all(|line| line.width() == 5));
    }

    #[test]
    fn canvas_replaces_whole_graphemes_and_offsets_the_native_cursor() {
        let canvas = Canvas {
            width: 10,
            height: 3,
            buffer: Region {
                row: 2,
                column: 3,
                width: 4,
                height: 2,
            },
            drawings: vec![
                text(1, 1, "界ab👩‍💻e\u{301}"),
                text(1, 2, "!"),
                text(1, 5, "?"),
                text(2, 1, "a界12界 zz"),
                text(3, 8, "end"),
            ],
        };
        let editor = (vec!["界x ".into(), "    ".into()], Some((0, 2)));
        let (lines, caret) = compose(&canvas, editor, Theme::default());
        assert_eq!(lines, [" !ab? e\u{301}", "a 界x   zz", "       end"]);
        assert_eq!(caret, Some((1, 4)));
        assert!(lines.iter().all(|l| l.width() <= 10));
    }

    #[test]
    fn canvas_preserves_theme_styles_selection_and_padded_columns() {
        let mut canvas = Canvas {
            width: 8,
            height: 2,
            buffer: Region {
                row: 2,
                column: 2,
                width: 4,
                height: 1,
            },
            drawings: vec![text(1, 1, "T"), text(2, 6, "end")],
        };
        canvas.drawings[0].highlight = Highlight::Title;
        let mut buffer = Buffer::new("界x");
        let mut view = View::new(&buffer, Caret::at(0, 0)).unwrap();
        view.input(&mut buffer, Key::Char('v')).unwrap();
        let editor = Viewport::default().content(&buffer, &view, 4, 1, true);
        let theme = Theme {
            active_label: Style::new().underline(),
            ..Theme::default()
        };
        let (lines, cursor) = compose(&canvas, editor, theme);
        assert_eq!(lines[0], layout::paint("T", theme.active_label.bold()));
        assert_eq!(
            lines[1],
            format!(" {}x end", layout::paint("界", Style::new().invert()))
        );
        assert_eq!(cursor, Some((1, 1)));
        assert_ne!(
            style(
                Highlight::Warning,
                Theme {
                    status_colors: true,
                    ..theme
                }
            ),
            style(Highlight::Warning, theme)
        );
    }

    #[test]
    fn canvas_one_cell_keeps_a_wide_editor_caret_visible() {
        let canvas = Canvas {
            width: 1,
            height: 1,
            buffer: Region {
                row: 1,
                column: 1,
                width: 1,
                height: 1,
            },
            drawings: vec![text(1, 1, "x")],
        };
        let buffer = Buffer::new("👩‍💻");
        let view = View::new(&buffer, Caret::at(0, 0)).unwrap();
        let editor = Viewport::default().content(&buffer, &view, 1, 1, true);
        let (lines, cursor) = compose(&canvas, editor, Theme::default());
        assert_eq!(lines, ["…"]);
        assert_eq!(cursor, Some((0, 0)));
    }

    fn submit(renderer: &mut Renderer, input: Input) -> Option<Route> {
        let mut sent = None;
        let route = Route {
            pane: 5,
            generation: 1,
            revision: 99,
        };
        renderer.request(route, input, |route| {
            sent = Some(route);
            Ok(())
        });
        sent
    }

    #[test]
    fn canvas_requests_coalesce_and_cache_only_current_results() {
        let mut renderer = Renderer::default();
        let mut input = Input::new(120, 10, StatusCounts::default());
        let first = submit(&mut renderer, input).unwrap();
        input.width = 50;
        assert!(submit(&mut renderer, input).is_none());
        input.height = 4;
        input.counts.working = 2;
        assert!(submit(&mut renderer, input).is_none());
        renderer.finish(first, Err("before resize".into()));
        assert!(renderer.result.is_none());
        let current = submit(&mut renderer, input).unwrap();
        assert_ne!(first, current);
        for stale in [
            first,
            Route { pane: 6, ..current },
            Route {
                generation: 2,
                ..current
            },
        ] {
            renderer.finish(stale, Err("stale".into()));
            assert!(renderer.result.is_none());
        }
        renderer.finish(current, Err("latest".into()));
        assert!(submit(&mut renderer, input).is_none());
        assert_eq!(
            renderer.result.as_ref().unwrap().as_ref().unwrap_err(),
            "latest"
        );
        input.counts.working += 1;
        renderer.request(current, input, |_| anyhow::bail!("queue full"));
        assert!(submit(&mut renderer, input).is_some());
    }
}
