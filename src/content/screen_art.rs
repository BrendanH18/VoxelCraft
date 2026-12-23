//! v1.14 Track 7: the pictures laid over the whole view: the carved
//! pumpkin's (`textures/misc/pumpkinblur.png`), nausea's
//! (`misc/nausea.png`) and the tile of water before the eyes
//! (`misc/underwater.png`). Original art, given as functions of the place on
//! the screen, so one view's picture is as smooth as another's; a resource
//! pack's picture of the same name is used instead.
//!
//! Only `underwater` is a texture layer ([`UNDERWATER`]). The other two are
//! drawn as a grid of [`GRID`] shaded cells: they are soft all over, so
//! nothing in them is lost between two points of it.

use std::sync::{Arc, RwLock};

/// Block texture layer of the water tile (5690 to 5694 are the track's).
pub const UNDERWATER: u16 = 5690;
pub const TEX_END: u16 = UNDERWATER + 1;

/// Cells across and down a full-screen picture.
pub const GRID: [usize; 2] = [64, 36];

/// A picture over the whole view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    /// `minecraft:misc/pumpkinblur`, the carved pumpkin's `camera_overlay`.
    Pumpkin,
    Nausea,
}

impl Picture {
    pub const ALL: [Picture; 2] = [Picture::Pumpkin, Picture::Nausea];

    /// Its path in a resource pack's `minecraft` namespace.
    pub fn path(self) -> &'static str {
        match self {
            Picture::Pumpkin => "textures/misc/pumpkinblur.png",
            Picture::Nausea => "textures/misc/nausea.png",
        }
    }

    /// The picture an `equippable`'s `camera_overlay` names
    /// (`minecraft:misc/pumpkinblur`), if it is one of these.
    pub fn named(overlay: &str) -> Option<Picture> {
        let path = overlay.strip_prefix("minecraft:").unwrap_or(overlay);
        let file = |p: Picture| p.path().strip_prefix("textures/").and_then(|p| p.strip_suffix(".png"));
        Picture::ALL.into_iter().find(|&p| file(p) == Some(path))
    }

    /// The colour and opacity at `u` across and `v` down, both 0 to 1.
    fn own(self, u: f32, v: f32) -> [f32; 4] {
        match self {
            Picture::Pumpkin => pumpkin(u, v),
            Picture::Nausea => nausea(u, v),
        }
    }
}

/// The points of a picture's grid, row by row, `GRID` plus one each way.
pub type Points = Vec<[f32; 4]>;

static POINTS: RwLock<[Option<Arc<Points>>; 2]> = RwLock::new([None, None]);

/// `picture`'s grid: the packs' picture, or the game's own.
pub fn points(picture: Picture) -> Arc<Points> {
    let slot = picture as usize;
    if let Some(p) = &POINTS.read().unwrap_or_else(|e| e.into_inner())[slot] {
        return p.clone();
    }
    let own = Arc::new(sampled(|u, v| picture.own(u, v)));
    POINTS.write().unwrap_or_else(|e| e.into_inner())[slot].get_or_insert(own).clone()
}

fn sampled(at: impl Fn(f32, f32) -> [f32; 4]) -> Points {
    let [w, h] = GRID;
    (0..=h)
        .flat_map(|y| (0..=w).map(move |x| (x, y)))
        .map(|(x, y)| at(x as f32 / w as f32, y as f32 / h as f32))
        .collect()
}

/// The packs' pictures, in [`Picture::ALL`]'s order: `None` where no pack
/// has one, or it can't be read.
#[cfg(feature = "client")]
pub fn load(stack: &crate::resource_pack::stack::Stack) -> [Option<Arc<Points>>; 2] {
    use crate::resource_pack::{stack::Found, textures::decode_png};
    Picture::ALL.map(|picture| {
        let Found::Pack { id, bytes } = stack.get("minecraft", picture.path())? else { return None };
        match decode_png(&bytes) {
            Ok(image) => Some(Arc::new(sampled(|u, v| smooth(&image, u, v)))),
            Err(e) => {
                log::warn!("Pack {id}: can't read {}: {e}", picture.path());
                None
            }
        }
    })
}

/// Makes the packs' pictures current.
pub fn install(pictures: [Option<Arc<Points>>; 2]) {
    *POINTS.write().unwrap_or_else(|e| e.into_inner()) = pictures;
}

/// `image` between its texels' centres, its colour weighted by its opacity
/// so a clear texel's colour doesn't bleed in.
#[cfg(feature = "client")]
fn smooth(image: &crate::resource_pack::textures::Image, u: f32, v: f32) -> [f32; 4] {
    let place = |t: f32, n: usize| {
        let p = (t * n as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        let low = p.floor();
        (low as usize, (low as usize + 1).min(n - 1), p - low)
    };
    let ((x0, x1, fx), (y0, y1, fy)) = (place(u, image.w), place(v, image.h));
    let mut sum = [0.0; 4];
    for (x, y, w) in
        [(x0, y0, (1.0 - fx) * (1.0 - fy)), (x1, y0, fx * (1.0 - fy)), (x0, y1, (1.0 - fx) * fy), (x1, y1, fx * fy)]
    {
        let p = image.at(x, y).map(|c| f32::from(c) / 255.0);
        for k in 0..3 {
            sum[k] += p[k] * p[3] * w;
        }
        sum[3] += p[3] * w;
    }
    let a = sum[3].max(1e-6);
    [sum[0] / a, sum[1] / a, sum[2] / a, sum[3]]
}

fn smoothstep(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far (x, y) is inside a triangle pointing up (`tall` positive) or
/// down, `half` wide each side at its base, about (cx, cy): positive inside.
fn triangle((x, y): (f32, f32), (cx, cy): (f32, f32), half: f32, tall: f32) -> f32 {
    let (x, y) = ((x - cx).abs(), (y - cy) * tall.signum());
    let h = tall.abs();
    // The base, and the slanted side by its distance along the normal.
    let base = y + h;
    let (nx, ny) = (2.0 * h, half);
    let side = (half * h - (nx * x + ny * y)) / nx.hypot(ny);
    base.min(side)
}

/// Looking out of a carved pumpkin: two eyes and a nose open onto the
/// world, a toothed grin below them, and the dark inside of the shell
/// around, ribbed and faintly orange where light comes through the rind.
fn pumpkin(u: f32, v: f32) -> [f32; 4] {
    let p = (u * 2.0 - 1.0, 1.0 - v * 2.0);
    let eyes = triangle(p, (-0.47, 0.18), 0.54, 0.62).max(triangle(p, (0.47, 0.18), 0.54, 0.62));
    let nose = triangle(p, (0.0, 0.02), 0.34, -0.36);
    // The grin rises at its ends; two teeth above and one below.
    let middle = -0.76 + 0.24 * p.0 * p.0;
    let tooth = |at: f32| 0.1 * smoothstep(0.09, 0.05, (p.0 - at).abs());
    let (top, bottom) = (0.13 - tooth(-0.3) - tooth(0.3), 0.13 - tooth(0.0));
    let grin = (middle + top - p.1).min(p.1 - (middle - bottom)).min(0.8 - p.0.abs());
    // Rounded together where they touch, or each edge would show as a line.
    let touch = (0.32 - (eyes - nose).abs()).max(0.0) / 0.32;
    let face = eyes.max(nose) + touch * touch * 0.08;
    let open = smoothstep(-0.13, 0.09, face).max(smoothstep(-0.08, 0.06, grin));
    let ribs = 0.5 + 0.5 * (p.0 * 11.0 + 0.6 * p.1 * p.0).cos();
    let glow = 0.35 + 0.65 * ribs;
    [0.13 * glow, 0.065 * glow, 0.02 * glow, 1.0 - open]
}

/// Slow spiral arms, brighter toward the edge.
fn nausea(u: f32, v: f32) -> [f32; 4] {
    let (x, y) = (u * 2.0 - 1.0, v * 2.0 - 1.0);
    let r = x.hypot(y);
    let turn = y.atan2(x) * 3.0 + r * 7.0;
    let arm = 0.5 + 0.5 * turn.sin();
    // The arms meet at the middle, where the angle means nothing.
    let k = 0.45 + (arm - 0.45) * smoothstep(0.0, 0.35, r);
    let k = (0.35 + 0.65 * k) * (0.7 + 0.3 * smoothstep(0.1, 1.3, r));
    [k, k, k, 1.0]
}

/// The water tile's texel: pale streaks of light through blue water,
/// meeting itself at every edge.
pub fn underwater_pixel(x: usize, y: usize) -> [u8; 4] {
    use std::f32::consts::TAU;
    let (fx, fy) = (x as f32 / 16.0, y as f32 / 16.0);
    let bend = (fy * TAU).sin() * 0.18 + (fx * TAU * 2.0).cos() * 0.06;
    let streak = (0.5 + 0.5 * ((fx + fy + bend) * TAU).sin()).powi(3);
    let cross = (0.5 + 0.5 * ((fx * 2.0 - fy + bend) * TAU).cos()).powi(4);
    let k = (streak * 0.7 + cross * 0.45).min(1.0);
    let mix = |deep: f32, light: f32| (deep + (light - deep) * k).round() as u8;
    [mix(30.0, 150.0), mix(62.0, 205.0), mix(150.0, 250.0), 255]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The world stays in sight where it matters, and the corners don't.
    #[test]
    fn the_pumpkin_opens_at_the_middle_and_closes_at_the_edges() {
        let opacity = |x: f32, y: f32| pumpkin((x + 1.0) / 2.0, (1.0 - y) / 2.0)[3];
        assert!(opacity(0.0, 0.0) < 0.05, "the crosshair: {}", opacity(0.0, 0.0));
        assert!(opacity(-0.47, 0.1) < 0.01 && opacity(0.47, 0.1) < 0.01, "both eyes");
        for (x, y) in [(-1.0, 1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (0.0, 1.0), (1.0, 0.7)] {
            assert_eq!(opacity(x, y), 1.0, "({x}, {y})");
        }
        // Even left to right, and soft: no step between two grid points.
        let points = points(Picture::Pumpkin);
        let row = GRID[0] + 1;
        assert_eq!(points.len(), row * (GRID[1] + 1));
        for (i, p) in points.iter().enumerate() {
            let mirror = points[i / row * row + (row - 1 - i % row)];
            assert!((p[3] - mirror[3]).abs() < 1e-4);
        }
    }

    #[test]
    fn the_water_tile_meets_itself() {
        let light = |x: usize, y: usize| i32::from(underwater_pixel(x % 16, y % 16)[1]);
        for i in 0..16 {
            assert!((light(15, i) - light(16, i)).abs() < 70 && (light(i, 15) - light(i, 16)).abs() < 70);
        }
    }

    #[cfg(feature = "client")]
    #[test]
    fn a_packs_picture_is_sampled_smoothly() {
        let image = crate::resource_pack::textures::Image { w: 2, h: 1, px: vec![[255, 0, 0, 255], [0, 0, 255, 0]] };
        assert_eq!(smooth(&image, 0.0, 0.5), [1.0, 0.0, 0.0, 1.0]);
        let half = smooth(&image, 0.5, 0.5);
        assert!((half[0] - 1.0).abs() < 1e-5 && (half[3] - 0.5).abs() < 1e-5, "no blue from the clear side: {half:?}");
        assert_eq!(smooth(&image, 1.0, 0.5)[3], 0.0);
    }
}
