//! Camera-facing custom names and lead ropes.
use super::*;
use crate::entity::leash::{Leash, hold};
use crate::entity::{Entities, decor, flags::Flag, passing::Passing, targets::Key};

impl Entities {
    /// Java's crosshair pick, including the block in front of the entity.
    /// Skip the ray when there are no names it could reveal.
    pub fn set_name_view<'a>(
        &mut self,
        world: &crate::world::World,
        viewer: &crate::session::PlayerSession,
        selected: usize,
        others: impl Iterator<Item = &'a crate::session::PlayerSession>,
        hud: bool,
        background: f32,
    ) {
        use crate::spectating::{Seen, seen_with_light};
        let needs_pick = || {
            self.mobs.iter().any(|m| m.name != Default::default() && !m.flags.has(Flag::CustomNameVisible))
                || self.decor.iter().any(|d| d.item.is_some_and(|s| s.name != Default::default()))
                || self.other_targets().chain(self.object_targets(0)).any(|k| {
                    if let Key::Display(i) = k {
                        let e = &self.displays[i];
                        if e.name.is_none() || e.name_visible() || e.interaction().is_none() {
                            return false;
                        }
                        let eye = viewer.player.eye();
                        let (min, max) = e.placement().aabb;
                        return eye.distance_squared(eye.clamp(min, max)) <= viewer.entity_reach().powi(2);
                    }
                    crate::spectating::pickable(self, k)
                        && self
                            .target_map_data(k)
                            .is_some_and(|(m, _)| m.name != Default::default() && !m.has(Flag::CustomNameVisible))
                })
                || world.falling_blocks().iter().any(|f| {
                    let data = f.identity.map_data;
                    data.name != Default::default() && !data.has(Flag::CustomNameVisible)
                })
        };
        self.mesh.picked = if hud && needs_pick() {
            match seen_with_light(world, self, viewer, others.map(|s| ((), s)), viewer.holds_light(selected)) {
                Some(Seen::Entity(key)) => Some(key),
                _ => None,
            }
        } else {
            None
        };
        self.mesh.picked_mob = match self.mesh.picked {
            Some(Key::Mob(i)) => Some(self.mobs[i].uid),
            _ => None,
        };
        self.mesh.names_hidden = !hud;
        let pointed = match self.mesh.picked {
            Some(Key::Display(i)) => Some(i),
            _ => None,
        };
        self.set_display_view(background, pointed);
        self.mesh.falling_names.clear();
        if hud {
            for (i, f) in world.falling_blocks().iter().enumerate() {
                let data = f.identity.map_data;
                if data.has(Flag::CustomNameVisible)
                    || self.mesh.picked == Some(Key::Passing(Passing::Falling(i))) && data.name != Default::default()
                {
                    self.mesh.falling_names.push((i, data.name, f.previous_pos, f.pos));
                }
            }
        }
    }

    /// Non-mob names and visual fire. The flying models draw their own
    /// flames. A frame displays its held stack's name when picked.
    pub(in crate::entity) fn map_visuals(&mut self, scene: &flying::Scene<'_>, through: Option<Key>) {
        let flying::Scene { camera, sight, view, time, alpha } = *scene;
        for key in self.other_targets().chain(self.object_targets(0)).filter(|&k| Some(k) != through) {
            match key {
                Key::Passing(Passing::Dragon(_) | Passing::Bolt(_)) => continue,
                Key::Passing(Passing::Rocket(i)) if self.fireworks[i].attached.is_some() => continue,
                _ => {}
            }
            let Some((data, _)) = self.target_map_data(key) else { continue };
            let picked = self.mesh.picked == Some(key);
            let force = data.has(Flag::CustomNameVisible);
            let mut name = data.name;
            let show = !self.mesh.names_hidden
                && match key {
                    Key::Passing(Passing::Spawner(_)) => false,
                    Key::Passing(Passing::Fangs(i)) if self.fangs[i].progress(alpha as f32) <= 0. => false,
                    Key::Decor(i) if self.decor[i].kind == decor::Kind::Stand => force,
                    Key::Decor(i) if matches!(self.decor[i].kind, decor::Kind::Frame { .. }) => {
                        name = self.decor[i].item.map(|s| s.name).unwrap_or_default();
                        picked && name != Default::default()
                    }
                    _ => (force || picked && name != Default::default()) && !data.has(Flag::Invisible),
                };
            let fire = data.has(Flag::HasVisualFire)
                && match key {
                    Key::Passing(p) => matches!(p, Passing::DragonBall(_) | Passing::Fangs(_)),
                    Key::Arrow(_) | Key::Trident(_) | Key::Orb(_) => false,
                    _ => true,
                }
                || matches!(key, Key::Decor(i) if self.decor[i].burning());
            if !show && !fire {
                continue;
            }
            let (at, previous) = if let Key::Passing(p) = key {
                let Some(s) = self.sight(&[], p) else { continue };
                (s.at, s.before)
            } else {
                let Some(at) = self.target_placement(key) else { continue };
                (at, at.pos)
            };
            let pos = match key {
                Key::Decor(i) if self.decor[i].kind == decor::Kind::Stand => {
                    self.decor[i].previous_pos.lerp(at.pos, alpha)
                }
                Key::Cart(i) => self.minecarts[i].previous_pos.lerp(at.pos, alpha),
                Key::Item(i) => self.items[i].previous_pos.lerp(at.pos, alpha),
                Key::Orb(i) => self.orbs[i].previous_pos.lerp(at.pos, alpha),
                Key::Arrow(i) => self.arrows[i].previous_pos.lerp(at.pos, alpha),
                Key::Trident(i) => self.tridents[i].previous_pos.lerp(at.pos, alpha),
                Key::Tnt(i) => self.tnt[i].previous_pos.lerp(at.pos, alpha),
                _ => previous.lerp(at.pos, alpha),
            };
            let rel = (pos - camera).as_vec3();
            if view.fogged(rel, 2.0)
                || matches!(key, Key::Passing(p) if !scene.shows_name(self, p, pos))
                || matches!(key, Key::Decor(i) if !decor::drawn(&self.decor[i], camera, &view, alpha))
            {
                continue;
            }
            let [sky, block] = sight.light_at(pos + DVec3::Y * at.eye_height);
            let size = (at.aabb.1 - at.aabb.0).as_vec3();
            if fire && size.y > 0.0 {
                flame::flame(&mut self.mesh, rel, (size.x.max(size.z), size.y), sight.forward, sky, time);
            }
            if show && rel.length_squared() < 64.0 * 64.0 {
                let text = name.text().unwrap_or_else(|| self.target_name(key).into());
                let tag = Tag { light: [f32::from(sky) / 255., f32::from(block) / 255.], ..Tag::default() };
                let top = rel + Vec3::Y * ((at.aabb.1.y - at.pos.y) as f32 + LIFT);
                tag.draw(&text, top, sight.forward, [255; 3], &mut self.mesh);
            }
        }
        // FallingBlockEntity.displayFireAnimation is always false.
        for n in 0..self.mesh.falling_names.len() {
            let (i, name, previous, current) = self.mesh.falling_names[n];
            let pos = previous.lerp(current, alpha) + DVec3::new(0.5, 0., 0.5);
            let rel = (pos - camera).as_vec3();
            if through == Some(Key::Passing(Passing::Falling(i)))
                || rel.length_squared() >= 64. * 64.
                || view.fogged(rel, 2.)
            {
                continue;
            }
            let height = crate::world::falling::FALLING_SHAPE.height;
            let light = sight.light_at(pos + DVec3::Y * height * 0.85).map(|l| f32::from(l) / 255.);
            let tag = Tag { light, ..Tag::default() };
            let text = name.text().unwrap_or_else(|| "Falling Block".into());
            tag.draw(&text, rel + Vec3::Y * (height as f32 + LIFT), sight.forward, [255; 3], &mut self.mesh);
        }
    }
}

/// v1.14 Track 19: `LeashKnotModel`.
static KNOT: std::sync::LazyLock<carts::Still> =
    std::sync::LazyLock::new(|| carts::Still::at_rest(mob_skins::stand::KNOT, skins::LEAD_KNOT));

/// Where a mob's lead is tied to it (`Leashable.getLeashOffset` and what
/// overrides it): how high over its feet and how far ahead.
fn tied_at(m: &Mob) -> [f32; 2] {
    let (eyes, width) = ((m.look_eye().y - m.pos.y) as f32, m.shape().half_width as f32 * 2.0);
    match m.kind {
        MobKind::HappyGhast => [0.0; 2],
        MobKind::SulfurCube => [m.shape().height as f32 / 2.0, 0.0],
        MobKind::CopperGolem => [0.75 * eyes, 0.0],
        MobKind::Bee => [0.5 * eyes, 0.2 * width],
        MobKind::Allay => [0.6 * eyes, 0.1 * width],
        MobKind::Parrot | MobKind::Ocelot => [0.5 * eyes, 0.4 * width],
        MobKind::Fox => [0.55 * eyes, 0.4 * width],
        MobKind::Pig | MobKind::Rabbit | MobKind::Wolf | MobKind::Strider => [0.6 * eyes, 0.4 * width],
        MobKind::SnowGolem => [0.75 * eyes, 0.4 * width],
        MobKind::IronGolem => [0.875 * eyes, 0.4 * width],
        MobKind::Llama | MobKind::TraderLlama => [0.75 * eyes, 0.5 * width],
        MobKind::Camel | MobKind::CamelHusk => {
            let scale = if m.is_baby() { crate::entity::mounts::camel::BABY_SCALE } else { 1.0 };
            let back = m
                .mount
                .as_ref()
                .map_or(f64::from(eyes), |s| crate::entity::mounts::camel::body_anchor(s, m.is_baby(), true));
            [back as f32 - 0.2 * scale, 0.56 * width]
        }
        _ => [eyes, 0.4 * width],
    }
}

/// `torch` is the block light the mob is drawn at.
pub(super) fn attachments(
    m: &Mob,
    camera: DVec3,
    forward: Vec3,
    rel: Vec3,
    (alpha, torch): (f64, u8),
    name: Option<&crate::text::Text>,
    out: &mut EntityMesh,
) {
    let mark = out.glow_start();
    if let Some(anchor) = m.leash_pos {
        let lights = [(m.sky_light, f32::from(torch) / 255.0), m.rope.light];
        if let Some(four) = &m.rope.quad {
            quad(out, four, camera, lights);
        } else {
            let [up, ahead] = tied_at(m);
            let start = rel + Vec3::new(m.yaw.cos() * ahead, up, m.yaw.sin() * ahead);
            let end = (m.rope.at(anchor, alpha) - camera).as_vec3();
            rope(out, start, end, matches!(m.leash, Some(Leash::Fence(_))), lights);
        }
    }
    if let Some(text) = name {
        let tag = Tag { light: [m.sky_light, m.block_light], ..Tag::default() };
        tag.draw(text, rel + Vec3::Y * (m.selection_shape().height as f32 + LIFT), forward, [255; 3], out);
    }
    out.unoutlined_since(mark);
}

/// Second review: the four ropes a happy ghast carries something by, which
/// hang straight (`LeashState.slack` is off).
pub(super) fn quad(out: &mut EntityMesh, four: &hold::Quad, camera: DVec3, lights: [(f32, f32); 2]) {
    for [a, b] in four {
        ribbons(out, (*a - camera).as_vec3(), (*b - camera).as_vec3(), false, lights);
    }
}

/// v1.14 Track 19: a lead from `a` to `b` (camera-relative) as
/// `LeashFeatureRenderer` draws it, two ribbons of 24 pieces crossed along
/// its length, slack toward its lower end, and with `knot` the fence's knot
/// under `b` (`LeashKnotRenderer`). `lights` are the sky and block light at
/// each end. R11b: shared by mobs and boats.
pub(super) fn rope(out: &mut EntityMesh, a: Vec3, b: Vec3, knot: bool, lights: [(f32, f32); 2]) {
    ribbons(out, a, b, true, lights);
    if knot {
        fence_knot(out, b, lights[1]);
    }
}

pub(in crate::entity) fn fence_knot(out: &mut EntityMesh, b: Vec3, lights: (f32, f32)) {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
    let light = ([byte(lights.0), 0, 0, 0], byte(lights.1));
    // `LeashFenceKnotEntity.getRopeHoldPosition`: 0.2 over its feet.
    let feet = glam::Mat4::from_translation(b - Vec3::Y * 0.2) * glam::Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
    KNOT.push(out, feet, light);
}

fn ribbons(out: &mut EntityMesh, a: Vec3, b: Vec3, slack: bool, lights: [(f32, f32); 2]) {
    const PIECES: usize = 24;
    let d = b - a;
    let flat = d.x.hypot(d.z);
    // Straight up or down Java's own width is no number.
    let across = if flat > 1e-4 { Vec3::new(d.z, 0.0, d.x) / flat * 0.025 } else { Vec3::new(0.025, 0.0, 0.0) };
    let across = Vec3::new(across.x, 0.0, -across.z);
    let at = |k: usize| {
        let t = k as f32 / PIECES as f32;
        let y = match slack {
            false => d.y * t,
            true if d.y > 0.0 => d.y * t * t,
            true => d.y - d.y * (1.0 - t) * (1.0 - t),
        };
        a + Vec3::new(d.x * t, y, d.z * t)
    };
    let level = |from: f32, to: f32, k: usize| {
        let t = k as f32 / PIECES as f32;
        (((from + (to - from) * t) * 15.0 + 1e-3).floor().clamp(0.0, 15.0) * 17.0) as u8
    };
    for (one, other, lit) in [(0.05, 0.0, 0), (0.0, 0.05, 1)] {
        let edges = |k: usize| (at(k) - across + Vec3::Y * one, at(k) + across + Vec3::Y * other);
        for piece in 1..=PIECES {
            let ((p0, q0), (p1, q1)) = (edges(piece - 1), edges(piece));
            let color = if piece % 2 == 0 { [89, 71, 54, 0] } else { [128, 102, 77, 0] };
            // A piece has one colour and light, its later corner's in the
            // order Java strips it: up the first ribbon, down the second.
            let [(sky, block), (far_sky, far_block)] = lights;
            let light = [level(sky, far_sky, piece - lit), 255, 0, 0];
            let torch = [level(block, far_block, piece - lit), 0, 0, 0];
            // Seen from either side: wound toward the camera.
            let away = (q0 - p0).cross(p1 - p0).dot(p0) > 0.0;
            let order = if away { [p0, q1, q0, p0, p1, q1] } else { [p0, q0, q1, p0, q1, p1] };
            out.extend(order.map(|p| EntityVertex { pos: p.to_array(), uv: [0.0; 2], color, light, torch }));
        }
    }
}

/// `MobRenderer.shouldShowName`: forcing also shows the default display
/// name. An unforced custom name only shows under the crosshair.
pub(super) fn mob_name(m: &Mob, rel: Vec3, picked: bool) -> Option<crate::text::Text> {
    if !(m.flags.has(Flag::CustomNameVisible) || picked && m.name != Default::default())
        || !m.alive()
        || m.invisible()
        || m.trader.as_ref().is_some_and(|t| t.invisible)
        || m.mount.as_ref().is_some_and(|s| s.ridden())
    {
        return None;
    }
    let distance = m.attributes.as_ref().and_then(|a| a.name_distances()[0]).unwrap_or(64.0);
    (f64::from(rel.length_squared()) < distance * distance)
        .then(|| m.name.text().unwrap_or_else(|| m.type_name().into()))
}

/// Expand the body box to cover a distant knot, the far end of a rope
/// (which never sags under its lower end) and any text wider than the
/// body. The body already covers the rope's near end and the label's
/// vertical extent.
pub(super) fn include_bounds(
    m: &Mob,
    camera: DVec3,
    rel: Vec3,
    name: Option<&crate::text::Text>,
    lo: &mut Vec3,
    hi: &mut Vec3,
) {
    if let Some(anchor) = m.leash_pos {
        let mut reach = |p: DVec3| {
            // The knot, from 0.2 under the end to 0.3 over it.
            let p = (p - camera).as_vec3();
            (*lo, *hi) = (lo.min(p - 0.3), hi.max(p + 0.35));
        };
        reach(anchor);
        reach(m.rope.at(anchor, 0.0));
        m.rope.quad.iter().flat_map(|q| q.as_flattened()).for_each(|&p| reach(p));
    }
    if cfg!(feature = "client")
        && let Some(text) = name
    {
        // v1.12 Track 6: a styled name's width (bold is wider).
        let half = (crate::text::width(text) as f32 * 0.5 + 2.0) * PIXEL;
        let span = Vec3::new(half, 0., half);
        *lo = lo.min(rel - span);
        *hi = hi.max(rel + span);
    }
}

/// A name tag's font pixel in blocks (`submitNameTag`'s scale).
pub(crate) const PIXEL: f32 = 0.025;

/// The bottom of a tag's line over the top of its entity: the line starts
/// half a block up (`nameTagAttachment.y + 0.5`) and runs 9 pixels down.
pub(super) const LIFT: f32 = 0.5 - 9.0 * PIXEL;

/// The material of a tag's quads: a flat colour at its own alpha, in the
/// light map's light unless it glows (`text.fsh`).
#[cfg(feature = "client")]
pub(super) const MATERIAL: u8 = 13;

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
pub(super) fn plate_alpha(a: f32) -> u8 {
    ((1.0 - (1.0 - a).powf(2.2)) * 255.0).round() as u8
}

/// The same for white text, whose exact weight depends on what is behind
/// it: right over a mid grey.
#[cfg(feature = "client")]
pub(super) fn text_alpha(a: f32) -> u8 {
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

    /// A mob's name shows within 64 blocks until `/attribute` gives it a
    /// distance of its own, which a guest's copy of the mob keeps.
    #[test]
    fn a_mobs_name_shows_as_far_as_its_attribute_says() {
        use crate::entity::{MobKind, attributes};
        let mut pig = Mob::new(MobKind::Pig, DVec3::ZERO, 0.0);
        pig.name = crate::inventory::StackName::new("Ham").unwrap();
        let shows = |m: &Mob, distance: f32| mob_name(m, Vec3::X * distance, true).is_some();
        assert!(shows(&pig, 63.9) && !shows(&pig, 64.0));
        assert!(mob_name(&pig, Vec3::X, false).is_none());
        pig.flags.set(Flag::CustomNameVisible, true);
        assert_eq!(mob_name(&pig, Vec3::X, false).unwrap().as_str(), "Ham");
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
