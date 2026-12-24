//! v1.14 Track 12: what the land and air mobs' textures are drawn with:
//! small drawings laid on a face, one character a texel (the eyes, noses
//! and markings that make a face), and the soft shading a pelt has under
//! them. Shared by the kinds' own modules beside this one.

use super::super::rig::jtex;
use super::*;

/// The character of the drawing `art` (a string a row, from the face's top
/// left) at this column and row; a space outside it.
pub(super) fn ink(art: &[&str], col: i32, row: i32) -> u8 {
    let at = |i: i32| usize::try_from(i).ok();
    at(row).and_then(|r| art.get(r)).and_then(|line| line.as_bytes().get(at(col)?).copied()).unwrap_or(b' ')
}

/// A pelt's texel: `c` a little lighter toward the top of an upright face,
/// streaked by `grain` as fur lies.
pub(super) fn pelt(c: Rgb, at: &At, grain: f32) -> Rgba {
    let [x, y] = at.texel;
    let fall = if at.n.y.abs() < 0.5 { (at.f.y - 0.5) * 0.12 } else { 0.0 };
    let streak = hash(x, y / 2 + x * 7, 0x7A1) - 0.5;
    let speck = hash(x, y, 0x3C5) - 0.5;
    shade(c, 1.0 + fall + (streak + speck * 0.5) * grain)
}

/// Smooth noise in `0..1` over the model at rest: blotches about `scale`
/// pixels across that run on round a box's edges.
pub(super) fn blotch(p: Vec3, scale: f32, seed: u32) -> f32 {
    let q = p / scale;
    let base = q.floor();
    let f = q - base;
    let f = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let corner = |x: i32, y: i32, z: i32| {
        let [i, j, k] = [base.x as i32 + x, base.y as i32 + y, base.z as i32 + z];
        hash(i.wrapping_mul(31).wrapping_add(k), j.wrapping_mul(17).wrapping_sub(k * 5), seed)
    };
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let row = |y: i32, z: i32| lerp(corner(0, y, z), corner(1, y, z), f.x);
    let slab = |z: i32| lerp(row(0, z), row(1, z), f.y);
    lerp(slab(0), slab(1), f.z)
}

/// [`jtex`] for a texture drawn at twice its `LayerDefinition`'s size
/// (the happy ghast's 128 × 128 sheets on its 64 × 64 layer): the net's
/// place and size doubled with it.
pub(super) const fn jtex2(o: [f32; 3], s: [f32; 3], uv: [i16; 2]) -> Cuboid {
    let mut c = jtex(o, s, uv);
    c.tex = Some(skins::TexBox {
        uv: [uv[0] * 2, uv[1] * 2],
        size: [s[0] * 2.0, s[1] * 2.0, s[2] * 2.0],
        mirror: false,
        wrap: 0,
    });
    c
}

/// [`jtex2`] with a `CubeDeformation` of `g`.
pub(super) const fn jtex2g(o: [f32; 3], s: [f32; 3], g: f32, uv: [i16; 2]) -> Cuboid {
    let mut c = super::super::rig::jtexg(o, s, g, uv);
    c.tex = jtex2(o, s, uv).tex;
    c
}

/// How far down hair hangs in this column of a side `face` (0 to 3 round
/// the box): locks about `width` texels wide, each its own length between
/// `short` and `long` and pointed at its middle.
pub(super) fn lock(col: i32, face: u32, width: i32, seed: u32, short: i32, long: i32) -> i32 {
    // Locks of slightly different widths: their edges wander by a texel.
    let edge = |i: i32| i * width + (hash(i, face as i32, seed) * 1.99) as i32;
    let mut i = (col + 1).div_euclid(width);
    if col < edge(i) {
        i -= 1;
    }
    let (from, to) = (edge(i), edge(i + 1));
    let tip = short as f32 + hash(i, face as i32 + 7, seed ^ 0x5B) * (long - short) as f32;
    let off = (col as f32 - (from + to - 1) as f32 * 0.5).abs() / ((to - from) as f32 * 0.5).max(0.5);
    (tip - off * off * width as f32 * 0.7).round().clamp(short as f32 * 0.6, long as f32) as i32
}

/// Which side of its box a face of the net is, for [`lock`].
pub(super) fn round(face: skins::Face) -> u32 {
    match face {
        skins::Face::West => 0,
        skins::Face::North => 1,
        skins::Face::East => 2,
        _ => 3,
    }
}

/// How far back from the front edge a column of a side face lies (the net's
/// west side has its front at the right edge, the east at the left), or 0
/// on any other face.
pub(super) fn back_from_front(c: &Cuboid, face: skins::Face, col: i32) -> i32 {
    let depth = c.tex.map_or(0, |t| t.size[2] as i32);
    match face {
        skins::Face::West => depth - 1 - col,
        skins::Face::East => col,
        _ => 0,
    }
}
