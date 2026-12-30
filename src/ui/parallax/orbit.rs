//! Orthographic projection of the Orbit terminal preview, in logo SVG units.
use super::{Field, Palette, sample};
use clap::builder::styling::RgbColor;
use std::f32::consts::TAU;

pub(super) const STEP: u64 = 62_500; // microseconds, 16 fps
pub(super) const INTRO: usize = 27;
pub(super) const CYCLE: usize = 160; // two moon orbits, one lighting cycle
const RADIUS: f32 = 69.;

type Vector = [f32; 3];

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Clone, Copy)]
enum Surface {
    Shell,
    Belt,
    Planet,
    Ring,
    Moon,
}

struct Hit {
    depth: f32,
    normal: Vector,
    surface: Surface,
}

impl Hit {
    fn sphere(&mut self, dx: f32, dy: f32, z: f32, radius: f32, surface: Surface) {
        let squared = radius * radius - dx * dx - dy * dy;
        if squared > 0. {
            let dz = squared.sqrt();
            if z + dz > self.depth {
                self.depth = z + dz;
                self.normal = [dx / radius, dy / radius, dz / radius];
                self.surface = surface;
            }
        }
    }

    // Front face of a rounded extrusion. The two SVG layers retract at
    // different depths as the center dot lifts off the mark.
    fn layer(
        &mut self,
        field: &Field,
        xy: [f32; 2],
        scale: f32,
        inset: f32,
        (z, half, bevel): (f32, f32, f32),
        surface: Surface,
    ) {
        let (distance, dx, dy) = sample(field, 144. + xy[0] * 2., 112. + xy[1] * 2.);
        let inside = distance * (10. / 126.) * scale - inset;
        if inside <= 0. || half <= 0. {
            return;
        }
        let edge = (1. - inside / bevel).max(0.);
        let nz = (1. - edge * edge).sqrt();
        let depth = z + half - bevel * (1. - nz);
        if depth > self.depth {
            let slope = -edge / (dx * dx + dy * dy).sqrt().max(0.001);
            self.depth = depth;
            self.normal = [dx * slope, dy * slope, nz];
            self.surface = surface;
        }
    }
}

pub(super) struct Scene {
    unfold: f32,
    power: f32,
    planet: f32,
    moon: Vector,
    radius: f32,
    sin: f32,
    cos: f32,
    tilt: f32,
    depth: f32,
    light: Vector,
    paper: bool,
    bg: Vector,
    idle: Vector,
}

impl Scene {
    pub(super) fn new(frame: usize, palette: Palette) -> Self {
        let t = frame as f32 * STEP as f32 / 1_000_000.;
        let unfold = ease(t / 1.683);
        let lift = ease((t - 0.053) / 1.439);
        // Integrate a short acceleration into a steady five-second orbit.
        // The prototype slowed to a halt here to collapse back into the logo.
        let ramp = (t - 0.825).clamp(0., 0.85);
        let theta = TAU / 5. * (ramp * ramp / 1.7 + (t - 1.675).max(0.));
        let (sy, cx) = theta.sin_cos();
        let wave = (1. - cx) * 0.5;
        let (sin, cos) = (-0.401 + 0.73 * wave).sin_cos();
        let tilt = 0.345 + 0.255 * wave;
        let depth = (1. - tilt * tilt).sqrt();
        let u = RADIUS * lift * cx;
        let v = RADIUS * lift * tilt * sy;
        let z = 4. + (RADIUS * depth * sy - 4.) * lift + 45. * (lift * TAU * 0.5).sin();
        let roll = -1.325 * (theta * 0.5).cos();
        let (fg, bg) = match palette {
            Palette::Blend { fg, bg, .. } => (fg, bg),
            _ => (RgbColor(224, 224, 224), RgbColor(24, 24, 24)),
        };
        let paper = 3 * bg.0 as u16 + 6 * bg.1 as u16 + bg.2 as u16 > 1275;
        let bg = [bg.0 as f32, bg.1 as f32, bg.2 as f32];
        let fg = [fg.0 as f32, fg.1 as f32, fg.2 as f32];
        Self {
            unfold,
            power: ease(t / 0.957),
            planet: 40.5 * ease((t - 0.363) / 1.089),
            moon: [cos * u - sin * v, sin * u + cos * v, z],
            radius: 12.16 - 5.8 * lift,
            sin,
            cos,
            tilt,
            depth,
            light: [0.9 * roll.sin(), -0.39, -0.9 * roll.cos()],
            paper,
            bg,
            idle: std::array::from_fn(|i| fg[i] * 0.18 + bg[i] * 0.82),
        }
    }

    pub(super) fn dot(&self, x: f32, y: f32) -> Option<Vector> {
        let p = self.unfold;
        let scale = 1. + 0.07 * p;
        let (x, y) = (x * scale, y * scale);
        let u = self.cos * x + self.sin * y;
        let v = -self.sin * x + self.cos * y;
        let mut hit = Hit {
            depth: f32::NEG_INFINITY,
            normal: [0.; 3],
            surface: Surface::Planet,
        };
        let [mx, my, mz] = self.moon;
        hit.sphere(x - mx, y - my, mz, self.radius, Surface::Moon);
        hit.sphere(x, y, 0., self.planet, Surface::Planet);
        if p < 1. {
            const SHELL: &Field = include_bytes!(concat!(env!("OUT_DIR"), "/shell.sdf"));
            const BELT: &Field = include_bytes!(concat!(env!("OUT_DIR"), "/belt.sdf"));
            let k = 1. - 0.5 * p;
            hit.layer(
                SHELL,
                [x / k, y / k],
                k,
                0.,
                (-5.25, 7.2 * k, 3.3 * k),
                Surface::Shell,
            );
            let k = 1. - 0.38 * p;
            let b = v / k;
            hit.layer(
                BELT,
                [0.9205 * u + 0.3907 * b, -0.3907 * u + 0.9205 * b],
                k,
                8. * p,
                (4.25 + 30. * p, 5.8 - 6.6 * p, 2.7 * (1. - p)),
                Surface::Belt,
            );
        }
        if p > 0.015 {
            self.ring(u, v, &mut hit);
        }
        hit.depth
            .is_finite()
            .then(|| self.color(hit, x - mx, y - my))
    }

    // Trace only the thin slab containing the tilted torus. Stop at the
    // closest solid surface so the moon can pass behind the planet.
    fn ring(&self, u: f32, v: f32, hit: &mut Hit) {
        let tube = 3.4 * self.unfold;
        if u.abs() > RADIUS + tube || v.abs() > RADIUS * self.tilt + tube {
            return;
        }
        let center = v * self.depth;
        let mut z = (center + tube) / self.tilt;
        let back = ((center - tube) / self.tilt).max(hit.depth);
        for _ in 0..24 {
            if z <= back {
                break;
            }
            let flat = v * self.tilt + z * self.depth;
            let height = center - z * self.tilt;
            let radial = (u * u + flat * flat).sqrt();
            let dr = radial - RADIUS;
            let distance = (dr * dr + height * height).sqrt();
            if distance < tube + 0.1 {
                let k = dr / (radial * distance);
                let a = u * k;
                let b = self.tilt * flat * k + self.depth * height / distance;
                let c = self.depth * flat * k - self.tilt * height / distance;
                hit.depth = z;
                hit.normal = [self.cos * a - self.sin * b, self.sin * a + self.cos * b, c];
                hit.surface = Surface::Ring;
                return;
            }
            z -= distance - tube;
        }
    }

    fn color(&self, hit: Hit, dx: f32, dy: f32) -> Vector {
        let [x, y, z] = hit.normal;
        let clamp = |n: f32| n.clamp(0., 1.);
        let color = if matches!(hit.surface, Surface::Planet) {
            let [lx, ly, lz] = self.light;
            let side = x * lx + y * ly;
            let lit = clamp(side + z * lz);
            let rim = (1. - z).powi(2);
            let edge = clamp(side * 0.7 + 0.51);
            let halo = clamp(rim * (0.42 + 0.86 * edge) + lit.sqrt() * 0.94);
            let ivory = clamp(lit * 1.3 + rim * edge - 0.44);
            if self.paper {
                [185. - 122. * halo, 156. - 134. * halo, 157. - 116. * halo]
            } else {
                [
                    50. + 18. * (1. - z) + 185. * halo,
                    28. + 73. * halo + 136. * ivory,
                    46. + 26. * halo + 123. * ivory,
                ]
            }
        } else {
            let key = clamp(-0.51 * x - 0.58 * y + 0.635 * z);
            let glint = clamp(-0.3 * x - 0.215 * y + 0.929 * z).powi(22) * 0.62;
            let (paper, dark, base) = match hit.surface {
                Surface::Shell => ([48., 16., 30.], [242., 225., 209.], 0.43),
                Surface::Moon => ([83., 26., 47.], [255., 240., 206.], 0.66),
                Surface::Belt => ([181., 49., 42.], [255., 104., 79.], 0.43),
                Surface::Ring => ([181., 49., 42.], [255., 104., 79.], 0.65),
                Surface::Planet => unreachable!(),
            };
            let ink = if self.paper { paper } else { dark };
            let highlight = if self.paper {
                [48., 16., 30.]
            } else {
                [255., 237., 212.]
            };
            let strength = clamp(base + 0.49 * key + 0.12 * (1. - z));
            let shine = if matches!(hit.surface, Surface::Ring) {
                clamp(0.65 * (-(dx * dx + dy * dy) / 380.).exp() + glint)
            } else {
                glint
            };
            std::array::from_fn(|i| {
                let c = self.bg[i] + (ink[i] - self.bg[i]) * strength;
                c + (highlight[i] - c) * shine
            })
        };
        std::array::from_fn(|i| {
            let active = self.bg[i] + 0.91 * (color[i] - self.bg[i]);
            self.idle[i] + self.power * (active - self.idle[i])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loop_joins_at_the_same_pose_and_light_with_the_moon_still_moving() {
        let start = Scene::new(INTRO, Palette::Dim);
        let before = Scene::new(INTRO + CYCLE - 1, Palette::Dim);
        let end = Scene::new(INTRO + CYCLE, Palette::Dim);
        assert_eq!(start.unfold, 1.);
        assert_eq!(start.power, 1.);
        assert!((start.tilt - end.tilt).abs() < 0.001);
        assert!((start.cos - end.cos).abs() < 0.001);
        assert!((start.moon[0] - before.moon[0]).abs() > 0.1);
        for i in 0..3 {
            assert!((start.moon[i] - end.moon[i]).abs() < 0.001);
            assert!((start.light[i] - end.light[i]).abs() < 0.001);
        }
    }
}
