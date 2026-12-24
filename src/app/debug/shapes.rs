//! v1.14 Track 9: the shapes debug entries draw in the world: hitboxes
//! (`EntityHitboxDebugRenderer`), chunk borders (`ChunkBorderRenderer`) and
//! the crosshair of three axes (`GameRenderer.render3dCrosshair`). Only the
//! keyboard player's view draws them, as its screen has the debug keys.

use glam::{DVec3, Mat4, Vec3};

use super::entries::Entry;
use crate::app::Game;
use crate::render::debug_lines::Lines;
use crate::simulation::effects::Effect;
use crate::world::World;
use voxelcraft::commands::riding::Camera;
use voxelcraft::entity::Entities;
use voxelcraft::entity::draw_distance::{DrawDistance, box_size};
use voxelcraft::entity::minecart::riding_offset;
use voxelcraft::entity::targets::Key;
use voxelcraft::rules::GameMode;
use voxelcraft::spectating::player_box;

const WHITE: u32 = 0xFFFF_FFFF;
const RED: u32 = 0xFFFF_0000;
const YELLOW: u32 = 0xFFFF_FF00;
const BLUE: u32 = 0xFF00_00FF;
/// `ARGB.colorFromFloat(1.0F, 0.25F, 1.0F, 0.0F)`.
const DRAGON_PART: u32 = 0xFF3F_FF00;

/// `ChunkBorderRenderer`'s colours and widths.
const CELL: u32 = 0xFF00_9B9B;
const MAJOR: u32 = 0xFF3F_3FFF;
const NEIGHBOUR: u32 = 0x7FFF_0000;
const THIN: f32 = 1.0;
const THICK: f32 = 4.0;

/// One entity as the hitboxes show it: where it is drawn, its box there,
/// and for a living one its eyes.
struct Shape {
    pos: DVec3,
    min: DVec3,
    max: DVec3,
    eye: f64,
    living: bool,
    /// `getViewVector`.
    look: DVec3,
    /// The place it sits at (`getPassengerRidingPosition`).
    seat: Option<DVec3>,
}

/// The way Java's yaw and pitch look, in degrees.
pub(in crate::app) fn looking([yaw, pitch]: [f64; 2]) -> DVec3 {
    let (yaw, pitch) = (yaw.to_radians(), pitch.to_radians());
    DVec3::new(-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos())
}

fn hitbox(lines: &mut Lines, s: &Shape) {
    lines.cuboid(s.min, s.max, WHITE);
    lines.point(s.pos, WHITE, 2.0);
    if let Some(seat) = s.seat {
        let half = (s.max.x - s.min.x).min(0.98) / 2.0;
        let side = DVec3::new(half, 0.0, half);
        lines.cuboid(seat - side, seat + side + DVec3::Y * 0.0625, YELLOW);
    }
    if s.living {
        let at = s.min.y + s.eye;
        let min = DVec3::new(s.min.x, at - 0.01, s.min.z);
        lines.cuboid(min, DVec3::new(s.max.x, at + 0.01, s.max.z), RED);
    }
    let eyes = s.pos + DVec3::Y * s.eye;
    lines.arrow(eyes, eyes + s.look * 2.0, BLUE);
}

/// Every entity but the players, `alpha` of the way through its tick.
#[allow(clippy::too_many_arguments)]
fn entity_hitboxes(
    world: &World,
    e: &Entities,
    draw: &DrawDistance,
    camera: DVec3,
    alpha: f64,
    own: Option<Key>,
    lines: &mut Lines,
) {
    let seen = |min: DVec3, max: DVec3| {
        let size = max - min;
        draw.renders((min + max) / 2.0 - camera, box_size(size.x, size.y, size.z))
    };
    for key in e.targets().filter(|&k| Some(k) != own) {
        // A marker exists only on the server, even in single player.
        if let Key::Display(i) = key
            && e.displays[i].kind() == voxelcraft::entity::display::Kind::Marker
        {
            continue;
        }
        let Some(at) = e.seen_placement(key) else { continue };
        if !seen(at.aabb.0, at.aabb.1) {
            continue;
        }
        let mut shape = Shape {
            pos: at.pos,
            min: at.aabb.0,
            max: at.aabb.1,
            eye: at.eye_height,
            living: false,
            look: looking(at.rotation),
            seat: None,
        };
        match key {
            Key::Mob(i) => {
                let m = &e.mobs[i];
                if m.effects.has(Effect::Invisibility) || m.trader.as_ref().is_some_and(|t| t.invisible) {
                    continue;
                }
                shape.look =
                    looking(voxelcraft::spectating::view_rotation(world, e, key, alpha as f32).unwrap_or(at.rotation));
                shape.living = true;
                shape.seat = m.riding.map(|_| m.pos - DVec3::Y * riding_offset(m.kind));
            }
            Key::Decor(i) => shape.living = e.decor[i].kind == voxelcraft::entity::decor::Kind::Stand,
            Key::Dragon => shape.living = true,
            _ => {}
        }
        let offset = if let Key::Display(i) = key {
            let (pos, rotation) = e.displays[i].location(alpha);
            shape.look = looking(rotation);
            pos - at.pos
        } else {
            let before = voxelcraft::spectating::place_before(world, e, key).unwrap_or(at.pos);
            (before - at.pos) * (1.0 - alpha)
        };
        for p in [&mut shape.pos, &mut shape.min, &mut shape.max].into_iter().chain(&mut shape.seat) {
            *p += offset;
        }
        hitbox(lines, &shape);
    }
    let fought = e.fight.as_ref().and_then(|f| f.dragon.as_ref());
    for dragon in fought.into_iter().chain(e.wild_dragons.dragons.iter().map(|w| &w.dragon)) {
        let offset = (dragon.previous_pos - dragon.pos) * (1.0 - alpha);
        for &(_, min, max) in dragon.parts() {
            lines.cuboid(min + offset, max + offset, DRAGON_PART);
        }
    }
    // What a selector can't name is still an entity with a box: Java's
    // `EntityTypes` widths, all of them cubes.
    let mut thrown = |previous: DVec3, pos: DVec3, size: f64| {
        let pos = previous.lerp(pos, alpha);
        let half = DVec3::new(size / 2.0, 0.0, size / 2.0);
        let (min, max) = (pos - half, pos + half + DVec3::Y * size);
        if seen(min, max) {
            let look = (pos - previous).normalize_or(DVec3::Z);
            hitbox(lines, &Shape { pos, min, max, eye: size * 0.85, living: false, look, seat: None });
        }
    };
    e.pearls.iter().for_each(|p| thrown(p.previous_pos, p.pos, 0.25));
    e.potions.iter().for_each(|p| thrown(p.previous_pos, p.pos, 0.25));
    e.thrown.iter().for_each(|p| thrown(p.previous_pos, p.pos, 0.25));
    e.bobbers.iter().for_each(|p| thrown(p.previous_pos, p.pos, 0.25));
    e.eyes.iter().for_each(|p| thrown(p.previous_pos, p.pos, 0.25));
    e.fireworks.iter().for_each(|p| thrown(p.previous_pos, p.pos, 0.25));
    e.fireballs.iter().for_each(|p| thrown(p.previous_pos, p.pos, if p.large { 1.0 } else { 0.3125 }));
    e.wither_skulls.iter().for_each(|p| thrown(p.previous_pos, p.pos, 0.3125));
}

/// The borders of the chunk the player stands in and its neighbours'
/// corners, from the bottom of the world to its top.
fn chunk_borders(player: DVec3, min_y: i32, max_y: i32, lines: &mut Lines) {
    let at = player.floor().as_ivec3();
    let (x0, z0) = (f64::from(at.x & !15), f64::from(at.z & !15));
    let (bottom, top) = (f64::from(min_y), f64::from(max_y));
    let upright = |lines: &mut Lines, x: i32, z: i32, argb: u32, width: f32| {
        let foot = DVec3::new(x0 + f64::from(x), bottom, z0 + f64::from(z));
        lines.line(foot, foot.with_y(top), argb, width);
    };
    let ring = |lines: &mut Lines, y: i32, argb: u32, width: f32| {
        let corner = |x: f64, z: f64| DVec3::new(x0 + x, f64::from(y), z0 + z);
        let corners = [corner(0.0, 0.0), corner(0.0, 16.0), corner(16.0, 16.0), corner(16.0, 0.0)];
        for i in 0..4 {
            lines.line(corners[i], corners[(i + 1) % 4], argb, width);
        }
    };
    for x in (-16..=32).step_by(16) {
        for z in (-16..=32).step_by(16) {
            upright(lines, x, z, NEIGHBOUR, THICK);
        }
    }
    for i in (2..16).step_by(2) {
        let argb = if i % 4 == 0 { CELL } else { YELLOW };
        for (x, z) in [(i, 0), (i, 16), (0, i), (16, i)] {
            upright(lines, x, z, argb, THIN);
        }
    }
    for y in (min_y..=max_y).step_by(2) {
        ring(lines, y, if y % 8 == 0 { CELL } else { YELLOW }, THIN);
    }
    for (x, z) in [(0, 0), (0, 16), (16, 0), (16, 16)] {
        upright(lines, x, z, MAJOR, THICK);
    }
    let section = DVec3::new(x0, f64::from(at.y & !15), z0);
    lines.cuboid_on_top(section, section + DVec3::splat(16.0), MAJOR, THIN);
    for y in (min_y..=max_y).step_by(16) {
        ring(lines, y, MAJOR, THICK);
    }
}

/// The world's axes at the middle of the view: X red, Y green, Z blue, on a
/// black edge. `effect` is the view's bobbing, which the crosshair stays
/// out of.
fn axes(camera: DVec3, forward: Vec3, effect: Mat4, gui_scale: f32, lines: &mut Lines) {
    let view = glam::camera::rh::view::look_to_mat4(Vec3::ZERO, forward, Vec3::Y);
    let steady = view.inverse() * effect.inverse() * view;
    let long = 0.01 * gui_scale;
    let at = |p: Vec3| camera + steady.transform_point3(p).as_dvec3();
    let middle = forward.normalize_or_zero();
    for (argb, width) in [([0xFF00_0000; 3], 4.0), ([RED, 0xFF00_FF00, 0xFF7F_7FFF], 2.0)] {
        for (axis, argb) in [Vec3::X, Vec3::Y, Vec3::Z].into_iter().zip(argb) {
            lines.line_on_top(at(middle), at(middle + axis * long), argb, width);
        }
    }
}

impl Game {
    /// `Hud.extractCrosshair`: the debug crosshair takes the place of the
    /// usual one, in first person with the HUD shown.
    pub(in crate::app) fn axes_crosshair(&self) -> bool {
        self.show_hud && self.camera.first_person() && self.debug_shows(Entry::CROSSHAIR_3D)
    }

    /// Hands the keyboard player's view its debug shapes.
    pub(in crate::app) fn draw_debug_shapes(
        &mut self,
        camera: DVec3,
        (forward, effect): (Vec3, Mat4),
        draw: &DrawDistance,
        alpha: f64,
    ) {
        let [boxes, borders] = [Entry::HITBOXES, Entry::CHUNK_BORDERS].map(|e| self.debug_shows(e));
        let axis = self.axes_crosshair();
        let structures = self.session.can_use_game_master_blocks() || self.session.mode == GameMode::Spectator;
        if !(boxes || borders || axis || structures) {
            self.renderer.set_debug_lines(None);
            return;
        }
        let mut lines = std::mem::take(&mut self.debug.lines);
        lines.clear(camera);
        lines.structures(&self.world, &self.session);
        if boxes {
            // The one looked through isn't drawn, nor its box.
            let own = self.camera.first_person().then(|| self.camera_entity()).flatten();
            entity_hitboxes(&self.world, &self.mobs.entities, draw, camera, alpha, own, &mut lines);
            for b in self.world.falling_blocks() {
                let pos = b.previous_pos.lerp(b.pos, alpha) + DVec3::new(0.5, 0.0, 0.5);
                let half = DVec3::new(0.49, 0.0, 0.49);
                let (min, max) = (pos - half, pos + half + DVec3::Y * 0.98);
                if draw.renders(pos - camera, 0.98) {
                    hitbox(&mut lines, &Shape { pos, min, max, eye: 0.833, living: false, look: DVec3::Z, seat: None });
                }
            }
            self.player_hitboxes(camera, draw, alpha, &mut lines);
        }
        if borders {
            let world = &self.world;
            chunk_borders(self.session.player.pos, world.min_y(), world.max_y(), &mut lines);
        }
        if axis {
            axes(camera, forward, effect, self.view_scale(self.renderer.size()), &mut lines);
        }
        self.renderer.set_debug_lines(Some(&lines));
        self.debug.lines = lines;
    }

    /// How many players' boxes this view draws.
    #[cfg(test)]
    pub(in crate::app) fn player_boxes_drawn(&self) -> usize {
        let mut lines = Lines::default();
        let camera = self.session.player.eye();
        lines.clear(camera);
        self.player_hitboxes(camera, &DrawDistance::fog_only(64.0), 1.0, &mut lines);
        // Each has one arrow, a stroke and its four tips.
        lines.solid.iter().filter(|l| l.color == [0, 0, 255, 255]).count() / 5
    }

    fn player_hitboxes(&self, camera: DVec3, draw: &DrawDistance, alpha: f64, lines: &mut Lines) {
        let own_feet = self.rendered_eye - (self.session.player.eye() - self.session.player.pos);
        let own = (!self.camera.first_person()).then_some((&self.session, own_feet));
        // The one looked through isn't drawn, nor its box.
        let through = self.session.camera.filter(|_| self.camera.first_person());
        let others = self.agents.players.values().filter(|b| b.active && through != Some(Camera::Player(b.id)));
        let others = others.map(|b| {
            let s = &b.agent.session;
            (s, b.agent.previous_pos.lerp(s.player.pos, alpha))
        });
        for (s, pos) in own.into_iter().chain(others) {
            if s.mode == GameMode::Spectator || s.vitals.effects.has(Effect::Invisibility) || !s.vitals.visible() {
                continue;
            }
            let (min, max) = player_box(s);
            let offset = pos - s.player.pos;
            if !draw.renders(pos - camera, 1.0) {
                continue;
            }
            hitbox(
                lines,
                &Shape {
                    pos,
                    min: min + offset,
                    max: max + offset,
                    eye: s.player.eye().y - s.player.pos.y,
                    living: true,
                    look: s.player.forward().as_dvec3(),
                    // `Avatar.DEFAULT_VEHICLE_ATTACHMENT`.
                    seat: s.player.vehicle.map(|_| pos + DVec3::Y * 0.6),
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ends(line: &crate::render::debug_lines::Line) -> [Vec3; 2] {
        [Vec3::from(line.start), Vec3::from(line.end)]
    }

    /// `ChunkBorderRenderer.emitGizmos` for a player at 40, 70, -3: the
    /// chunk at 32, -16 and the section from 64 to 80.
    #[test]
    fn chunk_borders_follow_java() {
        let mut lines = Lines::default();
        chunk_borders(DVec3::new(40.0, 70.0, -3.0), -64, 320, &mut lines);
        // 16 corners, 28 posts and 4 posts between them; 193 thin rings and
        // 25 thick ones.
        assert_eq!(lines.solid.len(), 16 + 28 + 4 + (193 + 25) * 4);
        let has = |a: [f32; 3], b: [f32; 3], width: f32| {
            lines.solid.iter().any(|l| ends(l) == [a.into(), b.into()] && l.width == width)
        };
        assert!(has([16.0, -64.0, -32.0], [16.0, 320.0, -32.0], 4.0), "the neighbours' far corner");
        assert!(has([34.0, -64.0, -16.0], [34.0, 320.0, -16.0], 1.0));
        assert!(has([32.0, -62.0, -16.0], [32.0, -62.0, 0.0], 1.0));
        assert!(has([48.0, 320.0, 0.0], [48.0, 320.0, -16.0], 4.0), "the top of the world");
        assert_eq!(lines.on_top.len(), 12);
        let points: Vec<Vec3> = lines.on_top.iter().flat_map(ends).collect();
        let (low, high) = points.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), &p| (a.min(p), b.max(p)));
        assert_eq!((low, high), (Vec3::new(32.0, 64.0, -16.0), Vec3::new(48.0, 80.0, 0.0)));
        // (0, 155, 155) every fourth block, yellow between.
        let colour = |y: f32| lines.solid.iter().find(|l| l.start == [32.0, y, -16.0] && l.end[1] == y).unwrap().color;
        assert!(colour(8.0)[0] == 0 && colour(8.0)[1] == colour(8.0)[2]);
        assert_eq!(colour(2.0), [255, 255, 0, 255]);
    }

    /// `EntityHitboxDebugRenderer.showHitboxes` for a living rider: its box,
    /// its feet, the seat, the eye line and an arrow two blocks long.
    #[test]
    fn a_hitbox_has_javas_parts() {
        let mut lines = Lines::default();
        let pos = DVec3::new(0.5, 64.0, 0.5);
        let half = DVec3::new(0.3, 0.0, 0.3);
        let shape = Shape {
            pos,
            min: pos - half,
            max: pos + half + DVec3::Y * 1.95,
            eye: 1.74,
            living: true,
            look: looking([90.0, 0.0]),
            seat: Some(pos + DVec3::Y * 0.7),
        };
        hitbox(&mut lines, &shape);
        assert_eq!(lines.solid.len(), 12 + 1 + 12 + 12 + 5);
        let blue: Vec<_> = lines.solid.iter().filter(|l| l.color == [0, 0, 255, 255]).collect();
        // Yaw 90 looks west.
        assert!((ends(blue[0])[1] - Vec3::new(-1.5, 65.74, 0.5)).length() < 1e-4);
        assert!((ends(blue[0])[0].distance(ends(blue[0])[1]) - 2.0).abs() < 1e-5);
        let red: Vec<_> = lines.solid.iter().filter(|l| l.color == [255, 0, 0, 255]).collect();
        assert!(red.iter().flat_map(|l| ends(l)).all(|p| (p.y - 65.74).abs() < 0.011));
        // A thing that isn't alive has no eye line.
        let mut still = Lines::default();
        hitbox(&mut still, &Shape { living: false, seat: None, ..shape });
        assert_eq!(still.solid.len(), 12 + 1 + 5);
    }

    /// A mob's arrow is along its head, not its body.
    #[test]
    fn a_mobs_arrow_follows_its_head() {
        let mut e = Entities::new(1);
        e.spawn(voxelcraft::entity::MobKind::Creeper, DVec3::new(0.5, 64.0, 0.5));
        let m = &mut e.mobs[0];
        // The body faces +X (0 here), the head a quarter turn to +Z.
        (m.yaw, m.body_yaw, m.head_yaw) = (0.0, 0.0, std::f32::consts::FRAC_PI_2);
        let mut lines = Lines::default();
        let generator = crate::world::terrain::Generator::new(0);
        let world = World::new_headless(generator.into(), Default::default(), 2);
        let at = DVec3::new(0.5, 65.0, -4.0);
        entity_hitboxes(&world, &e, &DrawDistance::fog_only(64.0), at, 1.0, None, &mut lines);
        let [from, to] = ends(lines.solid.iter().find(|l| l.color == [0, 0, 255, 255]).unwrap());
        assert!((to - from).distance(Vec3::Z * 2.0) < 1e-3, "{from} to {to}");
    }

    /// The debug crosshair stays in the middle while the view bobs, and its
    /// axes are the world's.
    #[test]
    fn the_axes_stay_in_the_middle_of_a_bobbing_view() {
        let forward = Vec3::new(0.6, -0.2, 0.7).normalize();
        let effect = Mat4::from_rotation_z(0.05) * Mat4::from_translation(Vec3::new(0.03, -0.08, 0.0));
        let view = glam::camera::rh::view::look_to_mat4(Vec3::ZERO, forward, Vec3::Y);
        let mut lines = Lines::default();
        let camera = DVec3::new(8.0, 70.0, 8.0);
        lines.clear(camera);
        axes(camera, forward, effect, 3.0, &mut lines);
        assert_eq!(lines.on_top.len(), 6);
        for line in &lines.on_top {
            let [a, b] = ends(line);
            let seen = (effect * view).transform_point3(a);
            assert!(seen.truncate().length() < 1e-4 && (seen.z + 1.0).abs() < 1e-4, "{seen}");
            assert!((a.distance(b) - 0.03).abs() < 1e-5);
        }
        // On top: red X over its black edge.
        assert_eq!(lines.on_top[3].color, [255, 0, 0, 255]);
        let along =
            (view.inverse() * effect * view).transform_vector3(ends(&lines.on_top[3])[1] - ends(&lines.on_top[3])[0]);
        assert!(along.normalize().distance(Vec3::X) < 1e-3, "{along}");
    }

    /// `EntityHitboxDebugRenderer` draws `getBoundingBox` and `getEyeHeight`
    /// as the client has them: a polar bear's rise as it rears.
    #[test]
    fn a_rearing_polar_bears_box_rises_with_it() {
        let generator = crate::world::terrain::Generator::new(0);
        let world = World::new_headless(generator.into(), Default::default(), 2);
        let mut e = Entities::new(1);
        e.spawn(voxelcraft::entity::MobKind::PolarBear, DVec3::new(0.5, 64.0, 0.5));
        let tops = |e: &Entities| {
            let mut lines = Lines::default();
            let (draw, at) = (DrawDistance::fog_only(64.0), DVec3::new(0.5, 65.0, -4.0));
            entity_hitboxes(&world, e, &draw, at, 1.0, None, &mut lines);
            let top = |argb: [u8; 4]| {
                let of = lines.solid.iter().filter(|l| l.color == argb).flat_map(ends);
                of.map(|p| p.y).fold(f32::MIN, f32::max)
            };
            [top([255; 4]), top([255, 0, 0, 255])]
        };
        let [head, eyes] = tops(&e);
        assert!((head - 65.4).abs() < 1e-3, "{head}");
        e.mobs[0].polar_bear.as_mut().unwrap().animation = 6.0;
        let [up, eyes_up] = tops(&e);
        assert!((up - 66.8).abs() < 1e-3, "{up}");
        assert!((eyes_up - 0.01 - 64.0 - 2.0 * (eyes - 0.01 - 64.0)).abs() < 1e-3, "{eyes} then {eyes_up}");
    }
}
