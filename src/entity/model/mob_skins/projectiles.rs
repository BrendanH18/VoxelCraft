//! v1.14, after its tracks: the projectiles that were still coloured boxes
//! where Java 26.4.1 has a picture or a model for them.
//!
//! - `DragonFireballRenderer`: one 2 × 2 picture turned to face the camera,
//!   from half a block below the fireball's position to a block and a half
//!   above it, at block light 15.
//! - `ThrownItemRenderer`, as `EntityRenderers` registers it for a blaze's
//!   fireball (0.75 of its item's size) and a ghast's (3), both `fullBright`:
//!   the fire charge itself, laid out as it lies on the ground, facing the
//!   camera.
//! - `WindChargeRenderer`: `WindChargeModel`'s small core turning 16 degrees
//!   a tick one way inside two rings of wind turning the other, blended,
//!   unshaded, its texture sliding round.

use glam::{DVec3, Mat4};

use super::super::rig::jtex;
use super::*;
use crate::content::item_display::{self, Context};
use crate::entity::dragon::DragonFireball;
use crate::entity::fireball::Fireball;
use crate::entity::thrown::{Kind, Thrown};
use crate::inventory::Stack;
use crate::item::Item;
use crate::resource_pack::models::{DisplayContext, Holder, View, enter};
use skins::blended::{Blend, Mode};
use skins::projectiles::{DRAGON_FIREBALL, WIND_CHARGE};

/// `CameraRenderState.orientation` for a camera looking along `forward`:
/// right, up and back toward the viewer, as the columns of a turn.
fn facing(forward: Vec3) -> Mat3 {
    let back = -forward.normalize_or(Vec3::NEG_Z);
    let right = Vec3::Y.cross(back).normalize_or(Vec3::X);
    Mat3::from_cols(right, back.cross(right), back)
}

/// `DragonFireballRenderer`. It never burns
/// (`DragonFireball.shouldBurn`).
pub(in crate::entity) fn build_dragon_fireballs(
    fireballs: &[DragonFireball],
    camera: DVec3,
    forward: Vec3,
    alpha: f64,
    out: &mut EntityMesh,
) {
    let turn = facing(forward);
    let [ox, oy] = skins::ORIGINS[usize::from(DRAGON_FIREBALL)].map(f32::from);
    let [w, h] = skins::size(DRAGON_FIREBALL).map(|v| v as f32);
    for f in fireballs {
        let rel = (f.previous_pos.lerp(f.pos, alpha) - camera).as_vec3();
        // `buildQuad`, scaled by 2: the picture's own bottom left first.
        let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|(x, y): (f32, f32)| EntityVertex {
            pos: (rel + turn * Vec3::new(x - 0.5, y - 0.25, 0.0) * 2.0).to_array(),
            // Kept off the next texture's texels.
            uv: [ox + (x * w).min(w - 1e-3), oy + ((1.0 - y) * h).min(h - 1e-3)],
            color: [255, 255, 255, 0],
            // Java's normal points up: the full shade.
            light: [230, 255, 0, 0],
            torch: [255, skins::SKIN_MATERIAL, 0, 0],
        });
        out.extend([0, 1, 2, 0, 2, 3].map(|i| corners[i]));
    }
}

/// `ThrownItemRenderer` of a blaze's and a ghast's fireball.
pub fn build_fireballs(fireballs: &[Fireball], camera: DVec3, forward: Vec3, alpha: f64, out: &mut EntityMesh) {
    if fireballs.is_empty() {
        return;
    }
    let turn = Mat4::from_mat3(facing(forward));
    let stack = Stack::new(Item::FIRE_CHARGE, 1);
    for f in fireballs {
        let rel = (f.previous_pos.lerp(f.pos, alpha) - camera).as_vec3();
        let (id, scale) = if f.is_large() { ("fireball", 3.0) } else { ("small_fireball", 0.75) };
        let view = View::new(DisplayContext::Ground, Holder::Thing).of(id);
        let _view = enter(view);
        let ground = Context::Ground.matrix(&item_display::drawn(&stack));
        out.push_held(HeldItemModel {
            stack,
            transform: Mat4::from_translation(rel) * Mat4::from_scale(Vec3::splat(scale)) * turn * ground,
            sky_light: 230.0 / 255.0,
            block_light: 1.0,
            block: None,
            icon: None,
            tint: None,
            view,
        });
    }
}

/// `WindChargeModel`'s "wind": a wide flat ring round a narrower one.
static WIND: &[Cuboid] =
    &[jtex([-4.0, -1.0, -4.0], [8.0, 2.0, 8.0], [15, 20]), jtex([-3.0, -2.0, -3.0], [6.0, 4.0, 6.0], [0, 9])];
/// Its "wind_charge".
static CORE: &[Cuboid] = &[jtex([-2.0; 3], [4.0; 3], [0, 0])];

/// `WindChargeRenderer`, for a player's and a breeze's. The model is drawn
/// about the charge's position, without `LivingEntityRenderer`'s flip. v1.14
/// Track 19: by its own age, in the light of its place, where Java draws it.
pub fn build_wind_charges(thrown: &[Thrown], scene: &super::super::flying::Scene, out: &mut EntityMesh) {
    for t in thrown.iter().filter(|t| matches!(t.kind, Kind::WindCharge | Kind::BreezeWindCharge)) {
        let Some((rel, light)) = scene.wind(t, out) else { continue };
        let age = t.ticks() as f32 + scene.alpha as f32;
        let layer = Blend { shaded: false, scroll: [(age * 0.03) % 1.0, 0.0], ..Blend::new(WIND_CHARGE, Mode::Mix) };
        let turn = (age * 16.0).rem_euclid(360.0).to_radians();
        for (boxes, angle) in [(CORE, -turn), (WIND, turn)] {
            // The boxes are laid out for Java's flipped mob models.
            let rot = Quat::from_rotation_y(angle) * Quat::from_rotation_x(PI);
            let frame = BoxFrame::new(&|v: Vec3| rel + rot * v / 16.0, rot);
            for c in boxes {
                skins::blended::push(out, c, &layer, None, &frame, light);
            }
        }
    }
}

/// Its boxes, for the tests.
#[cfg(test)]
pub(in crate::entity::model) fn wind_model() -> Vec<&'static Cuboid> {
    WIND.iter().chain(CORE).collect()
}

// ---------------------------------------------------------------- art

/// The breath's colours, from its heart to its last wisps.
const BREATH: [Rgb; 5] = [[255, 226, 255], [240, 142, 246], [201, 74, 218], [138, 34, 164], [82, 18, 108]];

/// A ball of dragon's breath: a bright heart a little below its middle,
/// darker shells round it, and a ragged rim that licks upward.
fn paint_fireball(img: &mut Image) {
    let [w, h] = skins::size(DRAGON_FIREBALL).map(|v| v as i32);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 + 0.5 - 8.0, y as f32 + 0.5 - 8.5);
            // Seven tongues round the rim, longer toward the top.
            let angle = dy.atan2(dx);
            let lick = (angle * 7.0 + 0.6).sin() * 0.75 + (angle * 3.0 - 1.1).sin() * 0.45;
            let rise = if dy < 0.0 { 0.85 } else { 1.05 };
            let r = (dx * dx + dy * dy * rise * rise).sqrt();
            let edge = 6.1 + lick;
            if r > edge {
                continue;
            }
            let ring = (r / edge * 5.0 + (hash(x, y, 0xD7) - 0.5) * 0.9).clamp(0.0, 4.99);
            let base = BREATH[ring as usize];
            img.set(x, y, skins::grain(base, x, y, 0x2B, 0.05));
        }
    }
    // Two sparks torn off the rim.
    for (x, y) in [(13, 2), (2, 4)] {
        img.set(x, y, shade(BREATH[2], 1.0));
    }
}

/// The rows of the sheet each box's caps and sides lie on, and how thick
/// the wind blows there: the core's (whole), the narrow ring's and the wide
/// one's. A run goes all the way across, for the sheet slides sideways
/// under the boxes.
const BANDS: [(i32, i32, f32); 6] = [(0, 4, 1.0), (4, 4, 1.0), (9, 6, 0.3), (15, 4, 0.62), (20, 8, 0.28), (28, 2, 0.8)];

fn paint_wind(img: &mut Image) {
    let w = skins::size(WIND_CHARGE)[0] as i32;
    for (band, (top, rows, strength)) in BANDS.into_iter().enumerate() {
        let seed = 0xA1 + band as u32;
        for y in 0..rows {
            if strength >= 1.0 {
                // The core: pale, with darker gusts wound round it.
                for x in 0..w {
                    let gust = (x + y * 3).rem_euclid(8) < 3;
                    let c = if gust { [150, 184, 226] } else { [222, 236, 252] };
                    let c = skins::grain(c, x, y, seed, 0.04);
                    img.set(x, top + y, [c[0], c[1], c[2], if gust { 210 } else { 235 }]);
                }
                continue;
            }
            // Streaks that thin out at both ends, two to a row.
            let row = (hash(3, y, seed) * w as f32) as i32;
            for i in 0..2 {
                let start = row + i * w / 2;
                let long = (w as f32 / 2.0 * strength * (0.75 + 0.5 * hash(i, y, seed ^ 0x3D))) as i32;
                for k in 0..long.max(3) {
                    let ends = ((k.min(long - 1 - k) + 1) as f32 / 4.0).min(1.0);
                    let c = mix([176, 200, 236], [246, 250, 255], hash((start + k) / 2, y, seed ^ 0x1D));
                    img.set((start + k).rem_euclid(w), top + y, [c[0], c[1], c[2], (60.0 + 110.0 * ends) as u8]);
                }
            }
        }
    }
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    if t == DRAGON_FIREBALL { paint_fireball(img) } else { paint_wind(img) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Entities, PlayerId};

    /// What a player sees: the level's entity mesh from `camera`, looking
    /// along `forward`.
    fn seen(e: &mut Entities, camera: DVec3, forward: Vec3, time: f32) -> &mut EntityMesh {
        e.mesh(&Default::default(), camera, forward, 128.0, time, 1.0)
    }

    fn at(v: &EntityVertex) -> Vec3 {
        Vec3::from_array(v.pos)
    }

    /// `DragonFireballRenderer`: from every side one picture 2 blocks
    /// square, upright to the camera and facing it, its bottom half a block
    /// below the fireball's position; the whole texture, the right way up.
    #[test]
    fn a_dragon_s_fireball_is_one_picture_that_faces_the_camera() {
        let ball = DVec3::new(10.0, 70.0, -4.0);
        let [ox, oy] = skins::ORIGINS[usize::from(DRAGON_FIREBALL)].map(f32::from);
        for forward in [Vec3::NEG_Z, Vec3::X, Vec3::new(0.5, -0.6, 0.3), Vec3::new(-0.2, 0.9, 0.4)] {
            let forward = forward.normalize();
            let mut e = Entities::new(1);
            e.wild_dragons.fireballs.push(DragonFireball::new(ball, DVec3::X));
            let mesh = seen(&mut e, ball - forward.as_dvec3() * 6.0, forward, 0.7);
            assert!(mesh.boxes().is_empty() && mesh.held_items().is_empty(), "no boxes");
            let quad: Vec<_> = mesh.iter().copied().collect();
            assert_eq!(quad.len(), 6);
            let (right, up) = (forward.cross(Vec3::Y).normalize(), forward.cross(Vec3::Y).normalize().cross(forward));
            let middle = forward * 6.0;
            for v in &quad {
                let d = at(v) - middle;
                assert!(d.dot(forward).abs() < 1e-4, "square to the view");
                let (x, y) = (d.dot(right), d.dot(up));
                assert!((x.abs() - 1.0).abs() < 1e-4, "{x}");
                assert!((y + 0.5).abs() < 1e-4 || (y - 1.5).abs() < 1e-4, "{y}");
                let uv = [ox + if x > 0.0 { 16.0 } else { 0.0 }, oy + if y > 0.0 { 0.0 } else { 16.0 }];
                assert!((v.uv[0] - uv[0]).abs() < 0.01 && (v.uv[1] - uv[1]).abs() < 0.01, "{:?} {uv:?}", v.uv);
                assert_eq!((v.torch[0], v.torch[1]), (255, skins::SKIN_MATERIAL), "block light 15, the mob atlas");
            }
            for t in quad.as_chunks::<3>().0 {
                let n = (at(&t[1]) - at(&t[0])).cross(at(&t[2]) - at(&t[0]));
                assert!(n.dot(forward) < 0.0, "wound toward the camera");
            }
        }
        let img = &skins::textures()[usize::from(DRAGON_FIREBALL)];
        assert_eq!(img.get(0, 0)[3], 0, "a cut-out corner");
        assert_eq!(img.get(8, 8)[3], 255);
    }

    /// The End's own dragon's fireballs are drawn the same way.
    #[test]
    fn the_fight_s_fireballs_face_the_camera_too() {
        let mut e = Entities::new(1);
        let mut fight = crate::entity::dragon::Fight::new(&crate::world::end::EndGen::new(5));
        fight.dragon = None;
        let ball = DVec3::new(0.0, 100.0, 0.0);
        fight.fireballs.push(DragonFireball::new(ball, DVec3::X));
        e.fight = Some(fight);
        let mesh = seen(&mut e, ball - DVec3::Z * 5.0, Vec3::Z, 0.0);
        let [ox, _] = skins::ORIGINS[usize::from(DRAGON_FIREBALL)].map(f32::from);
        let quad = mesh.iter().filter(|v| v.torch[1] == skins::SKIN_MATERIAL && (0.0..=16.0).contains(&(v.uv[0] - ox)));
        assert_eq!(quad.count(), 6);
    }

    /// `ThrownItemRenderer` at 0.75 and 3: the fire charge, half its size
    /// again on the ground and 2/16 up, square to the camera, at full
    /// block light; and Java's flame from the bottom of its box up.
    #[test]
    fn fireballs_are_the_fire_charge_facing_the_camera() {
        let from = DVec3::new(0.5, 65.0, 0.5);
        for (ball, size) in [(Fireball::new(from, DVec3::X), 0.75), (Fireball::large(from, DVec3::X), 3.0f32)] {
            let forward = Vec3::new(0.3, -0.5, 0.8).normalize();
            let mut e = Entities::new(1);
            let box_size = ball.size() as f32;
            e.fireballs.push(ball);
            let mesh = seen(&mut e, from - forward.as_dvec3() * 4.0, forward, 0.0);
            assert!(mesh.boxes().is_empty(), "no boxes");
            let [item] = mesh.held_items() else { panic!("one item") };
            assert_eq!(item.stack.item, Item::FIRE_CHARGE);
            assert_eq!(item.block_light, 1.0);
            let turn = facing(forward);
            let middle = item.transform.transform_point3(Vec3::splat(0.5)) - forward * 4.0;
            assert!((middle - turn * Vec3::Y * size * 2.0 / 16.0).length() < 1e-4, "{middle}");
            let across = item.transform.transform_vector3(Vec3::X);
            assert!((across - turn.x_axis * size * 0.5).length() < 1e-4, "{across}");
            assert!((item.transform.transform_vector3(Vec3::Z).normalize() + forward).length() < 1e-4);
            let flame = mesh.iter().map(|v| v.pos[1]).fold(f32::MAX, f32::min);
            assert!((flame - (forward * 4.0).y).abs() < 0.05 * box_size + 1e-4, "{flame}");
        }
    }

    /// `WindChargeModel`: 3 boxes about the charge's position, the core
    /// turning against the rings, 16 degrees a tick, the sheet sliding 0.03
    /// of its width a tick; blended and unshaded, a breeze's alike.
    #[test]
    fn wind_charges_spin_about_their_middle() {
        let eye = DVec3::new(0.5, 66.0, 0.5);
        let mut e = Entities::new(1);
        e.throw_projectile(crate::world::trial::WIND_CHARGE, PlayerId::HOST, eye, DVec3::Z, DVec3::ZERO);
        let pos = e.thrown[0].pos;
        let camera = pos - DVec3::Z * 4.0;
        // `ageInTicks`: whole ticks, and the part of the next.
        let corners = |e: &mut Entities, age: f64| {
            e.thrown[0].set_ticks(age as u32);
            let mesh = e.mesh(&Default::default(), camera, Vec3::Z, 128.0, 0.0, age.fract());
            assert!(mesh.boxes().is_empty(), "no coloured box");
            assert!(mesh.translucent().iter().all(|v| v.light[1] == 255), "unshaded");
            mesh.translucent().iter().map(|v| at(v) - Vec3::Z * 4.0).collect::<Vec<_>>()
        };
        let reach = |v: &[Vec3], axis: usize| v.iter().map(|p| p[axis].abs()).fold(0.0, f32::max);
        let still = corners(&mut e, 0.0);
        assert!((reach(&still, 0) - 0.25).abs() < 1e-4 && (reach(&still, 1) - 0.125).abs() < 1e-4);
        assert!(still.len() >= 3 * 36, "both sides of three boxes: {}", still.len());
        // 45 degrees on, 2.8125 ticks later.
        let turned = corners(&mut e, 2.8125);
        assert!((reach(&turned, 0) - 0.25 * 2f32.sqrt()).abs() < 1e-3, "{}", reach(&turned, 0));
        e.thrown[0].kind = Kind::BreezeWindCharge;
        assert_eq!(corners(&mut e, 0.0), still);
    }

    /// The sheet slides sideways under the boxes, so every row a box lies
    /// on meets itself at the edge and is never bare right across.
    #[test]
    fn the_wind_blows_all_the_way_round_its_sheet() {
        let img = &skins::textures()[usize::from(WIND_CHARGE)];
        for (top, rows, _) in BANDS {
            for y in top..top + rows {
                let seen = (0..64).filter(|&x| img.get(x, y)[3] != 0).count();
                assert!(seen > 8, "row {y}: {seen}");
            }
        }
        assert!((0..64).all(|x| img.get(x, 5)[3] > 200), "the core is whole");
        for c in WIND.iter().chain(CORE) {
            for (_, [x, y], _) in skins::texels(c, c.tex.as_ref().unwrap()) {
                assert!((0..64).contains(&x) && (0..32).contains(&y));
                assert!(BANDS.iter().any(|&(top, rows, _)| (top..top + rows).contains(&y)), "row {y} is painted");
            }
        }
    }
}
