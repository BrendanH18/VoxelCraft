//! v1.14 Track 19: the paintings, 16 texels to the block as Java's are,
//! their back and the boards item frames hang their items on.

use super::*;
use crate::entity::decor::PAINTINGS;

const FRAME: Rgb = [64, 48, 34];
const BOARD: Rgb = [124, 92, 58];
const BACKING: Rgb = [126, 92, 60];
const GLOW_BACKING: Rgb = [70, 142, 134];

/// Smooth noise in `0..1` over the canvas, `size` texels to a blotch.
fn cloud(x: f32, y: f32, size: f32, seed: u32) -> f32 {
    let (x, y) = (x / size, y / size);
    let (i, j) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (ease(x - i), ease(y - j));
    let at = |dx: i32, dy: i32| hash(i as i32 + dx, j as i32 + dy, seed);
    let row = |dy: i32| at(0, dy) + (at(1, dy) - at(0, dy)) * fx;
    row(0) + (row(1) - row(0)) * fy
}

/// What a painting shows, all this game's own compositions; a variant's
/// ([`SCENES`]) goes with its title.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Scene {
    Hills,
    Dusk,
    Sea,
    Waves,
    Blocks,
    Portrait,
    Walker,
    Flowers,
    Fronds,
    Orb,
    Fire,
    Arches,
    Perch,
}

/// Dark, shadow, middle, light and accent.
type Palette = [Rgb; 5];

const DAWN: Palette = [[52, 42, 66], [116, 86, 108], [204, 144, 120], [246, 216, 174], [224, 104, 74]];
const MEADOW: Palette = [[36, 50, 38], [76, 104, 64], [134, 158, 92], [226, 228, 190], [214, 146, 62]];
const HARBOUR: Palette = [[26, 42, 60], [48, 88, 110], [108, 156, 164], [222, 232, 222], [208, 110, 76]];
const PLUM: Palette = [[42, 28, 46], [100, 62, 92], [166, 118, 140], [236, 216, 212], [212, 174, 92]];
const OCHRE: Palette = [[56, 40, 28], [124, 86, 50], [190, 146, 84], [240, 222, 182], [148, 62, 48]];
const SLATE: Palette = [[32, 36, 46], [76, 86, 100], [138, 150, 158], [226, 228, 222], [186, 86, 78]];
const EMBER: Palette = [[38, 20, 24], [108, 40, 36], [194, 84, 46], [250, 218, 142], [244, 150, 62]];
const NIGHT: Palette = [[20, 30, 42], [44, 72, 80], [98, 132, 118], [216, 222, 184], [230, 188, 106]];

/// Each of [`PAINTINGS`]' scene and palette.
#[rustfmt::skip]
static SCENES: [(Scene, &Palette); PAINTINGS.len()] = {
    use Scene::*;
    [
        (Hills, &OCHRE), (Arches, &OCHRE), (Blocks, &EMBER), (Arches, &MEADOW), (Flowers, &PLUM),
        (Fire, &SLATE), (Flowers, &DAWN), (Fire, &EMBER), (Portrait, &SLATE), (Perch, &NIGHT),
        (Dusk, &PLUM), (Waves, &DAWN), (Hills, &MEADOW), (Hills, &DAWN), (Portrait, &HARBOUR),
        (Blocks, &OCHRE), (Hills, &NIGHT), (Orb, &PLUM), (Fronds, &OCHRE), (Waves, &EMBER),
        (Walker, &MEADOW), (Fire, &OCHRE), (Portrait, &OCHRE), (Portrait, &MEADOW), (Blocks, &HARBOUR),
        (Hills, &SLATE), (Fire, &PLUM), (Orb, &DAWN), (Orb, &HARBOUR), (Perch, &MEADOW),
        (Arches, &DAWN), (Dusk, &MEADOW), (Fronds, &HARBOUR), (Blocks, &PLUM), (Sea, &NIGHT),
        (Sea, &HARBOUR), (Walker, &DAWN), (Sea, &SLATE), (Arches, &NIGHT), (Flowers, &EMBER),
        (Arches, &PLUM), (Flowers, &OCHRE), (Dusk, &EMBER), (Waves, &HARBOUR), (Blocks, &SLATE),
        (Orb, &NIGHT), (Walker, &SLATE), (Dusk, &OCHRE), (Sea, &DAWN), (Waves, &NIGHT), (Orb, &SLATE),
    ]
};

/// A place on a canvas: texels from its lower left, and fractions of it.
struct Spot {
    w: f32,
    h: f32,
    x: f32,
    y: f32,
    fx: f32,
    fy: f32,
    /// The canvas's shorter side.
    short: f32,
    seed: u32,
    p: &'static Palette,
}

impl Spot {
    /// One of the canvas's own numbers, 0 to 1.
    fn roll(&self, i: i32) -> f32 {
        hash(i, 77, self.seed)
    }

    /// How far this is from a place given in fractions, in shorter sides.
    fn from(&self, fx: f32, fy: f32) -> (f32, f32) {
        ((self.fx - fx) * self.w / self.short, (self.fy - fy) * self.h / self.short)
    }

    fn paint(&self, scene: Scene) -> Rgb {
        match scene {
            Scene::Hills => self.hills(),
            Scene::Dusk => self.dusk(),
            Scene::Sea => self.sea(),
            Scene::Waves => self.waves(),
            Scene::Blocks => self.blocks(),
            Scene::Portrait => self.portrait(),
            Scene::Walker => self.walker(),
            Scene::Flowers => self.still_life(|s| s.blooms()),
            Scene::Fronds => self.still_life(|s| s.fronds()),
            Scene::Orb => self.orb(),
            Scene::Fire => self.fire(),
            Scene::Arches => self.arches(),
            Scene::Perch => self.perch(),
        }
    }

    /// Pale at the horizon, with drifting cloud.
    fn sky(&self, horizon: f32) -> Rgb {
        let [_, _, middle, light, _] = *self.p;
        let up = ((self.fy - horizon) / (1.0 - horizon)).clamp(0.0, 1.0);
        let drift = cloud(self.x, self.y * 2.6, 7.0, self.seed ^ 0x1D);
        mix(mix(light, middle, up * 0.85), [252, 248, 238], (drift - 0.55) * 2.2)
    }

    fn hills(&self) -> Rgb {
        let [dark, shadow, middle, light, accent] = *self.p;
        // The nearest of three ridges this is under, the far ones hazy.
        for k in 0..3i32 {
            let (at, back) = (self.fx * (5.0 + 2.0 * k as f32) + self.roll(k) * 6.0, k as f32);
            let top = 0.26 + 0.14 * back + (0.06 + 0.015 * back) * (at.sin() + 0.4 * (at * 2.3).sin());
            if self.fy < top {
                let deep = (top - self.fy) * self.h;
                let c = mix(mix(shadow, middle, self.roll(9 + k) * 0.5), light, back * 0.26);
                if deep < 1.0 {
                    return mix(c, light, 0.4);
                }
                // Furrows on the slope in front, copses on the next.
                let row = (self.x * 0.4 + self.y).rem_euclid(4.0) < 1.0;
                let copse = cloud(self.x, self.y * 1.4, 2.4, self.seed ^ 0xC0) > 0.72;
                return match k {
                    0 if row => mix(c, dark, 0.35),
                    1 if copse => mix(c, dark, 0.45),
                    _ => mix(c, dark, (deep * 0.02).min(0.25)),
                };
            }
        }
        let (dx, dy) = self.from(0.2 + self.roll(5) * 0.6, 0.8);
        if dx.hypot(dy) < 0.09 { mix(light, accent, 0.35) } else { self.sky(0.5) }
    }

    fn dusk(&self) -> Rgb {
        let [dark, shadow, middle, light, accent] = *self.p;
        const LAND: f32 = 0.26;
        // Firs along the skyline, one to every five texels.
        let cell = (self.x / 5.0).floor();
        let tall = hash(cell as i32, 3, self.seed);
        let fir = LAND * self.h + self.short * 0.3 * (tall - 0.35) - (self.x - cell * 5.0 - 2.5).abs() * 2.2;
        let land = LAND + 0.03 * (self.fx * 7.0 + self.roll(1) * 6.0).sin();
        if self.fy < land || tall > 0.35 && self.y < fir {
            return mix(dark, shadow, (0.12 - self.fy) * 2.0);
        }
        let (dx, dy) = self.from(0.3 + self.roll(2) * 0.4, LAND + 0.1);
        let sun = dx.hypot(dy);
        if sun < 0.2 {
            // Bars of cloud across it.
            let bar = dy > 0.0 && (self.y * 0.5).floor() % 3.0 == 0.0;
            return if bar { mix(light, accent, 0.6) } else { mix(light, [255, 250, 226], 0.4) };
        }
        // The sky in bands, as thick strokes lay it.
        let t = (((self.fy - LAND) / (1.0 - LAND) + self.fx * 0.05) * 7.0).floor() / 7.0;
        let c = if t < 0.35 { mix(accent, middle, t / 0.35) } else { mix(middle, shadow, (t - 0.35) / 0.55) };
        mix(c, light, (0.42 - sun) * 1.4)
    }

    fn sea(&self) -> Rgb {
        let [dark, shadow, middle, light, accent] = *self.p;
        const LINE: f32 = 0.5;
        let (sun, sail) = (0.22 + self.roll(1) * 0.2, 0.62 + self.roll(2) * 0.14);
        // A boat near the horizon, on all but the smallest.
        let (dx, dy) = self.from(sail, LINE - 0.05);
        if self.w > 16.0 {
            if (-0.05..0.0).contains(&dy) && dx.abs() < 0.13 + dy {
                return dark;
            }
            if (0.0..0.3).contains(&dy) && dx > -0.09 * (1.0 - dy / 0.3) && dx < 0.12 * (1.0 - dy / 0.3) {
                return if dx < 0.0 { mix(accent, dark, 0.15) } else { mix(light, accent, 0.12) };
            }
        }
        let (dx, dy) = self.from(sun, 0.78);
        if self.fy > LINE {
            return if dx.hypot(dy) < 0.1 { mix(light, accent, 0.3) } else { self.sky(LINE) };
        }
        let down = (LINE - self.fy) / LINE;
        let c = mix(mix(middle, shadow, down * 1.6), dark, (down - 0.5) * 0.7);
        let swell = cloud(self.x, self.y * 3.2, 5.0, self.seed ^ 0x5EA);
        let glint = dx.abs() < 0.05 + down * 0.12 && hash(self.x as i32 / 2, self.y as i32, self.seed) > 0.45;
        if glint { mix(c, light, 0.75) } else { mix(c, light, (swell - 0.6) * 1.3) }
    }

    /// Bands of two colours, each crest edged in foam.
    fn waves(&self) -> Rgb {
        let [dark, shadow, middle, light, accent] = *self.p;
        let bands = (self.h / 9.0).max(2.0);
        let swing = (self.fx * (4.0 + self.w / 12.0) + self.roll(1) * 6.0).sin() * 0.36;
        let at = self.fy * bands + swing + self.roll(2);
        let (own, next) = match (at.floor() as i32).rem_euclid(3) {
            0 => (shadow, dark),
            1 => (middle, shadow),
            _ => (mix(shadow, dark, 0.5), dark),
        };
        let t = at.rem_euclid(1.0);
        if t > 0.84 {
            mix(own, light, 0.8)
        } else if t > 0.72 && (at.floor() as i32).rem_euclid(3) == 1 {
            mix(own, accent, 0.7)
        } else {
            mix(next, own, 0.25 + t)
        }
    }

    /// Panes of colour on a pale ground, divided by dark lines.
    fn blocks(&self) -> Rgb {
        let [dark, shadow, middle, light, accent] = *self.p;
        let across = [0.24 + self.roll(1) * 0.16, 0.62 + self.roll(2) * 0.18];
        let up = [0.22 + self.roll(3) * 0.18, 0.6 + self.roll(4) * 0.18];
        let thick = if self.short > 32.0 { 1.0 } else { 0.5 };
        let mut pane = 0;
        for (cuts, at, side, step) in [(across, self.x, self.w, 1), (up, self.y, self.h, 3)] {
            // A small canvas has room for one line each way.
            for cut in &cuts[..if side < 20.0 { 1 } else { 2 }] {
                let line = (cut * side).round();
                if (at - line).abs() < thick + 0.01 {
                    return mix(dark, [16, 14, 14], 0.4);
                }
                pane += if at > line { step } else { 0 };
            }
        }
        let ground = mix(light, [250, 246, 236], 0.4);
        [accent, ground, shadow, ground, middle, ground, mix(accent, light, 0.35), ground, shadow]
            [((pane as f32 + self.roll(6) * 9.0) as usize) % 9]
    }

    /// Someone in half profile, lit from the left, as large as the canvas's
    /// shorter side lets them be.
    fn portrait(&self) -> Rgb {
        let [dark, shadow, middle, light, accent] = *self.p;
        const SKIN: [Rgb; 4] = [[226, 184, 152], [196, 144, 108], [146, 98, 70], [102, 68, 52]];
        const HAIR: [Rgb; 4] = [[52, 38, 32], [120, 76, 40], [198, 176, 146], [36, 32, 40]];
        let skin = SKIN[(self.roll(1) * 3.99) as usize];
        let hair = HAIR[(self.roll(2) * 3.99) as usize];
        let (dx, dy) = self.from(0.5, 0.62);
        let r = 0.17;
        let (dx, dy) = (dx / r, dy / r);
        let lit = |c: Rgb| mix(c, dark, (dx * 0.34 + 0.12).clamp(0.0, 0.6));
        let (head, long, hat) = (dx.hypot(dy * 0.8), self.roll(3) > 0.5, self.roll(4) > 0.55);
        if hat && dy > 0.62 {
            // A brim, and a crown over it.
            if dy < 0.95 && dx.abs() < 1.6 || dy < 1.9 && dx.abs() < 0.95 - (dy - 0.95) * 0.15 {
                return lit(if (0.95..1.2).contains(&dy) { accent } else { mix(shadow, dark, 0.3) });
            }
        }
        if head < 1.0 {
            let fringe = dy > 0.55 - dx * 0.2 || dx > 0.72 && dy > -0.3;
            let eyes = (0.02..0.36).contains(&dy) && ((dx + 0.45).abs() < 0.17 || (dx - 0.25).abs() < 0.17);
            let mouth = (-0.75..-0.48).contains(&dy) && (-0.4..0.15).contains(&dx);
            return match (fringe, eyes, mouth) {
                (true, ..) => lit(hair),
                (_, true, _) => mix(dark, [20, 16, 18], 0.5),
                (.., true) => mix(lit(skin), [140, 50, 46], 0.5),
                _ => lit(skin),
            };
        }
        if head < 1.3 && (dy > 0.1 || long && dy > -1.3) {
            return lit(hair);
        }
        let shoulder = (1.0 + (-1.35 - dy) * 1.9).min(2.3 + (-1.35 - dy) * 0.12);
        if dy < -1.35 && dx.abs() < shoulder {
            let open = dx.abs() < 0.55 - (-1.35 - dy) * 0.35;
            let seam = (dx.abs() - 0.62 + (-1.35 - dy) * 0.35).abs() < 0.16 && dy > -3.0;
            return lit(if open {
                light
            } else if seam {
                mix(accent, light, 0.25)
            } else {
                accent
            });
        }
        if (-1.5..0.0).contains(&dy) && dx.abs() < 0.42 {
            return mix(lit(skin), dark, 0.25);
        }
        mix(mix(shadow, dark, 0.45), middle, (1.0 - head / 4.2) * 0.55)
    }

    /// Someone in a cloak, from behind, looking over the hills.
    fn walker(&self) -> Rgb {
        let [dark, _, _, light, accent] = *self.p;
        let (dx, dy) = self.from(0.46, 0.12);
        let up = dy / (0.36 * self.h / self.short).min(0.62);
        if (dx - 0.16).abs() < 0.6 / self.short && (0.0..1.15).contains(&up) {
            return mix(dark, [120, 84, 50], 0.6);
        }
        if (0.0..0.76).contains(&up) && dx.abs() < 0.13 - up * 0.1 {
            let fold = (dx * self.short + 40.0).rem_euclid(3.0) < 1.0;
            return mix(accent, dark, if fold { 0.5 } else { 0.15 + dx.max(0.0) * 3.0 });
        }
        if dx.hypot((up - 0.86) * 0.36) < 0.065 {
            return if dx < -0.02 { mix(dark, light, 0.25) } else { dark };
        }
        self.hills()
    }

    /// A vase on a table against a wall, with `inside` it.
    fn still_life(&self, inside: impl Fn(&Self) -> Option<Rgb>) -> Rgb {
        let [dark, shadow, middle, light, _] = *self.p;
        if let Some(c) = inside(self) {
            return c;
        }
        let (dx, dy) = self.from(0.5, 0.12);
        let up = dy / 0.26;
        let round = 0.085 + 0.055 * (up * 3.0 + 0.3).sin();
        if (0.0..1.0).contains(&up) && dx.abs() < round {
            let shine = (dx + round * 0.4).abs() < round * 0.22;
            let band = (0.52..0.68).contains(&up);
            let c = if band { mix(light, middle, 0.2) } else { mix(middle, shadow, 0.3) };
            return if shine { mix(c, [252, 250, 240], 0.55) } else { mix(c, dark, (dx / round + 0.2) * 0.45) };
        }
        if self.fy < 0.2 {
            // The table's edge, and the vase's shadow along it.
            let cast = (0.0..0.34).contains(&dx) && dy.abs() < 0.03;
            let c = if self.fy > 0.2 - 1.0 / self.h { mix(middle, light, 0.3) } else { mix(middle, shadow, 0.6) };
            return mix(c, dark, if cast { 0.55 } else { (0.2 - self.fy) * 1.6 });
        }
        let (dx, dy) = self.from(0.36, 0.74);
        mix(mix(shadow, dark, 0.35), light, (0.75 - dx.hypot(dy)) * 0.35)
    }

    fn blooms(&self) -> Option<Rgb> {
        let [dark, _, _, light, accent] = *self.p;
        let count = if self.short > 32.0 { 11 } else { 7 };
        // The nearest in front first.
        for i in 0..count {
            let (out, turn) = (0.27 * ((i as f32 + 0.3) / count as f32).sqrt(), i as f32 * 2.4 + self.roll(1) * 6.0);
            let (dx, dy) = self.from(0.5, 0.64);
            let (dx, dy) = (dx - out * turn.cos() * 1.1, dy - out * turn.sin());
            let size = 0.085 + 0.035 * self.roll(20 + i);
            let d = dx.hypot(dy) / size;
            let petals = 0.86 + 0.16 * (dy.atan2(dx) * 5.0 + i as f32).cos();
            if d < petals {
                let c = [accent, light, mix(accent, light, 0.5)][i as usize % 3];
                return Some(if d < 0.34 {
                    mix([224, 176, 74], dark, if i % 3 == 1 { 0.1 } else { 0.55 })
                } else {
                    mix(c, dark, (dx - dy) / size * 0.2 + d * 0.16)
                });
            }
        }
        let (dx, dy) = self.from(0.5, 0.6);
        let leaf = cloud(self.x * 1.3, self.y, 2.6, self.seed ^ 0x1EAF);
        (dx.hypot(dy) < 0.31 && dy > -0.24 && leaf > 0.42).then(|| mix([58, 84, 50], dark, 0.7 - leaf * 0.8))
    }

    fn fronds(&self) -> Option<Rgb> {
        let [dark, _, _, light, _] = *self.p;
        let (dx, dy) = self.from(0.5, 0.36);
        for i in 0..9i32 {
            // Out of the vase, then over.
            let lean: f32 = [0.0, 0.5, -0.45, 1.0, -0.95, 0.24, -0.75, 0.78, -0.2][i as usize];
            let reach = 0.5 - lean.abs() * 0.08;
            for k in 1..=20 {
                let t = k as f32 / 20.0;
                let (x, y) = (lean * t * 0.46, reach * t - lean.abs() * t * t * 0.42);
                if (dx - x).hypot(dy - y) < 0.052 * (t * 3.0).sin().max(0.2) {
                    let rib = (k + i) % 3 == 0;
                    let green = mix([92, 124, 66], dark, if i > 4 { 0.5 } else { 0.1 });
                    return Some(if rib { mix(green, light, 0.35) } else { green });
                }
            }
        }
        None
    }

    /// A great ringed world among stars.
    fn orb(&self) -> Rgb {
        let [dark, shadow, middle, light, accent] = *self.p;
        let (dx, dy) = self.from(0.5, 0.53);
        let (dx, dy) = (dx / 0.27, dy / 0.27);
        let d = dx.hypot(dy);
        let tilted = dy - dx * 0.32;
        let ring = (dx.hypot(tilted / 0.26) - 1.5).abs();
        if ring < 0.16 && (tilted < 0.0 || d > 1.0) {
            return mix(light, accent, if ring < 0.06 { 0.7 } else { 0.25 });
        }
        if d < 1.0 {
            let lit = -dx * 0.5 + dy * 0.55 + (1.0 - d * d).sqrt() * 0.66;
            let band = cloud(dx * 2.0, tilted * 9.0, 2.2, self.seed ^ 0x0B);
            let c = mix(middle, accent, (band - 0.35) * 1.6);
            return if lit > 0.55 { mix(c, light, (lit - 0.55) * 1.2) } else { mix(dark, c, 0.15 + lit * 1.5) };
        }
        if hash(self.x as i32, self.y as i32, self.seed ^ 0x57A) > 0.975 {
            return mix(light, middle, 0.2);
        }
        let night = mix(dark, [10, 10, 18], 0.4);
        let mist = cloud(self.x + self.y * 0.6, self.y, 9.0, self.seed ^ 0x3F);
        mix(mix(night, shadow, (mist - 0.4) * 0.9), middle, (1.5 - d) * 0.4)
    }

    /// Flames over a hearth's logs.
    fn fire(&self) -> Rgb {
        let [dark, shadow, _, light, accent] = *self.p;
        let (dx, dy) = self.from(0.5, 0.2);
        if (-0.07..0.05).contains(&dy) && dx.abs() < 0.36 - dy.abs() {
            let ring = (dx * self.short + 60.0).rem_euclid(9.0) < 1.0;
            return if ring { [92, 62, 42] } else { mix([62, 40, 30], [214, 96, 42], (dy + 0.02) * 6.0) };
        }
        let mut heat: f32 = 0.0;
        for (at, tall, wide) in [(-0.17, 0.4, 0.12), (0.02, 0.66, 0.17), (0.2, 0.34, 0.11)] {
            let up = (dy - 0.02) / (tall * (0.9 + self.roll(7) * 0.2));
            if (0.0..1.0).contains(&up) {
                let sway = (up * 5.0 + at * 9.0 + self.roll(3) * 6.0).sin() * 0.05 * up;
                let half = wide * (1.0 - up).powf(0.75) * (0.75 + 0.5 * (up * 3.1).sin());
                heat = heat.max(1.0 - (dx - at - sway).abs() / half);
            }
        }
        if heat > 0.0 {
            let hot = heat - dy * 0.35;
            return match hot {
                h if h > 0.5 => mix([252, 206, 98], [255, 248, 214], (h - 0.5) * 2.0),
                h if h > 0.2 => [244, 158, 58],
                _ => [206, 82, 38],
            };
        }
        if hash(self.x as i32, self.y as i32, self.seed ^ 0xE) > 0.985 && dy > 0.1 && dx.abs() < 0.4 {
            return [248, 176, 84];
        }
        let glow = (0.62 - dx.hypot(dy - 0.12)).max(0.0);
        let brick = self.y.rem_euclid(5.0) < 1.0 || (self.x + (self.y / 5.0).floor() * 4.0).rem_euclid(9.0) < 1.0;
        let wall = mix(dark, shadow, if brick { 0.1 } else { 0.42 });
        mix(wall, mix(accent, light, 0.2), glow * 0.75)
    }

    /// Arch behind arch, and daylight at the end.
    fn arches(&self) -> Rgb {
        let [dark, shadow, middle, light, accent] = *self.p;
        let (tall, wide) = (self.h / self.short, self.w / self.short);
        let dx = (self.fx - 0.5) * wide;
        let mut depth = 0;
        for k in 0..4 {
            let near = 1.0 - k as f32 * 0.21;
            let half = 0.4 * near * wide.min(1.5);
            let floor = 0.06 + k as f32 * 0.055;
            let spring = floor + (tall * 0.86 - floor - half).max(0.06) * near;
            let dy = self.fy * tall;
            let over = if dy > spring { dx.hypot(dy - spring) } else { dx.abs() };
            if dy < floor || over > half {
                break;
            }
            depth = k + 1;
            // The arch's stones catch the light from beyond it.
            if over > half - 1.3 / self.short && dy > floor {
                return mix(mix(shadow, middle, k as f32 * 0.3), light, 0.25 + k as f32 * 0.12);
            }
        }
        let c = [mix(dark, shadow, 0.4), dark, mix(dark, shadow, 0.6), mix(shadow, middle, 0.6), light][depth];
        let floor = 0.06 + depth as f32 * 0.055;
        if depth == 4 {
            let (sx, sy) = (dx, self.fy * tall - floor - 0.1);
            return if sy < 0.0 {
                mix(middle, light, 0.3)
            } else if sx.hypot(sy) < 0.05 {
                accent
            } else {
                c
            };
        }
        // Flagstones, lighter toward the end.
        if self.fy * tall < floor && dx.abs() < 0.4 * wide.min(1.5) {
            let flag = (dx * 14.0 / (1.0 - self.fy * tall)).rem_euclid(2.0) < 1.0;
            return mix(mix(shadow, middle, depth as f32 * 0.25), dark, if flag { 0.3 } else { 0.05 });
        }
        c
    }

    /// A bird on a branch before the moon.
    fn perch(&self) -> Rgb {
        let [dark, shadow, middle, light, accent] = *self.p;
        let (dx, dy) = self.from(0.47, 0.46);
        let lean = |a: f32| (dx * a.cos() + dy * a.sin(), dy * a.cos() - dx * a.sin());
        let (bx, by) = lean(0.75);
        // The head, its eye and beak; a folded wing; the body and tail.
        let (hx, hy) = (dx - 0.13, dy - 0.16);
        if (hx - 0.025).hypot(hy - 0.012) < 0.7 / self.short {
            return [20, 18, 20];
        }
        if hx > 0.05 && hx < 0.13 && hy.abs() < 0.032 * (0.13 - hx) / 0.08 {
            return mix(light, [226, 170, 70], 0.7);
        }
        if hx.hypot(hy) < 0.075 {
            return mix(accent, dark, (0.02 - hy) * 3.0);
        }
        if ((bx + 0.05) / 0.13).hypot((by + 0.005) / 0.055) < 1.0 {
            let feather = ((bx + by) * self.short + 40.0).rem_euclid(3.0) < 1.0;
            return mix(dark, shadow, if feather { 0.8 } else { 0.2 });
        }
        if (bx / 0.17).hypot(by / 0.1) < 1.0 {
            return if by < -0.04 { mix(light, accent, 0.35) } else { mix(accent, dark, 0.12) };
        }
        if (-0.36..-0.1).contains(&bx) && by.abs() < 0.03 {
            return mix(accent, dark, 0.4);
        }
        // The branch, its twigs and leaves.
        let bough = 0.33 + (self.fx * 3.0 + self.roll(1) * 3.0).sin() * 0.025;
        let off = (self.fy - bough) * self.h;
        let leaf = cloud(self.x, self.y, 2.2, self.seed ^ 0x1F) > 0.64 && off.abs() < self.short * 0.11;
        if off.abs() < 0.8 + self.short * 0.012 {
            return mix(dark, [96, 66, 44], 0.5);
        }
        if leaf && (self.fx < 0.3 || self.fx > 0.72) {
            return mix(shadow, middle, 0.35);
        }
        let (dx, dy) = self.from(0.6, 0.62);
        let moon = dx.hypot(dy);
        if moon < 0.29 {
            let mark = cloud(self.x, self.y, 5.0, self.seed ^ 0x300) > 0.62;
            return if mark { mix(light, middle, 0.3) } else { light };
        }
        mix(mix(shadow, dark, self.fy * 0.8), light, (0.55 - moon) * 0.8)
    }
}

/// What painting `v` shows at a texel of its `w` × `h` canvas (`y` up): its
/// scene, inside a moulded frame.
fn canvas(v: u8, w: i32, h: i32, x: i32, y: i32) -> Rgba {
    let seed = u32::from(v).wrapping_mul(2_654_435_761);
    let edge = x.min(y).min(w - 1 - x).min(h - 1 - y);
    let grain = |c: Rgb, amount: f32| shade(c, 1.0 + (hash(x, y, seed ^ 0xCA7) - 0.5) * 2.0 * amount);
    match edge {
        0 => return grain(mix(FRAME, [20, 14, 10], 0.45), 0.08),
        1 => {
            // The moulding catches the light above and to the left.
            let lit = y == h - 2 || x == 1;
            return grain(mix(FRAME, if lit { [190, 150, 96] } else { [30, 22, 16] }, 0.45), 0.08);
        }
        _ => {}
    }
    let (scene, p) = SCENES[usize::from(v) % SCENES.len()];
    let (px, py, fw, fh) = (x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32);
    let spot = Spot { w: fw, h: fh, x: px, y: py, fx: px / fw, fy: py / fh, short: fw.min(fh), seed, p };
    let stroke = cloud(px + py * 0.35, py * 2.0, 3.0, seed ^ 0x57) - 0.5;
    let lit = if stroke > 0.0 { [255, 252, 240] } else { [18, 16, 22] };
    grain(mix(spot.paint(scene), lit, stroke.abs() * 0.16), 0.025)
}

/// The back of every painting: bare boards on a stretcher.
fn back(x: i32, y: i32) -> Rgba {
    let edge = x.min(y).min(15 - x).min(15 - y);
    let c = if edge < 2 {
        mix(BOARD, [214, 178, 124], if edge == 0 { 0.1 } else { 0.35 })
    } else if x.rem_euclid(5) == 1 {
        mix(BOARD, [40, 28, 18], 0.55)
    } else {
        mix(BOARD, [60, 42, 26], hash(x / 5, y / 4, 0xB4C) * 0.3)
    };
    shade(c, 1.0 + (hash(x, y / 2, 0x3E) - 0.5) * 0.14)
}

/// A frame's board, a hide stretched on it; the glow frame's in glow ink.
fn backing(c: Rgb, x: i32, y: i32) -> Rgba {
    let blotch = cloud(x as f32, y as f32, 4.0, 0x1F2);
    let stitch = (x == 3 || x == 12 || y == 3 || y == 12) && (x + y) % 3 == 0;
    let c = mix(c, [30, 24, 20], blotch * 0.3);
    shade(if stitch { mix(c, [236, 220, 190], 0.3) } else { c }, 1.0 + (hash(x, y, 0x61) - 0.5) * 0.14)
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    let (w, h) = (img.w as i32, img.h as i32);
    for y in 0..h {
        for x in 0..w {
            let c = match t {
                skins::ITEM_FRAME => backing(BACKING, x, y),
                skins::GLOW_ITEM_FRAME => backing(GLOW_BACKING, x, y),
                skins::PAINTING_BACK => back(x, y),
                _ => canvas((t - skins::PAINTING) as u8, w, h, x, h - 1 - y),
            };
            img.set(x, y, c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every variant's picture is more than its frame, and its own.
    #[test]
    fn every_painting_has_a_picture() {
        for (v, (name, w, h, _)) in PAINTINGS.iter().enumerate() {
            let img = &skins::textures()[usize::from(skins::PAINTING) + v];
            assert_eq!((img.w, img.h), (usize::from(*w) * 16, usize::from(*h) * 16), "{name}");
            let inside = (2..img.h as i32 - 2).flat_map(|y| (2..img.w as i32 - 2).map(move |x| (x, y)));
            let colours: std::collections::HashSet<Rgba> = inside.map(|(x, y)| img.get(x, y)).collect();
            assert!(colours.len() > 40, "{name}: {} colours", colours.len());
            assert!(img.px.iter().all(|p| p[3] == 255), "{name} has a hole");
        }
    }
}
