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
    let start = out.glow_start();
    let light = [(m.sky_light.clamp(0.0, 1.0) * 255.0) as u8, 255, 0, 0];
    let torch = (m.block_light.clamp(0.0, 1.0) * 255.0) as u8;
    if let Some(anchor) = m.leash_pos {
        let height = if m.kind == MobKind::CopperGolem { 0.75 * 0.8125 } else { m.shape().height as f32 * 0.6 };
        let a = rel + Vec3::Y * height;
        let b = (anchor - camera).as_vec3();
        rope(out, a, b, matches!(m.leash, Some(Leash::Fence(_))), light, torch);
    }
    nameplate(m, forward, rel, out);
    out.unoutlined_since(start);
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

/// A mob's name shows within 32 blocks, or the `name_tag_distance` it has
/// been given.
fn nameplate_text(m: &Mob, rel: Vec3) -> Option<&str> {
    m.name.as_str().filter(|_| {
        let given = m.attributes.as_ref().and_then(|a| a.name_distances()[0]);
        given.map_or(rel.length_squared() <= 32.0 * 32.0, |d| f64::from(rel.length_squared()) < d * d) && m.alive()
    })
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
const MATERIAL: u8 = 13;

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
#[cfg_attr(not(feature = "client"), allow(dead_code))]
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

#[cfg(all(test, feature = "client"))]
mod tests {
    use super::*;
    use crate::entity::model::{PlayerTag, build_player_name};
    use crate::player::Player;

    /// The tag of a player `distance` blocks ahead: its solid vertices, then
    /// those seen through walls and those that aren't.
    fn tag(sneaking: bool, distance: f64, below: Option<&str>) -> [Vec<EntityVertex>; 3] {
        tag_within(crate::entity::attributes::NAME_DISTANCES, sneaking, distance, below)
    }

    /// The same for a player whose name and score show within `distances`.
    fn tag_within(distances: [f64; 2], sneaking: bool, distance: f64, below: Option<&str>) -> [Vec<EntityVertex>; 3] {
        let feet = DVec3::new(distance, 64.0, 0.0);
        let mut player = Player::new(feet);
        player.sneaking = sneaking;
        if sneaking {
            player.pose = crate::entity::player_pose::PlayerPose::Crouching;
        }
        let mut out = EntityMesh::default();
        let tag = PlayerTag { name: "Alex", color: [255; 3], below, background: 0.25, distances };
        build_player_name(&player, feet, tag, (DVec3::new(0.0, 64.0, 0.0), Vec3::X), (1.0, 0.0), &mut out);
        let [through, before] = out.names().clone();
        [out.to_vec(), through, before]
    }

    /// `LivingEntityRenderer.shouldShowName` and `submitNameTag`: a sneaking
    /// player's name is dim, only where nothing is in the way, and gone at
    /// 32 blocks; anyone else's is white, shows dimly through walls and is
    /// gone at 64.
    #[test]
    fn sneaking_hides_a_name_behind_walls_and_past_32_blocks() {
        let shown = |t: [Vec<EntityVertex>; 3]| t.map(|v| !v.is_empty());
        assert_eq!(shown(tag(false, 31.9, None)), [true, true, false]);
        assert_eq!(shown(tag(false, 63.9, None)), [true, true, false]);
        assert_eq!(shown(tag(false, 64.0, None)), [false; 3]);
        assert_eq!(shown(tag(true, 31.9, None)), [false, false, true]);
        assert_eq!(shown(tag(true, 32.0, None)), [false; 3]);
        let [_, _, sneaking] = tag(true, 5.0, None);
        assert!(sneaking.iter().all(|v| v.color[3] < 255 && v.light[3] == 0), "dim, and in the world's light");
        let [white, through, _] = tag(false, 5.0, None);
        assert!(white.iter().all(|v| v.color == [255; 4]));
        assert!(through.iter().all(|v| v.color[3] < 255 && v.light[3] == 255), "unlit through walls");
        assert_eq!(through[0].color, [0, 0, 0, plate_alpha(0.25)], "the plate is under the ink");
    }

    /// The line starts half a block over the player's box and is 9 pixels
    /// of 0.025 blocks high; the below-name line pushes the name up by
    /// 9 x 1.15 pixels, and shows within 10 blocks.
    #[test]
    fn a_name_sits_half_a_block_over_the_players_box() {
        let top = |v: &[EntityVertex]| v.iter().map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        let [_, standing, _] = tag(false, 5.0, None);
        assert!((top(&standing) - (1.8 + 0.5 + PIXEL)).abs() < 1e-4, "{}", top(&standing));
        let [_, _, sneaking] = tag(true, 5.0, None);
        assert!((top(&sneaking) - (1.5 + 0.5 + PIXEL)).abs() < 1e-4);
        let [_, scored, _] = tag(false, 5.0, Some("3 kills"));
        assert!((top(&scored) - top(&standing) - 9.0 * 1.15 * PIXEL).abs() < 1e-4);
        let [_, far, _] = tag(false, 10.0, Some("3 kills"));
        assert!((top(&far) - top(&standing)).abs() < 1e-4);
    }

    /// `EntityRenderer.extractNameTags` with a player's own
    /// `name_tag_distance` and `below_name_distance`: each line by its own,
    /// and a sneaking player's name still gone at 32 blocks.
    #[test]
    fn a_name_shows_as_far_as_its_attributes_say() {
        let lit = |t: [Vec<EntityVertex>; 3]| t.iter().map(Vec::len).sum::<usize>();
        let (name, both) = (lit(tag(false, 5.0, None)), lit(tag(false, 5.0, Some("3 kills"))));
        assert!(both > name);
        let shown = |distances, sneaking, distance| lit(tag_within(distances, sneaking, distance, Some("3 kills")));
        assert_eq!(shown([100.0, 10.0], false, 99.0), name);
        assert_eq!(shown([100.0, 10.0], false, 100.0), 0);
        assert_eq!(shown([5.0, 10.0], false, 5.0), both - name, "the score without the name");
        assert_eq!(shown([64.0, 20.0], false, 19.0), both);
        assert_eq!(shown([64.0, 20.0], false, 20.0), name);
        assert_eq!(shown([100.0, 100.0], true, 32.0), 0);
        assert_eq!(shown([0.0, 0.0], false, 0.5), 0);
    }

    /// A mob's name shows within 32 blocks until `/attribute` gives it a
    /// distance of its own, which a guest's copy of the mob keeps.
    #[test]
    fn a_mobs_name_shows_as_far_as_its_attribute_says() {
        use crate::entity::{MobKind, attributes};
        let mut pig = Mob::new(MobKind::Pig, DVec3::ZERO, 0.0);
        pig.name = crate::inventory::StackName::new("Ham").unwrap();
        let shows = |m: &Mob, distance: f32| nameplate_text(m, Vec3::X * distance).is_some();
        assert!(shows(&pig, 32.0) && !shows(&pig, 32.1));
        let mut copy = Mob::new(MobKind::Pig, DVec3::ZERO, 0.0);
        for (base, near, far) in [(6.0, 5.9, 6.0), (48.0, 47.9, 48.0)] {
            let given = serde_json::json!({"name_tag_distance": {"base": base}, "max_health": {"base": 30.0}});
            pig.attributes = Some(Box::new(attributes::Attributes::from_json(&given)));
            copy.apply_look(&pig.look());
            for m in [&pig, &copy] {
                assert!(shows(m, near) && !shows(m, far), "{base}");
            }
            assert_eq!(copy.look()["attributes"], serde_json::json!({"name_tag_distance": {"base": base}}));
        }
        pig.attributes = None;
        copy.apply_look(&pig.look());
        assert!(copy.attributes.is_none() && shows(&copy, 32.0));
    }

    /// Black at a quarter leaves three quarters of the encoded colour, and
    /// half-white ink sits half way from a mid grey to white.
    #[test]
    fn opacities_are_javas_on_the_encoded_picture() {
        let left = (1.0 - f32::from(plate_alpha(0.25)) / 255.0).powf(1.0 / 2.2);
        assert!((left - 0.75).abs() < 0.005, "{left}");
        let grey = 0.5f32.powf(2.2);
        let a = f32::from(text_alpha(0.5)) / 255.0;
        assert!(((grey + (1.0 - grey) * a).powf(1.0 / 2.2) - 0.75).abs() < 0.005);
        assert_eq!((plate_alpha(0.0), plate_alpha(1.0), text_alpha(1.0)), (0, 255, 255));
    }
}
