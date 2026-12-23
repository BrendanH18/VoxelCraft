//! The trident in a hand (`TridentSpecialRenderer`): the same
//! `TridentModel` and `entity/trident/trident` sheet as the one in flight,
//! drawn by the item model pass, whose textures are 16 × 16 layers. The
//! nets, which run down all 32 rows of Java's sheet, are laid out again to
//! fit one ([`MOVED`]).

use std::sync::OnceLock;

use glam::Vec3;

use super::super::skins::{self, corner_fractions, flying as art, skin_uv};
use super::{Cuboid, TRIDENT_MODEL};
use crate::world::colour_blocks::banner::{Quad, box_face};

/// Rectangles of Java's sheet (x, y, width, height) and where each lies in
/// the layer: the pole's sides in two halves, its caps, the crossbar, the
/// outer prongs' net and the middle one's.
const MOVED: [([u8; 4], [u8; 2]); 6] = [
    ([0, 7, 4, POLE_SPLIT], [0, 0]),
    ([0, 7 + POLE_SPLIT, 4, 25 - POLE_SPLIT], [4, 0]),
    ([1, 6, 2, 1], [8, 8]),
    ([4, 0, 8, 3], [8, 0]),
    ([4, 3, 4, 5], [8, 3]),
    ([0, 0, 4, 5], [12, 3]),
];
/// How much of the pole the first half shows.
const POLE_SPLIT: u8 = 13;

/// The layer's texel at (`x`, `y`) of `side` across, from a sheet twice as
/// wide read by `sheet`; clear where no net lies.
pub fn moved<T>(side: usize, x: usize, y: usize, sheet: impl Fn(usize, usize) -> T) -> Option<T> {
    let k = side / 16;
    MOVED.iter().find_map(|&([sx, sy, w, h], to)| {
        let [dx, dy] = [x, y].map(|v| v / k);
        let [ox, oy] = to.map(usize::from);
        let inside = (ox..ox + usize::from(w)).contains(&dx) && (oy..oy + usize::from(h)).contains(&dy);
        inside.then(|| sheet(x - ox * k + usize::from(sx) * k, y - oy * k + usize::from(sy) * k))
    })
}

/// The game's own art for the layer.
pub fn pixel(x: usize, y: usize) -> [u8; 4] {
    static SHEET: OnceLock<skins::Image> = OnceLock::new();
    let sheet = SHEET.get_or_init(|| {
        let mut img = skins::Image::new(skins::size(art::TRIDENT));
        art::paint(art::TRIDENT, &mut img);
        img
    });
    moved(16, x, y, |x, y| sheet.get(x as i32, y as i32)).unwrap_or([0; 4])
}

/// The model's faces in item model space (`item/trident_in_hand`'s
/// `transformation` turns Java's y and z over, as this game's boxes are),
/// drawn with `layer`.
pub fn quads(layer: u16) -> Vec<Quad> {
    let mut out = Vec::new();
    for (i, c) in TRIDENT_MODEL.iter().enumerate() {
        let split = c.max[1] - f32::from(POLE_SPLIT);
        let halves = if i == 0 { vec![(split, c.max[1]), (c.min[1], split)] } else { vec![(c.min[1], c.max[1])] };
        for (low, high) in halves {
            for face in 0..6 {
                // Where the pole and the middle prong meet the crossbar,
                // and the pole's halves each other.
                let inside = matches!((i, face), (0, 2) | (3, 3)) || i == 0 && face == 3 && high != split;
                if !inside {
                    out.push(quad(c, (low, high), face, layer));
                }
            }
        }
    }
    out
}

/// Face `face` (+X, -X, +Y, -Y, +Z, -Z) of the part of `c` from `low` to
/// `high`.
fn quad(c: &Cuboid, (low, high): (f32, f32), face: usize, layer: u16) -> Quad {
    let (lo, hi) = (Vec3::new(c.min[0], low, c.min[2]), Vec3::new(c.max[0], high, c.max[2]));
    let (corners, normal) = box_face(lo, hi, face, true);
    let tex = c.tex.unwrap_or_else(|| unreachable!("the trident is textured"));
    let size = Vec3::from_array(c.max) - Vec3::from_array(c.min);
    // This game's faces come in pairs the other way round.
    let index = face ^ 1;
    let texel = |p: Vec3| {
        let mut t = (p - Vec3::from_array(c.min)) / size;
        t[index / 2] = corner_fractions(index, (0.0, 0.0))[index / 2];
        skin_uv(index, t, &tex)
    };
    let [u, v] = texel((lo + hi) / 2.0);
    let shift = MOVED
        .iter()
        .find(|([x, y, w, h], _)| {
            let within = |at: f32, from: u8, len: u8| at > f32::from(from) && at < f32::from(from + len);
            within(u, *x, *w) && within(v, *y, *h)
        })
        .map(|(from, to)| [f32::from(to[0]) - f32::from(from[0]), f32::from(to[1]) - f32::from(from[1])]);
    let [du, dv] = shift.unwrap_or([0.0; 2]);
    let uv = corners.map(texel).map(|[u, v]| [(u + du) / 16.0, (v + dv) / 16.0]);
    Quad { corners: corners.map(|p| p / 16.0), uv, layer, normal, tint: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::model::skins::texels;

    /// Held and thrown, the trident is one model with one picture: every
    /// texel of every face the hand shows is the flying one's.
    #[test]
    fn the_held_trident_is_the_thrown_one() {
        let mut sheet = skins::Image::new([32, 32]);
        art::paint(art::TRIDENT, &mut sheet);
        let quads = quads(7);
        // Six faces a box, the pole in two; three hidden against the
        // crossbar and two where its halves meet.
        assert_eq!(quads.len(), 4 * 6 + 2 * 6 - 4);
        let mut seen = 0;
        for c in &TRIDENT_MODEL {
            for (index, [x, y], at) in texels(c, &c.tex.unwrap()) {
                let at = at / 16.0;
                let found = quads.iter().find_map(|q| {
                    let out = q.normal[index / 2] == if index % 2 == 1 { 1.0 } else { -1.0 };
                    let [a, b, _, d] = q.corners;
                    let (ab, ad, ap) = (b - a, d - a, at - a);
                    let (s, t) = (ap.dot(ab) / ab.length_squared(), ap.dot(ad) / ad.length_squared());
                    let on = out && ap.dot(q.normal).abs() < 1e-5 && (0.0..1.0).contains(&s) && (0.0..1.0).contains(&t);
                    on.then(|| {
                        [0, 1].map(|i| q.uv[0][i] + (q.uv[1][i] - q.uv[0][i]) * s + (q.uv[3][i] - q.uv[0][i]) * t)
                    })
                });
                let Some(uv) = found else { continue };
                seen += 1;
                let [u, v] = uv.map(|v| (v * 16.0).floor() as usize);
                assert_eq!(pixel(u, v), sheet.get(x, y), "{index} {x} {y}: {u} {v}");
            }
        }
        // Every texel but the caps of the pole and the middle prong that
        // lie against the crossbar.
        assert_eq!(seen, 102 + 22 + 3 * 18 - 2);
    }

    /// Nothing lies over anything else in the layer.
    #[test]
    fn the_layer_holds_each_net_apart() {
        let mut used = [false; 256];
        for ([_, _, w, h], [x, y]) in MOVED {
            for (dx, dy) in (0..h).flat_map(|dy| (0..w).map(move |dx| (dx, dy))) {
                let at = usize::from(y + dy) * 16 + usize::from(x + dx);
                assert!(!std::mem::replace(&mut used[at], true), "{x} {y}");
            }
        }
    }
}
