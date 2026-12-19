//! Static decoration of the unused rows above a fresh prompt.
use super::layout;
use clap::builder::styling::{Ansi256Color, Color, Effects, RgbColor, Style};
use crossterm::terminal::WindowSize;
use unicode_width::UnicodeWidthChar;

#[derive(Debug, PartialEq)]
struct Stage {
    cols: usize,
    rows: usize,
    x: usize,
    y: usize,
}

impl Stage {
    fn fit(w: usize, h: usize) -> Option<Self> {
        if w < 30 || h < 11 {
            return None;
        }
        let rows = (h - 2).min((w - 4).min(60) * 21 / 60);
        let cols = (rows * 60).div_ceil(21);
        Some(Self {
            cols,
            rows,
            x: (w - cols) / 2,
            y: (h - rows) / 2,
        })
    }
}

fn cell_aspect(size: &WindowSize) -> f32 {
    if size.columns == 0 || size.rows == 0 || size.width < size.columns || size.height < size.rows {
        return 2.;
    }
    (size.height as f32 * size.columns as f32) / (size.width as f32 * size.rows as f32)
}

// The first 16 entries are user configurable, so only map the fixed cube
// and grayscale ramp to RGB.
fn fixed(index: u8) -> RgbColor {
    if index >= 232 {
        let v = 8 + (index - 232) * 10;
        return RgbColor(v, v, v);
    }
    let c = |n: u8| [0, 95, 135, 175, 215, 255][(n % 6) as usize];
    let i = index - 16;
    RgbColor(c(i / 36), c(i / 6), c(i))
}

fn nearest(RgbColor(r, g, b): RgbColor) -> u8 {
    let square = |a: u8, b| u32::from(a.abs_diff(b)).pow(2);
    (16..=255)
        .min_by_key(|&i| {
            let RgbColor(x, y, z) = fixed(i);
            square(r, x) + square(g, y) + square(b, z)
        })
        .unwrap()
}

#[derive(Clone, Copy)]
enum Palette {
    Off,
    Dim,
    Blend {
        fg: RgbColor,
        bg: RgbColor,
        indexed_bg: Option<u8>,
    },
}

impl Palette {
    fn detect(window: Style) -> Self {
        if std::env::var_os("NO_COLOR").is_some()
            || std::env::var("TERM").as_deref() == Ok("dumb")
            || ('⠁'..='⣿').any(|c| c.width() != Some(1))
        {
            return Self::Off;
        }
        let colors = crossterm::style::available_color_count();
        if colors < 256 {
            return Self::Dim;
        }
        let defaults = std::env::var("COLORFGBG").unwrap_or_default();
        let rgb = |color: Option<Color>, default: &str| match color {
            Some(Color::Rgb(rgb)) => Some(rgb),
            Some(Color::Ansi256(Ansi256Color(i @ 16..))) => Some(fixed(i)),
            None => default.parse::<u8>().ok().filter(|&i| i >= 16).map(fixed),
            _ => None,
        };
        let (first, rest) = defaults.split_once(';').unwrap_or_default();
        let (Some(mut fg), Some(mut bg)) = (
            rgb(window.get_fg_color(), first),
            rgb(
                window.get_bg_color(),
                rest.rsplit(';').next().unwrap_or_default(),
            ),
        ) else {
            return Self::Dim;
        };
        if window.get_effects().contains(Effects::INVERT) {
            std::mem::swap(&mut fg, &mut bg);
        }
        Self::Blend {
            fg,
            bg,
            indexed_bg: (colors == 256).then(|| nearest(bg)),
        }
    }

    fn style(self, shade: f32) -> Style {
        let dim = Style::new().dimmed();
        let Self::Blend { fg, bg, indexed_bg } = self else {
            return dim;
        };
        let mix = |f: u8, b: u8| ((18. * f as f32 * shade + 82. * b as f32) / 100.) as u8;
        let ink = RgbColor(mix(fg.0, bg.0), mix(fg.1, bg.1), mix(fg.2, bg.2));
        if let Some(background) = indexed_bg {
            let i = nearest(ink);
            if i == background {
                dim
            } else {
                Ansi256Color(i).on_default()
            }
        } else if ink == bg {
            dim
        } else {
            ink.on_default()
        }
    }
}

// Bilinear interpolation of the baked field gives the signed distance and
// its gradient at a dot center. Light the narrow bevel from the top left.
fn shade(x: f32, y: f32) -> Option<f32> {
    const FIELD: &[u8; 289 * 225] = include_bytes!(concat!(env!("OUT_DIR"), "/parallax.sdf"));
    if !(0.0..288.0).contains(&x) || !(0.0..224.0).contains(&y) {
        return None;
    }
    let i = y as usize * 289 + x as usize;
    let [a, b, c, d] = [i, i + 1, i + 289, i + 290].map(|idx| f32::from(FIELD[idx]));
    let lerp = |a, b, t| a + (b - a) * t;
    let (u, v) = (x.fract(), y.fract());
    let top = lerp(a, b, u);
    let bottom = lerp(c, d, u);
    let distance = lerp(top, bottom, v) - 128.;
    if distance <= 0. {
        return None;
    }
    let (dx, dy) = (lerp(b - a, d - c, v), bottom - top);
    // The field stores 126 intensity steps across four samples of bevel.
    let light = ((dx + dy) / (31.5 * std::f32::consts::SQRT_2)).clamp(-1., 1.);
    Some(1. - 0.08 * (1. - light) * (1. - distance / 126.))
}

fn raster(stage: &Stage, aspect: f32, palette: Palette) -> Vec<String> {
    // Field coordinates are in half SVG units. Scale uniformly in pixels,
    // using the centers of the 2 × 4 dots in each terminal cell.
    let scale = (288. / stage.cols as f32).max(224. / (stage.rows as f32 * aspect));
    let mut rows = Vec::with_capacity(stage.rows);
    for row in 0..stage.rows {
        let mut line = String::new();
        let mut run = String::new();
        let mut style = Style::new();
        for col in 0..stage.cols {
            let mut mask = 0u32;
            let mut ink = 0.;
            for (j, bits) in [[1, 8], [2, 16], [4, 32], [64, 128]]
                .into_iter()
                .enumerate()
            {
                let y = (row * 4 + j) as f32 + 0.5 - (2 * stage.rows) as f32;
                for (i, bit) in bits.into_iter().enumerate() {
                    let x = (col * 2 + i) as f32 + 0.5 - stage.cols as f32;
                    if let Some(value) =
                        shade(144. + x * scale / 2., 112. + y * scale * aspect / 4.)
                    {
                        mask |= bit;
                        ink += value;
                    }
                }
            }
            let (glyph, next) = if mask == 0 {
                (' ', Style::new())
            } else {
                (
                    char::from_u32(0x2800 + mask).unwrap(),
                    palette.style(ink / mask.count_ones() as f32),
                )
            };
            if style != next {
                line.push_str(&layout::paint(&run, style));
                run.clear();
                style = next;
            }
            run.push(glyph);
        }
        line.push_str(&layout::paint(run.trim_end(), style));
        rows.push(line);
    }
    rows
}

/// One cache per pane, separate from the conversation and wrapped history.
pub(super) struct Parallax {
    palette: Palette,
    aspect: f32,
    cached: Vec<String>,
}

impl Parallax {
    pub fn new(window: Style) -> Self {
        Self {
            palette: Palette::detect(window),
            aspect: 2.,
            cached: Vec::new(),
        }
    }

    pub fn set_window(&mut self, size: Option<&WindowSize>) {
        let aspect = size.map_or(2., cell_aspect);
        if aspect != self.aspect {
            self.aspect = aspect;
            self.cached.clear();
        }
    }

    pub fn paint(&mut self, padding: &mut [String], width: usize) {
        if matches!(self.palette, Palette::Off) {
            return;
        }
        let Some(stage) = Stage::fit(width, padding.len()) else {
            return;
        };
        // The row count determines the column count. Offsets can change
        // independently when a split moves or the footer grows.
        if self.cached.len() != stage.rows {
            self.cached = raster(&stage, self.aspect, self.palette);
        }
        let indent = " ".repeat(stage.x);
        for (line, row) in padding[stage.y..].iter_mut().zip(&self.cached) {
            if !row.is_empty() {
                debug_assert!(line.is_empty());
                line.push_str(&indent);
                line.push_str(row);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_fits_both_dimensions_and_centers_with_room_to_spare() {
        for (w, h) in [(0, 0), (0, 30), (80, 0), (29, 11), (30, 10)] {
            assert_eq!(Stage::fit(w, h), None);
        }
        for (w, h, cols, rows, x, y) in [
            (96, 30, 60, 21, 18, 4),
            (76, 13, 32, 11, 22, 1),
            (30, 11, 26, 9, 2, 1),
            (47, 21, 43, 15, 2, 3),
            (77, 14, 35, 12, 21, 1),
        ] {
            assert_eq!(Stage::fit(w, h), Some(Stage { cols, rows, x, y }));
        }
    }

    #[test]
    fn idle_frames_are_identical_and_pixel_metrics_change_the_silhouette() {
        let mut mark = Parallax::new(Style::new());
        mark.palette = Palette::Dim;
        let mut draw = |size: Option<&WindowSize>| {
            mark.set_window(size);
            let mut rows = vec![String::new(); 13];
            mark.paint(&mut rows, 76);
            rows
        };
        let first = draw(None);
        assert_eq!(draw(None), first);
        assert!(first[0].is_empty() && first[12].is_empty());
        assert!(first[6].contains("⢸⣿⣿⣿⣿⡇"));
        let window = |height| WindowSize {
            columns: 80,
            rows: 24,
            width: 800,
            height,
        };
        assert_eq!(draw(Some(&window(0))), first);
        assert_eq!(draw(Some(&window(480))), first);
        let square = draw(Some(&window(240)));
        assert!(square[6].contains(&layout::muted("⣿⣿")), "{square:?}");
        assert_eq!(draw(None), first);
    }

    #[test]
    fn palette_preserves_channels_and_falls_back_when_the_blend_disappears() {
        let color = Palette::Blend {
            fg: RgbColor(255, 0, 90),
            bg: RgbColor(0, 255, 25),
            indexed_bg: None,
        };
        assert_eq!(color.style(1.), RgbColor(45, 209, 36).on_default());
        let lost = Palette::Blend {
            fg: RgbColor(105, 105, 105),
            bg: RgbColor(98, 98, 98),
            indexed_bg: Some(241),
        };
        assert_eq!(lost.style(1.), Style::new().dimmed());
        assert_eq!(nearest(RgbColor(60, 60, 60)), 237);
        assert_eq!(nearest(RgbColor(173, 96, 2)), 130);
    }
}
