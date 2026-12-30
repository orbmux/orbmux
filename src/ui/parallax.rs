//! Parallax and Orbit occupy only unused rows above a fresh prompt.
mod orbit;
use clap::builder::styling::{Ansi256Color, Color, Effects, RgbColor, Style};
use crossterm::terminal::WindowSize;
use std::fmt::Write;
use std::time::{Duration, Instant};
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
    // The nearest fixed color is either the closest point in the RGB
    // cube (independent channel midpoints) or the gray nearest the mean.
    // Prefer the smaller index on ties, as in a full palette search.
    let level = |v| match v {
        0..=47 => 0,
        48..=115 => 1,
        116..=155 => 2,
        156..=195 => 3,
        196..=235 => 4,
        _ => 5,
    };
    let cube = 16 + 36 * level(r) + 6 * level(g) + level(b);
    let sum = u16::from(r) + u16::from(g) + u16::from(b);
    let gray = 232 + ((sum.saturating_sub(3 * 8) + 14) / 30).min(23) as u8;
    let square = |a: u8, b| u32::from(a.abs_diff(b)).pow(2);
    let distance = |i| {
        let RgbColor(x, y, z) = fixed(i);
        square(r, x) + square(g, y) + square(b, z)
    };
    if distance(gray) < distance(cube) {
        gray
    } else {
        cube
    }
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
    fn detect(window: Style) -> (Self, Self) {
        if std::env::var_os("NO_COLOR").is_some()
            || std::env::var("TERM").as_deref() == Ok("dumb")
            || ('⠁'..='⣿').any(|c| c.width() != Some(1))
        {
            return (Self::Off, Self::Off);
        }
        let colors = crossterm::style::available_color_count();
        if colors < 256 {
            return (Self::Dim, Self::Dim);
        }
        let defaults = std::env::var("COLORFGBG").unwrap_or_default();
        let rgb = |color: Option<Color>, default: &str| match color {
            Some(Color::Rgb(rgb)) => Some(rgb),
            Some(Color::Ansi256(Ansi256Color(i @ 16..))) => Some(fixed(i)),
            None => default.parse::<u8>().ok().filter(|&i| i >= 16).map(fixed),
            _ => None,
        };
        let (first, rest) = defaults.split_once(';').unwrap_or_default();
        let fg = rgb(window.get_fg_color(), first);
        let bg = rgb(
            window.get_bg_color(),
            rest.rsplit(';').next().unwrap_or_default(),
        );
        // Keep the original dim mark on unknown backgrounds. Standalone
        // terminals can still show Orbit using the dark preview colors.
        let known = fg.is_some() && bg.is_some();
        let mut fg = fg.unwrap_or(RgbColor(224, 224, 224));
        let mut bg = bg.unwrap_or(RgbColor(24, 24, 24));
        if window.get_effects().contains(Effects::INVERT) {
            std::mem::swap(&mut fg, &mut bg);
        }
        let orbit = Self::Blend {
            fg,
            bg,
            indexed_bg: (colors == 256).then(|| nearest(bg)),
        };
        (if known { orbit } else { Self::Dim }, orbit)
    }

    fn style(self, shade: f32) -> Style {
        let Self::Blend { fg, bg, indexed_bg } = self else {
            return Style::new().dimmed();
        };
        let mix = |f: u8, b: u8| ((18. * f as f32 * shade + 82. * b as f32) / 100.) as u8;
        let ink = RgbColor(mix(fg.0, bg.0), mix(fg.1, bg.1), mix(fg.2, bg.2));
        let style = self.ink(ink);
        let background = indexed_bg.map_or(Color::Rgb(bg), |i| Color::Ansi256(Ansi256Color(i)));
        if style.get_fg_color() == Some(background) {
            Style::new().dimmed()
        } else {
            style
        }
    }

    fn ink(self, ink: RgbColor) -> Style {
        match self {
            Self::Blend {
                indexed_bg: Some(_),
                ..
            } => Ansi256Color(nearest(ink)).on_default(),
            Self::Blend { .. } => ink.on_default(),
            _ => Style::new().dimmed(),
        }
    }
}

type Field = [u8; 289 * 225];

// Bilinear interpolation gives the signed distance and its gradient at a dot center.
fn sample(field: &Field, x: f32, y: f32) -> (f32, f32, f32) {
    if !(0.0..288.0).contains(&x) || !(0.0..224.0).contains(&y) {
        return (-126., 0., 0.);
    }
    let i = y as usize * 289 + x as usize;
    let [a, b, c, d] = [i, i + 1, i + 289, i + 290].map(|idx| f32::from(field[idx]));
    let lerp = |a, b, t| a + (b - a) * t;
    let (u, v) = (x.fract(), y.fract());
    let top = lerp(a, b, u);
    let bottom = lerp(c, d, u);
    (
        lerp(top, bottom, v) - 128.,
        lerp(b - a, d - c, v),
        bottom - top,
    )
}

fn shade(x: f32, y: f32) -> Option<f32> {
    const FIELD: &Field = include_bytes!(concat!(env!("OUT_DIR"), "/parallax.sdf"));
    let (distance, dx, dy) = sample(FIELD, x, y);
    if distance <= 0. {
        return None;
    }
    // The field stores 126 intensity steps across four samples of bevel.
    let light = ((dx + dy) / (31.5 * std::f32::consts::SQRT_2)).clamp(-1., 1.);
    Some(1. - 0.08 * (1. - light) * (1. - distance / 126.))
}

fn raster(stage: &Stage, aspect: f32, palette: Palette, frame: Option<usize>) -> Vec<String> {
    let scene = frame.map(|frame| orbit::Scene::new(frame, palette));
    // Field coordinates are in half SVG units. Scale uniformly in pixels,
    // using the centers of the 2 × 4 dots in each terminal cell.
    let scale = (288. / stage.cols as f32).max(224. / (stage.rows as f32 * aspect));
    let mut rows = Vec::with_capacity(stage.rows);
    for row in 0..stage.rows {
        let mut line = String::new();
        let mut style = Style::new();
        for col in 0..stage.cols {
            let mut mask = 0u32;
            let mut ink = [0.; 3];
            for (j, bits) in [[1, 8], [2, 16], [4, 32], [64, 128]]
                .into_iter()
                .enumerate()
            {
                let y = (row * 4 + j) as f32 + 0.5 - (2 * stage.rows) as f32;
                for (i, bit) in bits.into_iter().enumerate() {
                    let x = (col * 2 + i) as f32 + 0.5 - stage.cols as f32;
                    let (x, y) = (x * scale / 4., y * scale * aspect / 8.);
                    let dot = match &scene {
                        None => shade(144. + 2. * x, 112. + 2. * y).map(|s| [s; 3]),
                        Some(scene) => scene.dot(x, y),
                    };
                    if let Some(color) = dot {
                        mask |= bit;
                        for i in 0..3 {
                            ink[i] += color[i];
                        }
                    }
                }
            }
            let (glyph, next) = if mask == 0 {
                (' ', Style::new())
            } else {
                let avg = ink.map(|v| v / mask.count_ones() as f32);
                let style = if scene.is_some() {
                    let [r, g, b] = avg.map(|v| v.round() as u8);
                    palette.ink(RgbColor(r, g, b))
                } else {
                    palette.style(avg[0])
                };
                (char::from_u32(0x2800 + mask).unwrap(), style)
            };
            if style != next {
                // A foreground directly replaces the previous foreground.
                // Reset before gaps or a change in intensity.
                if style.get_fg_color().is_none() || next.get_fg_color().is_none() {
                    write!(line, "{style:#}").unwrap();
                }
                write!(line, "{next}").unwrap();
                style = next;
            }
            line.push(glyph);
        }
        line.truncate(line.trim_end().len());
        write!(line, "{style:#}").unwrap();
        rows.push(line);
    }
    rows
}

/// One cache per pane, separate from the conversation and wrapped history.
pub(super) struct Parallax {
    palette: Palette,
    motion_palette: Palette,
    aspect: f32,
    cached: Vec<String>,
    focused: Option<Instant>,
    started: Option<Instant>,
    next: Option<Instant>,
    frames: Vec<Vec<String>>,
}

impl Parallax {
    pub fn new(window: Style) -> Self {
        let (palette, motion_palette) = Palette::detect(window);
        Self {
            palette,
            motion_palette,
            aspect: 2.,
            cached: Vec::new(),
            focused: None,
            started: None,
            next: None,
            frames: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.started = None;
        self.next = None;
        self.frames.clear();
    }

    pub fn begin_frame(&mut self, size: Option<&WindowSize>, focused: Option<Instant>) {
        // Only a successful paint arms the next deadline. If a different
        // view owned the last frame, start a fresh wait on returning.
        if self.next.take().is_none() || focused.is_none() {
            self.reset();
        }
        self.focused = focused;
        let aspect = size.map_or(2., cell_aspect);
        if aspect != self.aspect {
            self.aspect = aspect;
            self.cached.clear();
        }
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.next
    }

    fn animation_frame(&mut self) -> Option<usize> {
        let now = self.focused?;
        let start = *self.started.get_or_insert(now + Duration::from_secs(10));
        let Some(elapsed) = now.checked_duration_since(start) else {
            self.next = Some(start);
            return None;
        };
        // Late redraws skip missed frames so input never has to wait for them.
        let micros = elapsed.as_micros() as u64;
        self.next = Some(now + Duration::from_micros(orbit::STEP - micros % orbit::STEP));
        let tick = (micros / orbit::STEP) as usize;
        Some(if tick < orbit::INTRO {
            tick
        } else {
            orbit::INTRO + (tick - orbit::INTRO) % orbit::CYCLE
        })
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
            self.cached = raster(&stage, self.aspect, self.palette, None);
            self.frames.clear();
        }
        let rows = if let Some(frame) = self.animation_frame() {
            self.frames
                .resize_with(orbit::INTRO + orbit::CYCLE, Vec::new);
            if self.frames[frame].is_empty() {
                self.frames[frame] = raster(&stage, self.aspect, self.motion_palette, Some(frame));
            }
            &self.frames[frame]
        } else {
            &self.cached
        };
        let indent = " ".repeat(stage.x);
        for (line, row) in padding[stage.y..].iter_mut().zip(rows) {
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
    use crate::ui::layout;

    #[test]
    fn orbit_preserves_the_silhouette_and_resets_the_foreground_at_gaps() {
        let stage = Stage::fit(96, 30).unwrap();
        let dark = RgbColor(24, 24, 24);
        let light = RgbColor(224, 224, 224);
        let draw = |fg, bg, indexed_bg| {
            raster(&stage, 2., Palette::Blend { fg, bg, indexed_bg }, Some(40))
        };
        let night = draw(light, dark, None);
        let day = draw(dark, light, None);
        let indexed = draw(light, dark, Some(nearest(dark)));
        let dots = |lines: &[String]| {
            lines
                .iter()
                .flat_map(|s| s.chars().filter(|c| ('⠁'..='⣿').contains(c)))
                .collect::<String>()
        };
        assert_ne!(night, day);
        assert_eq!(dots(&night), dots(&day));
        assert_eq!(dots(&night), dots(&indexed));
        for (lines, prefix) in [(&night, "38;2;"), (&day, "38;2;"), (&indexed, "38;5;")] {
            let text = lines.join("\n");
            assert!(text.contains(prefix));
            assert!(!text.contains("\x1b[48;"));
            for run in text.split_whitespace() {
                assert!(run.ends_with("\x1b[0m"), "{run:?}");
                assert_eq!(run.matches("\x1b[0m").count(), 1);
            }
        }
    }

    #[test]
    fn indexed_color_matches_the_nearest_palette_entry_at_boundaries() {
        let channels = [
            0, 8, 13, 47, 48, 95, 115, 116, 155, 156, 195, 196, 235, 236, 255,
        ];
        for r in channels {
            for g in channels {
                for b in channels {
                    let expected = (16..=255)
                        .min_by_key(|&i| {
                            let RgbColor(x, y, z) = fixed(i);
                            let square = |a: u8, b| u32::from(a.abs_diff(b)).pow(2);
                            square(r, x) + square(g, y) + square(b, z)
                        })
                        .unwrap();
                    assert_eq!(nearest(RgbColor(r, g, b)), expected);
                }
            }
        }
    }

    #[test]
    fn orbit_waits_for_continuous_focus_then_loops_without_replaying_the_intro() {
        let start = Instant::now();
        let mut mark = Parallax::new(Style::new());
        mark.palette = Palette::Dim;
        let mut draw = |ms, active: bool, visible| {
            let now = start + Duration::from_millis(ms);
            mark.begin_frame(None, active.then_some(now));
            let mut rows = vec![String::new(); if visible { 13 } else { 10 }];
            mark.paint(&mut rows, 76);
            (rows, mark.deadline().map(|t| t - start))
        };
        let idle = draw(0, true, true);
        assert_eq!(idle.1, Some(Duration::from_secs(10)));
        assert_eq!(draw(9_999, true, true), idle);
        let orbit = draw(12_125, true, true);
        assert_ne!(orbit.0, idle.0);
        assert_eq!(orbit.1, Some(Duration::from_micros(12_187_500)));
        assert_ne!(draw(13_000, true, true).0, orbit.0);
        assert_eq!(draw(22_125, true, true).0, orbit.0);
        assert_eq!(draw(22_200, false, true), (idle.0.clone(), None));
        assert_eq!(draw(30_000, true, true).0, idle.0);
        assert_eq!(draw(39_999, true, false).1, None);
        assert_eq!(draw(41_000, true, true).1, Some(Duration::from_secs(51)));
    }

    #[test]
    fn orbit_stops_when_paint_is_skipped_or_the_palette_is_disabled() {
        let start = Instant::now();
        let mut mark = Parallax::new(Style::new());
        mark.palette = Palette::Dim;
        let blank = || vec![String::new(); 13];
        mark.begin_frame(None, Some(start));
        mark.paint(&mut blank(), 76);
        mark.begin_frame(None, Some(start + Duration::from_secs(9)));
        assert_eq!(mark.deadline(), None);
        let later = start + Duration::from_secs(14);
        mark.begin_frame(None, Some(later));
        mark.paint(&mut blank(), 76);
        assert_eq!(mark.deadline(), Some(later + Duration::from_secs(10)));
        mark.reset();
        mark.begin_frame(None, Some(later + Duration::from_secs(3)));
        mark.paint(&mut blank(), 76);
        assert_eq!(mark.deadline(), Some(later + Duration::from_secs(13)));
        mark.palette = Palette::Off;
        mark.begin_frame(None, Some(later + Duration::from_secs(14)));
        let mut hidden = blank();
        mark.paint(&mut hidden, 76);
        assert_eq!(mark.deadline(), None);
        assert!(hidden.iter().all(String::is_empty));
    }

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
            mark.begin_frame(size, None);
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
