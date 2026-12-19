//! Bake the signed distance to the Parallax contours into the client. Only the
//! two source units nearest an edge need distance information for the bevel.
use std::{env, fs, path::PathBuf};

type Point = [f32; 2];
const WIDTH: usize = 2 * (152 - 8) + 1;
const HEIGHT: usize = 2 * (136 - 24) + 1;
const BEVEL: f32 = 4.; // two SVG units in the half-unit grid

// The artwork uses only absolute moves, lines, cubic curves and closes. Fail
// at build time if a new export changes that format.
fn contours(mut path: &str, mut edge: impl FnMut(Point, Point)) {
    let mut start = [0.; 2];
    let mut from = start;
    while !path.is_empty() {
        let (command, tail) = path.split_at(1);
        let end = tail
            .find(|c: char| c.is_ascii_alphabetic())
            .unwrap_or(tail.len());
        path = &tail[end..];
        let mut values = tail[..end]
            .split_whitespace()
            .map(|n| n.parse::<f32>().unwrap());
        let mut point = || {
            [
                (values.next().unwrap() - 8.) * 2.,
                (values.next().unwrap() - 24.) * 2.,
            ]
        };
        match command {
            "M" => {
                start = point();
                from = start;
            }
            "L" | "Z" => {
                let to = if command == "Z" { start } else { point() };
                edge(from, to);
                from = to;
            }
            "C" => {
                let (a, b, c, d) = (from, point(), point(), point());
                for step in 1..=64 {
                    let t = step as f32 / 64.;
                    let u = 1. - t;
                    let to = std::array::from_fn(|i| {
                        u * u * u * a[i] + 3. * u * t * (u * b[i] + t * c[i]) + t * t * t * d[i]
                    });
                    edge(from, to);
                    from = to;
                }
            }
            _ => panic!("unsupported logo.svg command {command}"),
        }
        assert!(values.next().is_none(), "unexpected logo.svg coordinates");
    }
}

pub fn generate() {
    let paths = include_str!("../assets/logo.svg")
        .split("<path d=\"")
        .skip(1);
    let mut edges = Vec::new();
    assert_eq!(paths.clone().count(), 3);
    for (i, path) in paths.enumerate() {
        contours(path.split_once('"').unwrap().0, |a, b| {
            if a != b {
                edges.push((1u8 << i, a, b));
            }
        });
    }

    // Sample (8,24)..(152,136) at half-unit intervals. Toggle one bit per
    // path at each crossing so cutouts use even-odd fill within each path.
    let mut field = Vec::with_capacity(WIDTH * HEIGHT);
    for row in 0..HEIGHT {
        let y = row as f32;
        let mut crossings = [0u8; WIDTH];
        let mut squared = [BEVEL * BEVEL; WIDTH];
        for &(bit, [ax, ay], [bx, by]) in &edges {
            if y < ay.min(by) - BEVEL || y > ay.max(by) + BEVEL {
                continue;
            }
            let (dx, dy) = (bx - ax, by - ay);
            if (ay > y) != (by > y) {
                let x = ax + dx * (y - ay) / dy;
                crossings[x.ceil() as usize] ^= bit;
            }
            // Project nearby samples onto the segment. Farther samples
            // keep their saturated distance and need only the fill test.
            let left = (ax.min(bx) - BEVEL) as usize;
            let right = (ax.max(bx) + BEVEL) as usize;
            for (col, distance) in squared.iter_mut().enumerate().take(right + 1).skip(left) {
                let (x, y) = (col as f32 - ax, y - ay);
                let t = ((x * dx + y * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
                let (x, y) = (x - dx * t, y - dy * t);
                *distance = distance.min(x * x + y * y);
            }
        }
        let mut inside = 0;
        for (toggle, d) in crossings.into_iter().zip(squared) {
            inside ^= toggle;
            let sign = if inside == 0 { -1. } else { 1. };
            field.push((128. + sign * 126. * d.sqrt() / BEVEL).round() as u8);
        }
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("parallax.sdf"), field).unwrap();
}
