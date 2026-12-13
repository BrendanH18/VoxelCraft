//! Camera-facing custom names and untextured lead ropes.
use super::*;
use crate::entity::leash::Leash;

fn quad(out: &mut EntityMesh, points: [Vec3; 4], color: [u8; 3], light: [u8; 4], torch: u8) {
    // Both windings: rope and glyphs remain visible from either side.
    for i in [0, 1, 2, 0, 2, 3, 2, 1, 0, 3, 2, 0] {
        out.push(EntityVertex {
            pos: points[i].to_array(),
            uv: [0.0; 2],
            color: [color[0], color[1], color[2], 0],
            light,
            torch: [torch, 0, 0, 0],
        });
    }
}
pub(super) fn attachments(m: &Mob, camera: DVec3, forward: Vec3, rel: Vec3, out: &mut EntityMesh) {
    let light = [(m.sky_light.clamp(0.0, 1.0) * 255.0) as u8, 255, 0, 0];
    let torch = (m.block_light.clamp(0.0, 1.0) * 255.0) as u8;
    if let Some(anchor) = m.leash_pos {
        let height = if m.kind == MobKind::CopperGolem { 0.75 * 0.8125 } else { m.shape().height as f32 * 0.6 };
        let a = rel + Vec3::Y * height;
        let b = (anchor - camera).as_vec3();
        rope(out, a, b, matches!(m.leash, Some(Leash::Fence(_))), light, torch);
    }
    nameplate(m, forward, rel, out);
}

/// An untextured lead from `a` to `b` (camera-relative), sagging, with the
/// fence knot at `b` when `knot`. R11b: shared by mobs and boats.
pub(super) fn rope(out: &mut EntityMesh, a: Vec3, b: Vec3, knot: bool, light: [u8; 4], torch: u8) {
    let delta = b - a;
    let sag = (delta.length() * 0.08).min(MAX_SAG);
    let at = |t: f32| a + delta * t - Vec3::Y * (4.0 * t * (1.0 - t) * sag);
    for i in 0..24 {
        let p = at(i as f32 / 24.0);
        let q = at((i + 1) as f32 / 24.0);
        let color = if i % 2 == 0 { [117, 87, 50] } else { [91, 66, 38] };
        for width in [Vec3::Y * 0.012, Vec3::new(delta.z, 0.0, -delta.x).normalize_or(Vec3::X) * 0.012] {
            quad(out, [p - width, q - width, q + width, p + width], color, light, torch);
        }
    }
    if knot {
        let knot = cube([-2.0, -2.0, -2.0], [2.0, 2.0, 2.0], [117, 87, 50], 10);
        push_cuboid(out, &knot, &|v| b + v / 16.0, Quat::IDENTITY, (light, torch), ([0.0; 3], 0.0), 0.0);
    }
}
const MAX_SAG: f32 = 0.7;

fn nameplate_text(m: &Mob, rel: Vec3) -> Option<&str> {
    m.name.as_str().filter(|_| rel.length_squared() <= 32.0 * 32.0 && m.alive())
}

/// Expand the body box to cover a distant knot, the low point of a
/// slack rope and any text wider than the body. The body already
/// covers the rope's near end and the label's vertical extent.
pub(super) fn include_bounds(m: &Mob, camera: DVec3, rel: Vec3, lo: &mut Vec3, hi: &mut Vec3) {
    if let Some(anchor) = m.leash_pos {
        let end = (anchor - camera).as_vec3();
        let half_knot = Vec3::splat(2.0 / 16.0);
        *lo = lo.min(end - half_knot - Vec3::Y * MAX_SAG);
        *hi = hi.max(end + half_knot);
    }
    if cfg!(feature = "client")
        && let Some(text) = nameplate_text(m, rel)
    {
        let half = (crate::font::width(text) as f32 * 0.5 + 2.0) * PIXEL;
        let span = Vec3::new(half, 0., half);
        *lo = lo.min(rel - span);
        *hi = hi.max(rel + span);
    }
}

fn nameplate(m: &Mob, forward: Vec3, rel: Vec3, out: &mut EntityMesh) {
    let Some(text) = nameplate_text(m, rel) else { return };
    label(text, rel + Vec3::Y * (m.selection_shape().height as f32 + 0.3), forward, out);
}

/// A name tag's font pixel in blocks.
pub(crate) const PIXEL: f32 = 0.022;

/// Draws `text` centred above `bottom` (camera-relative), facing a camera looking along `forward`,
/// as Java's dark-backed white name tag, in the shared font (`crate::font`).
pub(crate) fn label(text: &str, bottom: Vec3, forward: Vec3, out: &mut EntityMesh) {
    label_colored(text, bottom, forward, [255; 3], out);
}

/// [`label`] in `color` (v1.5 Track 2: a team's colour).
#[cfg(feature = "client")]
pub(crate) fn label_colored(text: &str, bottom: Vec3, forward: Vec3, color: [u8; 3], out: &mut EntityMesh) {
    use crate::font;
    let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
    let pixel = PIXEL;
    // Java centres on `-font.width(text) / 2` in whole font pixels.
    let width = font::width(text);
    let origin = bottom - right * ((width / 2) as f32 * pixel);
    let emissive = [255, 255, 0, 255];
    // Font rows run down from the line's top: row `r` spans heights
    // `8 - r` to `9 - r` pixels, so row 8, under the descenders, sits on
    // `bottom`. The backing covers rows -1 to 8, as Java's.
    let at = |x: f32, row: f32| origin + right * (x * pixel) + Vec3::Y * ((8.0 - row) * pixel);
    let behind = forward * 0.003;
    let (left, right_edge) = (-1.0, font::ink_width(text) as f32 + 1.0);
    quad(
        out,
        [at(left, 8.0) + behind, at(right_edge, 8.0) + behind, at(right_edge, -2.0) + behind, at(left, -2.0) + behind],
        [25, 25, 25],
        emissive,
        0,
    );
    let mut pen = 0.0;
    for c in text.chars() {
        let glyph = font::glyph(c);
        for (x, y, n) in glyph.runs() {
            let (x0, x1, row) = (pen + x as f32, pen + (x + n) as f32, y as f32);
            quad(out, [at(x0, row), at(x1, row), at(x1, row - 1.0), at(x0, row - 1.0)], color, emissive, 0);
        }
        pen += glyph.advance() as f32;
    }
}
#[cfg(not(feature = "client"))]
pub(crate) fn label_colored(_: &str, _: Vec3, _: Vec3, _: [u8; 3], _: &mut EntityMesh) {}
