//! Background drawing has its own revision so rendering cannot consume a
//! command reply or interrupt typing. Each renderer belongs to one open view.
use super::{Frame, Theme, layout};
use crate::{
    model::lifecycle::Status,
    plugins::runtime::{
        Route,
        canvas::{Canvas, Highlight, Input},
    },
    ui::dashboard::status_style,
};
use anyhow::Result;
use clap::builder::styling::Style;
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

fn paint(cells: &[Option<Span<'_>>], theme: Theme) -> String {
    let mut line = String::new();
    let mut group = Highlight::Normal;
    let mut run = String::new();
    let mut x = 0;
    while x < cells.len() {
        let (text, highlight, end) = match cells[x] {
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
        if group != highlight {
            line.push_str(&layout::paint(&run, style(group, theme)));
            run.clear();
            group = highlight;
        }
        run.push_str(text);
        x = end;
    }
    line.push_str(&layout::paint(&run, style(group, theme)));
    line
}

pub(super) fn compose(canvas: &Canvas, (editor, cursor): Frame, theme: Theme) -> Frame {
    let region = &canvas.buffer;
    let (top, left) = (region.row - 1, region.column - 1);
    let mut lines = Vec::with_capacity(canvas.height);
    let mut cells = vec![None; canvas.width];
    let blank = " ".repeat(region.width);
    for y in 0..canvas.height {
        let mut used = 0;
        for drawing in canvas.drawings.iter().filter(|d| d.row == y + 1) {
            let mut start = drawing.column - 1;
            for text in drawing.text.graphemes(true) {
                let end = start + text.width();
                if end > canvas.width {
                    break;
                }
                cells[start..end].fill(Some(Span {
                    start,
                    end,
                    text,
                    highlight: drawing.highlight,
                }));
                start = end;
            }
            used = used.max(start);
        }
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
        lines.push(paint(&cells[..used], theme));
        cells[..used].fill(None);
    }
    (
        lines,
        cursor.map(|(row, column)| (top + row, left + column)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{
        Buffer, Caret,
        vim::{Key, View},
    };
    use crate::plugins::runtime::{
        StatusCounts,
        canvas::{Drawing, Region},
    };
    use crate::ui::client::native::Viewport;

    fn text(row: usize, column: usize, value: &str) -> Drawing {
        Drawing {
            row,
            column,
            text: value.into(),
            highlight: Highlight::Normal,
        }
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
