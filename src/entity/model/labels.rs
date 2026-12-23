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
        && nameplate_text(m, rel).is_some()
        && let Some(text) = m.name.text()
    {
        // v1.12 Track 6: a styled name's width (bold is wider).
        let half = (crate::text::width(&text) as f32 * 0.5 + 2.0) * PIXEL;
        let span = Vec3::new(half, 0., half);
        *lo = lo.min(rel - span);
        *hi = hi.max(rel + span);
    }
}

fn nameplate(m: &Mob, forward: Vec3, rel: Vec3, out: &mut EntityMesh) {
    let Some(text) = nameplate_text(m, rel) else { return };
    // v1.12 Track 6: a name tag's styles (Java draws the entity's display
    // name, a `custom_name` component, as styled).
    let text = m.name.text().unwrap_or_else(|| text.into());
    let tag = Tag { light: [m.sky_light, m.block_light], ..Tag::default() };
    tag.draw(&text, rel + Vec3::Y * (m.selection_shape().height as f32 + LIFT), forward, [255; 3], out);
}

/// A name tag's font pixel in blocks (`submitNameTag`'s scale).
pub(crate) const PIXEL: f32 = 0.025;

/// The bottom of a tag's line over the top of its entity: the line starts
/// half a block up (`nameTagAttachment.y + 0.5`) and runs 9 pixels down.
pub(super) const LIFT: f32 = 0.5 - 9.0 * PIXEL;

/// The material of a tag's quads: a flat colour at its own alpha, in the
/// light map's light unless it glows (`text.fsh`).
#[cfg(feature = "client")]
const MATERIAL: u8 = 12;

/// Where a tag can be seen from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Seen {
    /// White where nothing is in the way, on the dark plate.
    #[default]
    InSight,
    /// The same, and dimly through walls (a player's).
    Anywhere,
    /// Dim, and only where nothing is in the way: a sneaking player's.
    Discreet,
}

/// v1.14 Track 7: a name tag as `SubmitNodeCollection.submitNameTag` draws
/// it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Tag {
    pub seen: Seen,
    /// The entity's sky and block light, 0 to 1.
    pub light: [f32; 2],
    /// The plate's opacity: a quarter, or the Text Background Opacity
    /// option when it isn't for Chat only.
    pub background: f32,
}

impl Default for Tag {
    fn default() -> Self {
        Self { seen: Seen::InSight, light: [1.0; 2], background: 0.25 }
    }
}

/// Java blends on the gamma-encoded picture and the world here blends in
/// linear light. Black at `a` leaves `(1 - a)` of the encoded colour, which
/// is that to the 2.2 of the linear one.
#[cfg(feature = "client")]
fn plate_alpha(a: f32) -> u8 {
    ((1.0 - (1.0 - a).powf(2.2)) * 255.0).round() as u8
}

/// The same for white text, whose exact weight depends on what is behind
/// it: right over a mid grey.
#[cfg(feature = "client")]
fn text_alpha(a: f32) -> u8 {
    let behind = 0.5f32;
    let mixed = (a + (1.0 - a) * behind).powf(2.2);
    ((mixed - behind.powf(2.2)) / (1.0 - behind.powf(2.2)) * 255.0).round() as u8
}

impl Tag {
    /// Draws `text` centred with its line's bottom at `bottom` (camera-
    /// relative), facing a camera that looks along `forward`, in `color`
    /// where a run has none of its own.
    #[cfg(feature = "client")]
    pub(super) fn draw(
        &self,
        text: &crate::text::Text,
        bottom: Vec3,
        forward: Vec3,
        color: [u8; 3],
        out: &mut EntityMesh,
    ) {
        let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(forward).normalize_or(Vec3::Y);
        // `-font.width(name) / 2.0F`.
        let origin = bottom + up * (9.0 * PIXEL) - right * (crate::text::width(text) as f32 / 2.0 * PIXEL);
        // Font pixels from the line's top left corner.
        let at = |x: f32, y: f32| origin + right * (x * PIXEL) - up * (y * PIXEL);
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        // `textAlpha`: `max((background + 0.75) * 0.5, 0.5)`.
        let dim = text_alpha(((self.background + 0.75) * 0.5).max(0.5));
        let quad = |list: &mut Vec<EntityVertex>, p: [Vec3; 4], rgb: [u8; 3], alpha: u8, light: Option<[f32; 2]>| {
            // An unlit quad glows: the pass through walls takes no light.
            let ([sky, block], glow) = (light.unwrap_or([1.0; 2]), if light.is_some() { 0 } else { 255 });
            for i in [0, 3, 2, 0, 2, 1] {
                list.push(EntityVertex {
                    pos: p[i].to_array(),
                    uv: [0.0; 2],
                    color: [rgb[0], rgb[1], rgb[2], alpha],
                    light: [byte(sky), 255, 0, glow],
                    torch: [byte(block), MATERIAL, 0, 0],
                });
            }
        };
        let plate = {
            let end = crate::text::ink_width(text) as f32 + 1.0;
            [at(-1.0, -1.0), at(end, -1.0), at(end, 9.0), at(-1.0, 9.0)]
        };
        let ink = |each: &mut dyn FnMut([Vec3; 4], [u8; 3])| {
            crate::font::styled_ink(text, crate::font::obfuscated_pick, |ink| {
                let rgb = ink.color.map_or(color, |c| [(c >> 16) as u8, (c >> 8) as u8, c as u8]);
                let (top, low) = (ink.y, ink.y + ink.h);
                let points = [
                    at(ink.x + ink.top_shift, top),
                    at(ink.x + ink.w + ink.top_shift, top),
                    at(ink.x + ink.w + ink.bottom_shift, low),
                    at(ink.x + ink.bottom_shift, low),
                ];
                each(points, rgb);
            });
        };
        let [through, before] = &mut out.names;
        if self.seen == Seen::Discreet {
            quad(before, plate, [0; 3], plate_alpha(self.background), Some(self.light));
            ink(&mut |p, rgb| quad(before, p, rgb, dim, Some(self.light)));
            return;
        }
        // `lightCoordsWithEmission(lightCoords, 2)`: never darker than
        // light 2.
        let light = self.light.map(|l| l.max(2.0 / 15.0));
        if self.seen == Seen::InSight {
            // What the dim pass leaves of the plate where nothing is in
            // the way.
            quad(before, plate, [0; 3], plate_alpha(self.background), Some(self.light));
        }
        ink(&mut |p, rgb| quad(&mut out.verts, p, rgb, 255, Some(light)));
        if self.seen == Seen::Anywhere {
            quad(through, plate, [0; 3], plate_alpha(self.background), None);
            ink(&mut |p, rgb| quad(through, p, rgb, dim, None));
        }
    }
    #[cfg(not(feature = "client"))]
    pub(super) fn draw(&self, _: &crate::text::Text, _: Vec3, _: Vec3, _: [u8; 3], _: &mut EntityMesh) {}
}
