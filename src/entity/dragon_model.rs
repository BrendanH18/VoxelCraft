//! Drawing the End fight: the Ender Dragon (its textured model is
//! `model::mob_skins::dragon`), End crystals, their healing beams, dragon
//! fireballs of breath.

use std::f32::consts::PI;

use glam::{DVec3, IVec3, Quat, Vec3};

use super::crystal::Crystals;
use super::dragon::{DEATH_TICKS, Dragon, DragonFireball, Fight, Phase, Wild};
use super::model::{Cuboid, EntityMesh, EntityVertex, Flight, HISTORY, Rgb, build_dragon, cube, push_cuboid};
use super::passing::Passing;
use super::targets::Key;

/// v0.16 Track G: End crystals in any dimension, their bedrock plates and
/// their beams (the respawn ritual's, `EndCrystalRenderer`), but for the one
/// the view is `through`.
pub fn build_crystals(
    crystals: &Crystals,
    through: Option<Key>,
    camera: DVec3,
    time: f32,
    alpha: f64,
    out: &mut EntityMesh,
) {
    let drawn = crystals.list.iter().enumerate().filter(|&(i, _)| through != Some(Key::Crystal(i)));
    for (_, c) in drawn {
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
pub fn build_fight(
    fight: &Fight,
    crystals: &Crystals,
    through: Option<Key>,
    camera: DVec3,
    time: f32,
    alpha: f64,
    out: &mut EntityMesh,
) {
    if let Some(d) = fight.dragon.as_ref().filter(|_| through != Some(Key::Dragon)) {
        dragon(d, fight.podium, crystals, camera, time, alpha, out);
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
pub fn build_wild(
    wild: &Wild,
    crystals: &Crystals,
    through: Option<Key>,
    camera: DVec3,
    time: f32,
    alpha: f64,
    out: &mut EntityMesh,
) {
    let undrawn = |i: usize| through == Some(Key::Passing(Passing::Dragon(i)));
    for (_, w) in wild.dragons.iter().enumerate().filter(|&(i, _)| !undrawn(i)) {
        // `EndPodiumFeature.getLocation` of a dragon with no fight.
        dragon(&w.dragon, IVec3::ZERO, crystals, camera, time, alpha, out);
    }
    build_fireballs(&wild.fireballs, camera, time, alpha, out);
}

/// One dragon and the beam of the crystal healing it. `podium` is the exit
/// portal it lands on.
fn dragon(d: &Dragon, podium: IVec3, crystals: &Crystals, camera: DVec3, time: f32, alpha: f64, out: &mut EntityMesh) {
    let pos = d.previous_pos.lerp(d.pos, alpha);
    if let Some(c) = d.healer.and_then(|id| crystals.get(id)) {
        let from = (crystal_center(c, alpha) - camera).as_vec3();
        let to = (pos + DVec3::Y * 1.5 - camera).as_vec3();
        beam(out, from, to, time);
    }
    build_dragon(out, &flight(d, podium, alpha as f32), (pos - camera).as_vec3(), (230, 0));
}

/// `EnderDragonRenderer.extractRenderState`.
fn flight(d: &Dragon, podium: IVec3, alpha: f32) -> Flight {
    let dead = d.phase == Phase::Dying && d.health <= 0.0;
    // `getLatencyPos`, which stands still once it is dead.
    let between = if dead { 0.0 } else { alpha };
    let history = std::array::from_fn::<_, HISTORY, _>(|n| {
        let (older, newer) = (d.latency(n + 1), d.latency(n));
        let y = older.1 + (newer.1 - older.1) * f64::from(between);
        (older.0 + wrap(newer.0 - older.0) * between, y)
    });
    // `distanceToEgg` is a squared distance (`distToCenterSqr`).
    let egg = podium.as_dvec3() + DVec3::new(0.5, 4.5, 0.5);
    Flight {
        flap: d.previous_flap + (d.flap - d.previous_flap) * alpha,
        history,
        landing: matches!(d.phase, Phase::Landing | Phase::Takeoff).then(|| d.pos.distance_squared(egg) as f32),
        sitting: d.phase.sitting(),
        hurt: d.hurt > 0.0,
        // The rays come with `tickDeath`, not the flight to the portal
        // before it.
        death: (dead && d.death_ticks > 0).then(|| ((d.death_ticks as f32 + alpha) / DEATH_TICKS as f32).min(1.0)),
    }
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
