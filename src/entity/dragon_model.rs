//! Drawing the End fight: the Ender Dragon's box model (after Java's
//! `DragonModel`, with a neck and tail that trail its recent turns and
//! climbs), End crystals, their healing beams, dragon fireballs
//! of breath.

use std::f32::consts::PI;

use glam::{DVec3, Quat, Vec3};

use super::crystal::Crystals;
use super::dragon::{Dragon, DragonFireball, Fight, Phase, Wild};
use super::model::{Cuboid, EntityMesh, EntityVertex, Rgb, cube, push_cuboid};

const SCALE: Rgb = [30, 26, 36];
const BELLY: Rgb = [44, 38, 52];
const SPINE: Rgb = [70, 64, 78];
const MEMBRANE: Rgb = [52, 44, 62];
const EYE: Rgb = [214, 80, 255];

const BODY: &[Cuboid] = &[
    cube([-12.0, 12.0, -32.0], [12.0, 36.0, 32.0], SCALE, 26),
    cube([-11.0, 11.0, -28.0], [11.0, 12.0, 28.0], BELLY, 20),
    cube([-1.0, 36.0, -24.0], [1.0, 42.0, -12.0], SPINE, 16),
    cube([-1.0, 36.0, -6.0], [1.0, 42.0, 6.0], SPINE, 16),
    cube([-1.0, 36.0, 12.0], [1.0, 42.0, 24.0], SPINE, 16),
];
/// One neck or tail segment, centred on its pivot.
const SEGMENT: &[Cuboid] =
    &[cube([-5.0, -5.0, -5.0], [5.0, 5.0, 5.0], SCALE, 26), cube([-1.0, 5.0, -3.0], [1.0, 9.0, 3.0], SPINE, 16)];
/// The head, from where the neck joins it, facing +Z.
const HEAD: &[Cuboid] = &[
    cube([-8.0, -8.0, -2.0], [8.0, 8.0, 14.0], SCALE, 26),
    cube([-6.0, -4.0, 14.0], [6.0, 1.0, 30.0], SCALE, 26),
    cube([-5.0, 1.0, 26.0], [-3.0, 3.0, 30.0], SPINE, 10),
    cube([3.0, 1.0, 26.0], [5.0, 3.0, 30.0], SPINE, 10),
    cube([-5.0, 8.0, 2.0], [-3.0, 12.0, 8.0], SPINE, 16),
    cube([3.0, 8.0, 2.0], [5.0, 12.0, 8.0], SPINE, 16),
];
static EYES: &[Cuboid] =
    &[cube([-8.1, 0.0, 8.0], [-7.9, 2.0, 12.0], EYE, 0), cube([7.9, 0.0, 8.0], [8.1, 2.0, 12.0], EYE, 0)];
const JAW: &[Cuboid] = &[cube([-6.0, -4.0, 0.0], [6.0, 0.0, 16.0], BELLY, 24)];
const WING_R: &[Cuboid] =
    &[cube([0.0, -4.0, -4.0], [56.0, 4.0, 4.0], SCALE, 26), cube([0.0, -0.5, -56.0], [56.0, 0.5, 2.0], MEMBRANE, 30)];
const WING_L: &[Cuboid] =
    &[cube([-56.0, -4.0, -4.0], [0.0, 4.0, 4.0], SCALE, 26), cube([-56.0, -0.5, -56.0], [0.0, 0.5, 2.0], MEMBRANE, 30)];
const TIP_R: &[Cuboid] =
    &[cube([0.0, -2.0, -2.0], [56.0, 2.0, 2.0], SCALE, 26), cube([0.0, -0.5, -56.0], [56.0, 0.5, 0.0], MEMBRANE, 30)];
const TIP_L: &[Cuboid] =
    &[cube([-56.0, -2.0, -2.0], [0.0, 2.0, 2.0], SCALE, 26), cube([-56.0, -0.5, -56.0], [0.0, 0.5, 0.0], MEMBRANE, 30)];
const FRONT_LEG: &[Cuboid] =
    &[cube([-4.0, -22.0, -4.0], [4.0, 2.0, 4.0], SCALE, 26), cube([-4.0, -26.0, -4.0], [4.0, -22.0, 10.0], SCALE, 26)];
const REAR_LEG: &[Cuboid] =
    &[cube([-7.0, -30.0, -7.0], [7.0, 4.0, 7.0], SCALE, 26), cube([-8.0, -36.0, -8.0], [8.0, -30.0, 14.0], SCALE, 26)];

/// v0.16 Track G: End crystals in any dimension, their bedrock plates and
/// their beams (the respawn ritual's, `EndCrystalRenderer`).
pub fn build_crystals(crystals: &Crystals, camera: DVec3, time: f32, alpha: f64, out: &mut EntityMesh) {
    for c in &crystals.list {
        let center = crystal_center(c, alpha);
        crystal(out, (center - camera).as_vec3(), c.age as f32 + alpha as f32, c.id as usize);
        if c.show_bottom {
            plate(out, (c.pos - camera).as_vec3());
        }
        if let Some(to) = c.beam {
            let to = to.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            beam(out, (center - camera).as_vec3(), (to - camera).as_vec3(), time);
        }
    }
}

/// `EndCrystalModel`'s base: a bedrock-grey slab under a pillar crystal.
fn plate(out: &mut EntityMesh, rel: Vec3) {
    let base = cube([-6.0, 0.0, -6.0], [6.0, 4.0, 6.0], [62, 60, 64], 20);
    push_cuboid(out, &base, &|v: Vec3| rel + v / 16.0, Quat::IDENTITY, ([200, 0, 0, 255], 0), ([0.0; 3], 0.0), 0.0);
}

/// Healing beams, the dragon, its fireballs and breath.
pub fn build_fight(fight: &Fight, crystals: &Crystals, camera: DVec3, time: f32, alpha: f64, out: &mut EntityMesh) {
    if let Some(d) = &fight.dragon {
        build_dragon(d, crystals, camera, time, alpha, out);
    }
    build_fireballs(&fight.fireballs, camera, time, alpha, out);
    build_gateway_beams(fight, camera, time, out);
}

/// v1.0 gap Track 4: End gateway beams (`TheEndGatewayRenderer`), drawn
/// within the renderer's view distance of 256 blocks. v1.0 second gap
/// round R8b: Java's textured beam (`BeaconRenderer.submitBeaconBeam`
/// with `end_gateway_beam`, solid radius 0.15 and glow 0.175), magenta
/// while the gateway spawns and purple while it cools down, from `height`
/// below the block to `height` above it.
fn build_gateway_beams(fight: &Fight, camera: DVec3, time: f32, out: &mut EntityMesh) {
    use crate::color::DyeColor;
    const VIEW: f64 = 256.0;
    let top = crate::world::terrain::Dimension::End.max_y();
    let partial = fight.partial_tick();
    // `Math.floorMod(gameTime, 40) + partialTicks`, from the frame clock.
    let animation = (time * 20.0).rem_euclid(40.0);
    for g in &fight.gateway_entities.list {
        let Some((scale, height, spawning)) = g.beam(partial, top) else { continue };
        let base = g.pos.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        if (base - camera).length_squared() > VIEW * VIEW {
            continue;
        }
        let color = if spawning { DyeColor::Magenta.rgb() } else { DyeColor::Purple.rgb() };
        let beam = TexturedBeam {
            layer: crate::world::end_blocks::GATEWAY_BEAM_TEX,
            scale,
            animation,
            start: -height,
            height: height * 2,
            color,
            solid_radius: 0.15,
            glow_radius: 0.175,
        };
        beam.push((base - camera).as_vec3(), out);
    }
}

/// v1.0 second gap round R8b: `BeaconRenderer.submitBeaconBeam`: a solid
/// beam (four quads round a square of half-diagonal `solid_radius`, turned
/// `animation * 2.25 - 45` degrees) and a glow (a square of half-side
/// `glow_radius` that doesn't turn, at alpha 32), both textured with the
/// beam texture scrolling along the beam, tinted `color` and at full
/// brightness, from `start` to `start + height` blocks above the base.
pub(crate) struct TexturedBeam {
    pub layer: u16,
    pub scale: f32,
    /// `animationTime`: game ticks modulo 40 with the partial tick.
    pub animation: f32,
    pub start: i32,
    pub height: i32,
    pub color: [u8; 3],
    pub solid_radius: f32,
    pub glow_radius: f32,
}

impl TexturedBeam {
    /// Pushes the beam whose base centre is `rel` (camera-relative): the
    /// solid quads with the opaque triangles, the glow with the blended ones.
    pub(crate) fn push(&self, rel: Vec3, out: &mut EntityMesh) {
        let frac = |x: f32| x - x.floor();
        let end = self.start + self.height;
        let scroll = if self.height < 0 { self.animation } else { -self.animation };
        let v_off = frac(scroll * 0.2 - (scroll * 0.1).floor());
        let spin = Quat::from_rotation_y((self.animation * 2.25 - 45.0).to_radians());
        let r = self.solid_radius;
        let vv2 = -1.0 + v_off;
        let vv1 = self.height as f32 * self.scale * (0.5 / r) + vv2;
        let solid = [(0.0, r), (r, 0.0), (-r, 0.0), (0.0, -r)];
        let [r0, g0, b0] = self.color;
        let place = |x: f32, y: i32, z: f32, rot: Quat| rel + rot * Vec3::new(x, y as f32, z);
        let quads = |c: [(f32, f32); 4]| {
            // `renderPart`: wn to en, es to ws, en to es, ws to wn.
            let [wn, en, ws, es] = c;
            [(wn, en), (es, ws), (en, es), (ws, wn)]
        };
        let emit = |list: &mut Vec<EntityVertex>, c: [(f32, f32); 4], rot: Quat, vv1: f32, material: u8, alpha: u8| {
            for (a, b) in quads(c) {
                // `renderQuad`: a at the top and bottom, then b at the
                // bottom and top, as one quad (two triangles).
                let corners = [
                    (place(a.0, end, a.1, rot), [1.0, vv1]),
                    (place(a.0, self.start, a.1, rot), [1.0, vv2]),
                    (place(b.0, self.start, b.1, rot), [0.0, vv2]),
                    (place(b.0, end, b.1, rot), [0.0, vv1]),
                ];
                for i in [0, 1, 2, 0, 2, 3] {
                    let (pos, uv) = corners[i];
                    list.push(EntityVertex {
                        pos: pos.to_array(),
                        uv,
                        color: [r0, g0, b0, alpha],
                        // Full brightness (light 15728880): emissive.
                        light: [255, 255, 0, 255],
                        torch: [255, material, self.layer as u8, (self.layer >> 8) as u8],
                    });
                }
            }
        };
        // The solid beam: the block atlas (material 10: material 2 fogged
        // by each fragment's depth, as the glow is), opaque.
        emit(out, solid, spin, vv1, 10, 255);
        // The glow: material 8, blended at `ARGB.color(32, color)`.
        let g = self.glow_radius;
        let glow = [(-g, -g), (g, -g), (-g, g), (g, g)];
        let vv1 = self.height as f32 * self.scale + vv2;
        emit(out.translucent_mut(), glow, Quat::IDENTITY, vv1, 8, 32);
    }
}

/// v1.0 Track 7: the dragons no fight owns, drawn like the fight's.
pub fn build_wild(wild: &Wild, crystals: &Crystals, camera: DVec3, time: f32, alpha: f64, out: &mut EntityMesh) {
    for w in &wild.dragons {
        build_dragon(&w.dragon, crystals, camera, time, alpha, out);
    }
    build_fireballs(&wild.fireballs, camera, time, alpha, out);
}

/// One dragon and the beam of the crystal healing it.
fn build_dragon(d: &Dragon, crystals: &Crystals, camera: DVec3, time: f32, alpha: f64, out: &mut EntityMesh) {
    let pos = d.previous_pos.lerp(d.pos, alpha);
    if let Some(c) = d.healer.and_then(|id| crystals.get(id)) {
        let from = (crystal_center(c, alpha) - camera).as_vec3();
        let to = (pos + DVec3::Y * 1.5 - camera).as_vec3();
        beam(out, from, to, time);
    }
    dragon(out, d, (pos - camera).as_vec3(), alpha as f32);
}

fn build_fireballs(fireballs: &[DragonFireball], camera: DVec3, time: f32, alpha: f64, out: &mut EntityMesh) {
    let glow = ([230, 0, 0, 255], 0);
    for f in fireballs {
        let rel = (f.previous_pos.lerp(f.pos, alpha) - camera).as_vec3();
        let rot =
            Quat::from_rotation_arc(Vec3::Z, f.heading().normalize_or(Vec3::Z)) * Quat::from_rotation_z(time * 6.0);
        for (j, c) in [
            cube([-3.0; 3], [3.0; 3], [150, 40, 200], 60),
            cube([-2.0, -2.0, -4.0], [2.0, 2.0, 4.0], [240, 160, 255], 30),
        ]
        .iter()
        .enumerate()
        {
            push_cuboid(out, c, &|v: Vec3| rel + rot * v / 16.0, rot, glow, ([0.0; 3], 0.0), j as f32);
        }
    }
}

fn crystal_center(c: &super::crystal::Crystal, alpha: f64) -> DVec3 {
    // Java's bob: up and down by about half a block.
    let t = c.age as f64 + alpha;
    let b = (t * 0.2).sin() / 2.0 + 0.5;
    c.pos + DVec3::Y * (0.9 + (b * b + b) * 0.4)
}

/// Twelve thin bars outlining a cube of half-size `h`.
fn frame(h: f32, color: Rgb) -> [Cuboid; 12] {
    let t = 0.6;
    let bar = |axis: usize, a: f32, b: f32| {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut min = [0.0; 3];
        let mut max = [0.0; 3];
        min[axis] = -h;
        max[axis] = h;
        min[u] = a - t;
        max[u] = a + t;
        min[v] = b - t;
        max[v] = b + t;
        cube(min, max, color, 0)
    };
    let mut out = std::array::from_fn(|_| cube([0.0; 3], [0.0; 3], color, 0));
    let mut i = 0;
    for axis in 0..3 {
        for (a, b) in [(-h, -h), (h, -h), (-h, h), (h, h)] {
            out[i] = bar(axis, a, b);
            i += 1;
        }
    }
    out
}

/// A pink core inside two glassy frames turning on tilted axes.
fn crystal(out: &mut EntityMesh, rel: Vec3, t: f32, seed: usize) {
    let spin = (t * 3.0).to_radians();
    let tilt = Vec3::new(1.0, 1.0, 0.0).normalize();
    let outer = Quat::from_rotation_y(spin) * Quat::from_axis_angle(tilt, PI / 3.0);
    let inner = outer * Quat::from_axis_angle(tilt, spin * 1.6);
    let core = inner * Quat::from_axis_angle(tilt, spin * 1.6);
    let glow = ([230, 0, 0, 255], 0);
    let none = ([0.0; 3], 0.0);
    for (rot, cubes) in [(outer, frame(6.5, [236, 226, 255])), (inner, frame(4.8, [222, 200, 250]))] {
        for (j, c) in cubes.iter().enumerate() {
            push_cuboid(out, c, &|v: Vec3| rel + rot * v / 16.0, rot, glow, none, (seed * 31 + j) as f32);
        }
    }
    let c = cube([-2.8; 3], [2.8; 3], [226, 96, 210], 70);
    push_cuboid(out, &c, &|v: Vec3| rel + core * v / 16.0, core, glow, none, seed as f32);
}

/// The healing beam from a crystal to the dragon.
fn beam(out: &mut EntityMesh, from: Vec3, to: Vec3, time: f32) {
    let d = to - from;
    let len = d.length() * 16.0;
    let rot = Quat::from_rotation_arc(Vec3::Z, d.normalize_or(Vec3::Z)) * Quat::from_rotation_z(time * 2.0);
    let c = cube([-0.7, -0.7, 0.0], [0.7, 0.7, len], [250, 210, 255], 90);
    push_cuboid(out, &c, &|v: Vec3| from + rot * v / 16.0, rot, ([230, 0, 0, 255], 0), ([0.0; 3], 0.0), time);
}

fn hash(a: u32, b: u32) -> u32 {
    let mut h = a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 12)
}

/// A part of the dragon placed in model space.
struct Placed {
    boxes: &'static [Cuboid],
    pivot: Vec3,
    rot: Quat,
}

/// Unit direction of a segment chain step: `yaw` turns it about Y from
/// `forward`, `pitch` raises it.
fn step(forward: f32, yaw: f32, pitch: f32) -> Vec3 {
    Vec3::new(yaw.sin() * pitch.cos() * forward, pitch.sin(), yaw.cos() * pitch.cos() * forward)
}

fn dragon(out: &mut EntityMesh, d: &Dragon, rel: Vec3, alpha: f32) {
    let flap = (d.previous_flap + (d.flap - d.previous_flap) * alpha) * std::f32::consts::TAU;
    // Like Java, the whole model turns with the yaw of seven ticks ago, and
    // the neck and tail bend toward newer and older headings.
    let lerp_yaw = |older: (f32, f64), newer: (f32, f64)| older.0 + wrap(newer.0 - older.0) * alpha;
    let body_yaw = lerp_yaw(d.latency(8), d.latency(7));
    let reference = d.latency(6);
    let climb = ((d.latency(5).1 - d.latency(10).1) as f32 * 10.0).to_radians().clamp(-0.8, 0.8);
    let sitting = d.phase.sitting();
    let body = Quat::from_rotation_y(PI - body_yaw.to_radians()) * Quat::from_rotation_x(-climb);
    let mut parts = vec![Placed { boxes: BODY, pivot: Vec3::ZERO, rot: Quat::IDENTITY }];

    // Neck forward from the chest, then the head.
    let offset = |sample: (f32, f64), extra: f32| {
        let yaw = -(wrap(sample.0 - reference.0) * 1.5).to_radians();
        let pitch = ((sample.1 - reference.1) as f32 * 7.5).to_radians().clamp(-0.9, 0.9) + extra;
        (yaw, pitch)
    };
    let mut at = Vec3::new(0.0, 28.0, 32.0);
    let droop = if sitting { -0.18 } else { 0.0 };
    for i in 0..5 {
        let (yaw, pitch) = offset(d.latency(5 - i), (i as f32 * 0.45 + flap).cos() * 0.05 + droop);
        let dir = step(1.0, yaw, pitch);
        parts.push(Placed { boxes: SEGMENT, pivot: at + dir * 5.0, rot: Quat::from_rotation_y(yaw) });
        at += dir * 10.0;
    }
    let (yaw, pitch) = offset(d.latency(0), droop * 2.0);
    let head = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-pitch);
    parts.push(Placed { boxes: HEAD, pivot: at, rot: head });
    parts.push(Placed { boxes: EYES, pivot: at, rot: head });
    let jaw = (flap.sin() + 1.0) * 0.12
        + if d.phase == Phase::SittingFlaming || d.phase == Phase::SittingAttacking { 0.45 } else { 0.0 };
    parts.push(Placed {
        boxes: JAW,
        pivot: at + head * Vec3::new(0.0, -4.0, 14.0),
        rot: head * Quat::from_rotation_x(jaw),
    });

    // Tail back from the rump, swinging with older headings.
    let mut at = Vec3::new(0.0, 26.0, -32.0);
    for i in 0..12 {
        let sample = d.latency(12 + i);
        let sway = (i as f32 * 0.45 + flap).sin() * 0.05;
        let yaw = -(wrap(sample.0 - reference.0) * 1.5).to_radians();
        let pitch = ((sample.1 - reference.1) as f32 * 7.5).to_radians().clamp(-0.9, 0.9) + sway - 0.03;
        let dir = step(-1.0, yaw, pitch);
        parts.push(Placed { boxes: SEGMENT, pivot: at + dir * 5.0, rot: Quat::from_rotation_y(yaw) });
        at += dir * 10.0;
    }

    // Wings: beat up and down, the tips lagging behind.
    let lift = (flap.sin() + 0.125) * 0.8;
    let tip = -(((flap + 2.0).sin() + 0.5) * 0.75);
    for side in [1.0f32, -1.0] {
        let wing = Quat::from_rotation_y(0.25 * side) * Quat::from_rotation_z(lift * side);
        let pivot = Vec3::new(12.0 * side, 32.0, 20.0);
        let (bone, end) = if side > 0.0 { (WING_R, TIP_R) } else { (WING_L, TIP_L) };
        parts.push(Placed { boxes: bone, pivot, rot: wing });
        parts.push(Placed {
            boxes: end,
            pivot: pivot + wing * Vec3::new(56.0 * side, 0.0, 0.0),
            rot: wing * Quat::from_rotation_z(tip * side),
        });
        // Legs tucked back in flight, lowered when perched.
        let tuck = if sitting { 0.2 } else { 1.0 };
        parts.push(Placed {
            boxes: FRONT_LEG,
            pivot: Vec3::new(12.0 * side, 16.0, 20.0),
            rot: Quat::from_rotation_x(tuck),
        });
        parts.push(Placed {
            boxes: REAR_LEG,
            pivot: Vec3::new(16.0 * side, 18.0, -22.0),
            rot: Quat::from_rotation_x(tuck * 0.8),
        });
    }

    let hurt = if d.phase == Phase::Dying { 0.0 } else { d.hurt / 0.5 };
    let light = [230, 0, (hurt.clamp(0.0, 1.0) * 255.0) as u8, 0];
    // Dying, it fades toward the light pouring out of it.
    let death = d.death_ticks as f32 / super::dragon::DEATH_TICKS as f32;
    let tint = ([255.0, 230.0, 255.0], death * 0.6);
    for (pi, p) in parts.iter().enumerate() {
        let rot = body * p.rot;
        let xf = |v: Vec3| rel + body * (p.pivot + p.rot * v) / 16.0;
        let glow = std::ptr::eq(p.boxes, EYES);
        let l = if glow { [light[0], 0, light[2], 255] } else { light };
        for (ci, c) in p.boxes.iter().enumerate() {
            push_cuboid(out, c, &xf, rot, (l, 0), if glow { ([0.0; 3], 0.0) } else { tint }, (pi * 8 + ci) as f32);
        }
    }
    // The rays come with `tickDeath`, not the flight to the portal before it.
    if d.phase == Phase::Dying && d.health <= 0.0 {
        rays(out, rel + Vec3::Y * 1.5, death);
    }
}

/// Java's death rays: more and longer as the death goes on.
fn rays(out: &mut EntityMesh, center: Vec3, t: f32) {
    let count = ((t + t * t) / 2.0 * 60.0) as u32;
    let fade = if t > 0.8 { (1.0 - t) / 0.2 } else { 1.0 };
    for i in 0..count {
        let h = hash(i, 0xD2A6);
        let a = (h & 0x3FF) as f32 / 1023.0 * std::f32::consts::TAU;
        let b = ((h >> 10) & 0x3FF) as f32 / 1023.0 * 2.0 - 1.0;
        let dir = Vec3::new(a.cos() * (1.0 - b * b).sqrt(), b, a.sin() * (1.0 - b * b).sqrt());
        let len = ((h >> 20) % 20) as f32 + 5.0 + t * 10.0;
        let width = (((h >> 25) % 3) as f32 + 1.0 + t * 2.0) * 0.6;
        let rot = Quat::from_rotation_arc(Vec3::Z, dir) * Quat::from_rotation_z(t * 40.0 + i as f32);
        let color = [255, (220.0 + 35.0 * fade) as u8, 255];
        let c = cube([-width, -width, 0.0], [width, width, len * 16.0 * fade.max(0.3)], color, 0);
        push_cuboid(out, &c, &|v: Vec3| center + rot * v / 16.0, rot, ([255, 255, 0, 255], 0), ([0.0; 3], 0.0), 0.0);
    }
}

fn wrap(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.0 second gap round R8c: the whole path from the fight's gateway
    /// list to the entity mesh: a gateway at age 100 (spawning) puts the
    /// beam's quads in the level's mesh, at the beam's layer; one past its
    /// spawn beam and not cooling down puts none.
    #[test]
    fn a_spawning_gateway_puts_its_beam_in_the_level_mesh() {
        let end = crate::world::end::EndGen::new(5);
        let mut e = crate::entity::Entities::new(1);
        let mut fight = Fight::new(&end);
        fight.dragon = None;
        fight.gateway_entities.placed(glam::IVec3::new(80, 70, 8));
        fight.gateway_entities.list[0].age = 100;
        e.fight = Some(fight);
        let layer = crate::world::end_blocks::GATEWAY_BEAM_TEX;
        let beams = |e: &mut crate::entity::Entities| {
            let mesh = e.mesh(&Default::default(), DVec3::new(72.5, 66.0, 8.5), Vec3::X, 64.0, 0.0, 0.5);
            let layer_of = |v: &EntityVertex| u16::from(v.torch[2]) | u16::from(v.torch[3]) << 8;
            mesh.iter().chain(mesh.translucent()).filter(|v| layer_of(v) == layer && v.torch[1] != 0).count()
        };
        assert_eq!(beams(&mut e), 48, "the solid and glow quads");
        e.fight.as_mut().unwrap().gateway_entities.list[0].age = 400;
        assert_eq!(beams(&mut e), 0);
    }

    /// v1.0 second gap round R8b: the gateway beam is
    /// `BeaconRenderer.submitBeaconBeam`'s: four solid quads round a square
    /// of half-diagonal 0.15 turned `animationTime * 2.25 - 45` degrees, in
    /// the block atlas at the gateway beam's layer and opaque; four glow
    /// quads round a 0.35 square that doesn't turn, blended at alpha 32;
    /// both from `start` to `start + height`, the texture scrolled by
    /// `frac(scroll * 0.2 - floor(scroll * 0.1))` and stretched by
    /// `height * scale * (0.5 / radius)` (the glow by `height * scale`).
    #[test]
    fn the_gateway_beam_is_javas_textured_beam() {
        let layer = crate::world::end_blocks::GATEWAY_BEAM_TEX;
        let beam = TexturedBeam {
            layer,
            scale: 0.5,
            animation: 20.0,
            start: -10,
            height: 20,
            color: [10, 20, 30],
            solid_radius: 0.15,
            glow_radius: 0.175,
        };
        let mut out = EntityMesh::default();
        beam.push(Vec3::ZERO, &mut out);
        let (solid, glow) = (&out[..], out.translucent());
        assert_eq!((solid.len(), glow.len()), (24, 24));
        let layer_of = |v: &EntityVertex| u16::from(v.torch[2]) | u16::from(v.torch[3]) << 8;
        assert!(solid.iter().all(|v| v.torch[1] == 10 && layer_of(v) == layer && v.color == [10, 20, 30, 255]));
        assert!(glow.iter().all(|v| v.torch[1] == 8 && layer_of(v) == layer && v.color == [10, 20, 30, 32]));
        assert!(solid.iter().chain(glow).all(|v| v.light[3] == 255), "full brightness");
        assert!(solid.iter().chain(glow).all(|v| v.pos[1] == -10.0 || v.pos[1] == 10.0));
        // Turned 20 * 2.25 - 45 = 0 degrees: the solid corners sit on the axes.
        for v in solid {
            let r = Vec3::new(v.pos[0], 0.0, v.pos[2]).length();
            assert!((r - 0.15).abs() < 1e-6 && (v.pos[0].abs() < 1e-6 || v.pos[2].abs() < 1e-6), "{:?}", v.pos);
        }
        for v in glow {
            assert!((v.pos[0].abs() - 0.175).abs() < 1e-6 && (v.pos[2].abs() - 0.175).abs() < 1e-6);
        }
        // scroll -20: frac(-4 - floor(-2)) = 0, so v runs from -1 at the
        // bottom to -1 + 20 * 0.5 * (0.5 / 0.15) at the top.
        let (bottom, top) = (-1.0, -1.0 + 20.0 * 0.5 * (0.5 / 0.15));
        for v in solid {
            let want = if v.pos[1] > 0.0 { top } else { bottom };
            assert!((v.uv[1] - want).abs() < 1e-4, "{:?}", v.uv);
        }
        assert!(glow.iter().all(|v| (v.uv[1] - if v.pos[1] > 0.0 { 9.0 } else { -1.0 }).abs() < 1e-4));
        // Each quad faces as Java's does: the solid quads outward.
        for q in solid.chunks(6) {
            let p = |i: usize| Vec3::from_array(q[i].pos);
            let normal = (p(1) - p(0)).cross(p(2) - p(0));
            let centre = (p(0) + p(2)) / 2.0;
            assert!(normal.dot(Vec3::new(centre.x, 0.0, centre.z)) > 0.0);
        }
        // Another tick turns it 2.25 degrees.
        let mut turned = EntityMesh::default();
        TexturedBeam { animation: 21.0, ..beam }.push(Vec3::ZERO, &mut turned);
        let a = Vec3::from_array(turned[0].pos).with_y(0.0);
        assert!((a.z.atan2(a.x) - Vec3::from_array(out[0].pos).with_y(0.0).z.atan2(out[0].pos[0])).abs() > 0.03);
    }
}
