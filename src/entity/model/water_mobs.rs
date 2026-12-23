//! v1.14 Track 13: the water mobs posed on their textured rigs
//! (`mob_skins`' [`fish`], [`squid`], [`dolphin`], [`axolotl`], [`turtle`]
//! and [`frog`]) as Java 26.4.1's `setupAnim`s and renderers pose them: the
//! cod, salmon, tropical fish, pufferfish, tadpole, squids, dolphin,
//! axolotl, turtle and frog, with the young of those that have a model of
//! their own. The baby axolotl's keyframes are in `baby_rigs::axolotl`.

use super::keyframes::{Anim, Pos, Rot, Scale, c, ch, l};
use super::mob_skins::{axolotl, dolphin, fish, frog, squid, turtle};
use super::rig::{MODEL_ROOT, Rig};
use super::*;
use crate::content::fish_variant::Tropical;

/// A rig's parts drawn with one texture.
fn dressed(r: &Rig, t: skins::Tex) -> Parts {
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(t));
    p
}

/// Ticks since an animation state started, with the partial tick.
fn since(m: &Mob, start: Option<u32>, alpha: f32) -> Option<f32> {
    start.map(|s| m.age_in_ticks(alpha) - s as f32)
}

pub(super) fn pose(m: &Mob, time: f32, alpha: f32) -> Parts {
    let age = age_ticks(time);
    match m.kind {
        MobKind::Cod | MobKind::Salmon | MobKind::TropicalFish => fish_pose(m, age),
        MobKind::Pufferfish => pufferfish(m, age),
        MobKind::Tadpole => {
            // `TadpoleModel`: the tail swings, harder on land.
            let mut r = Rig::new(fish::TADPOLE_BONES);
            let amplitude = if m.in_water { 1.0 } else { 1.5 };
            r.y_rot(fish::TADPOLE_TAIL_BONE, -amplitude * 0.25 * (0.3 * age).sin());
            dressed(&r, skins::TADPOLE)
        }
        MobKind::Squid | MobKind::GlowSquid => squid_pose(m, alpha),
        MobKind::Dolphin => dolphin_pose(m, age),
        MobKind::Axolotl if m.is_baby() => baby_rigs::axolotl::pose(m, alpha),
        MobKind::Axolotl => axolotl_pose(m, age, alpha),
        MobKind::Turtle => turtle_pose(m),
        MobKind::Frog => frog_pose(m, alpha),
        _ => unreachable!("not a water mob: {:?}", m.kind),
    }
}

// ---------------------------------------------------------------- fish

/// `CodModel`, `SalmonModel` and the two tropical fish models swing the
/// tail (the salmon's back half) on `sin(0.6 * ageInTicks)`, harder out of
/// water; their renderers sway the body 4.3 degrees on the same wave and,
/// out of water, lay it on its side, lifted a little.
fn fish_pose(m: &Mob, age: f32) -> Parts {
    let salmon = m.kind == MobKind::Salmon;
    let (amplitude, rate) = match (salmon, m.in_water) {
        (_, true) => (1.0, 1.0),
        (true, false) => (1.3, 1.7),
        (false, false) => (1.5, 1.0),
    };
    let wave = (rate * 0.6 * age).sin();
    let tail = -amplitude * 0.45 * wave;
    let mut p = match m.kind {
        MobKind::Salmon => {
            let mut r = Rig::new(fish::SALMON_BONES);
            r.y_rot(fish::SALMON_BACK_BONE, -amplitude * 0.25 * wave);
            // `SalmonModel`'s `MeshTransformer.scaling` for the small and
            // the large one: about the feet.
            let k = m.aquatic.as_ref().map_or(1.0, |a| a.salmon_size().scale());
            r.at[MODEL_ROOT] = [0.0, 24.016 * (1.0 - k), 0.0];
            r.scale[MODEL_ROOT] = [k; 3];
            dressed(&r, skins::SALMON)
        }
        MobKind::TropicalFish => {
            let look = tropical(m);
            let (bones, pattern_bones, base, pattern) = if look.pattern.large() {
                (fish::TROPICAL_B_BONES, fish::TROPICAL_B_PATTERN_BONES, skins::TROPICAL_B, skins::TROPICAL_B_PATTERN)
            } else {
                (fish::TROPICAL_A_BONES, fish::TROPICAL_A_PATTERN_BONES, skins::TROPICAL_A, skins::TROPICAL_A_PATTERN)
            };
            let posed = |bones, t| {
                let mut r = Rig::new(bones);
                r.y_rot(fish::TROPICAL_TAIL_BONE, tail);
                dressed(&r, t)
            };
            // `TropicalFishPatternLayer`: the same model 0.008 larger.
            let mut p = posed(bones, base);
            for part in posed(pattern_bones, pattern + skins::Tex::from(look.pattern.index())).iter() {
                p.push(*part);
            }
            p
        }
        _ => {
            let mut r = Rig::new(fish::COD_BONES);
            r.y_rot(fish::COD_TAIL_BONE, tail);
            dressed(&r, skins::COD)
        }
    };
    let sway = Quat::from_rotation_y((if salmon { amplitude } else { 1.0 } * 4.3 * wave).to_radians());
    if m.in_water {
        p.transform(Vec3::ZERO, sway);
    } else {
        // `translate(0.1, 0.1, -0.1)` for the cod and `(0.2, 0.1, 0)` for
        // the others in Java's frame, half a turn from this one.
        let lift = if m.kind == MobKind::Cod { Vec3::new(-1.6, 1.6, 1.6) } else { Vec3::new(-3.2, 1.6, 0.0) };
        p.transform(sway * lift, sway * Quat::from_rotation_z(-FRAC_PI_2));
    }
    p
}

/// The variety a tropical fish is drawn in. A mod's own fish with a texture
/// of its own is laid out for the small body, and shows no other colour.
fn tropical(m: &Mob) -> Tropical {
    if own_texture(m) {
        return Tropical::default();
    }
    m.aquatic.as_ref().map_or_else(Tropical::default, |a| a.tropical_fish())
}

fn own_texture(m: &Mob) -> bool {
    m.custom_def().is_some_and(|d| crate::mods::mobs::textures::origin(d, skins::TROPICAL_A).is_some())
}

/// `TropicalFishRenderer.getModelTint` and `TropicalFishPatternLayer`: the
/// body in its colour and the pattern in its own, the dyes'
/// `textureDiffuseColor`.
pub(super) fn tropical_tint(m: &Mob, t: skins::Tex) -> Rgb {
    if own_texture(m) {
        return [255; 3];
    }
    let look = tropical(m);
    if t >= skins::TROPICAL_A_PATTERN { look.pattern_color } else { look.base }.rgb()
}

/// `PufferfishRenderer`: one model for each puff state, bobbing
/// `cos(ageInTicks * 0.05) * 0.08` blocks, its blue fins flapping.
fn pufferfish(m: &Mob, age: f32) -> Parts {
    let mut r = Rig::new(match m.aquatic.as_ref().map_or(0, |a| a.puff) {
        0 => fish::PUFFER_SMALL_BONES,
        1 => fish::PUFFER_MID_BONES,
        _ => fish::PUFFER_BIG_BONES,
    });
    let flap = -0.2 + 0.4 * (age * 0.2).sin();
    r.z_rot(fish::PUFFER_RIGHT_FIN, flap);
    r.z_rot(fish::PUFFER_LEFT_FIN, -flap);
    let mut p = dressed(&r, skins::PUFFERFISH);
    p.transform(Vec3::new(0.0, (age * 0.05).cos() * 0.08 * 16.0, 0.0), Quat::IDENTITY);
    p
}

// ---------------------------------------------------------------- squid

/// `SquidModel`: every tentacle opens by `tentacleAngle`.
/// `SquidRenderer.setupRotations` turns the squid about a point half a
/// block up (a baby's a quarter) by `xBodyRot`, then `zBodyRot`, with the
/// model set 1.2 blocks (0.6) below it.
fn squid_pose(m: &Mob, alpha: f32) -> Parts {
    let (glow, baby) = (m.kind == MobKind::GlowSquid, m.is_baby());
    let a = &m.anim;
    let mut r = Rig::new(if baby { squid::SQUID_BABY_BONES } else { squid::SQUID_BONES });
    let open = mob_anim_lerp(alpha, a.o_tentacle_angle, a.tentacle_angle);
    for i in 0..8 {
        r.x_rot(squid::TENTACLE_BONE + i, open);
    }
    let mut p = dressed(
        &r,
        match (glow, baby) {
            (false, false) => skins::SQUID,
            (true, false) => skins::GLOW_SQUID,
            (false, true) => skins::SQUID_BABY,
            (true, true) => skins::GLOW_SQUID_BABY,
        },
    );
    let (up, down) = if baby { (4.0, 9.6) } else { (8.0, 19.2) };
    let (x, z) =
        (mob_anim_lerp(alpha, a.o_x_body_rot, a.x_body_rot), mob_anim_lerp(alpha, a.o_z_body_rot, a.z_body_rot));
    let turn = Quat::from_rotation_x(-x.to_radians()) * Quat::from_rotation_y(z.to_radians());
    p.transform(Vec3::Y * up - turn * (Vec3::Y * down), turn);
    p
}

// -------------------------------------------------------------- dolphin

/// `DolphinModel`: the body pitches with the dolphin and turns with its
/// head; moving, it rocks on `cos(ageInTicks * 0.3)` and the tail and its
/// fin beat (`isMoving` here from the walk speed, which follows the
/// distance moved a tick).
fn dolphin_pose(m: &Mob, age: f32) -> Parts {
    let baby = m.is_baby();
    let mut r = Rig::new(if baby { dolphin::DOLPHIN_BABY_BONES } else { dolphin::DOLPHIN_BONES });
    let mut pitch = m.move_ctl.pitch.to_radians();
    if m.limb_amp > 1e-3 {
        let wave = (age * 0.3).cos();
        pitch += -0.05 - 0.05 * wave;
        r.x_rot(dolphin::TAIL_BONE, -0.1 * wave);
        r.x_rot(dolphin::TAIL_FIN_BONE, -0.2 * wave);
    }
    r.x_rot(dolphin::BODY_BONE, pitch);
    r.y_rot(dolphin::BODY_BONE, m.head_yaw);
    dressed(&r, if baby { skins::DOLPHIN_BABY } else { skins::DOLPHIN })
}

/// `DolphinCarryingItemLayer`: the main-hand item a block ahead of the
/// dolphin and half a block up, lower or closer in as it pitches, in the
/// item's `ground` display.
pub(super) fn dolphin_item(out: &mut EntityMesh, m: &Mob, origin: Vec3, body: Quat, scale: f32, light: ([u8; 4], u8)) {
    use crate::content::item_display;
    use crate::resource_pack::models;
    use glam::Mat4;
    let Some(stack) = m.main_hand().filter(|_| m.kind == MobKind::Dolphin) else { return };
    let transform = Mat4::from_translation(origin)
        * Mat4::from_quat(body)
        * Mat4::from_scale(Vec3::splat(scale / 16.0))
        // Java's model frame: its origin 24 pixels up, y down, z back, in
        // blocks.
        * Mat4::from_translation(Vec3::Y * 24.0)
        * Mat4::from_rotation_x(PI)
        * Mat4::from_scale(Vec3::splat(16.0))
        * Mat4::from_translation(dolphin_item_offset(m.move_ctl.pitch));
    let view = models::View::new(models::DisplayContext::Ground, models::Holder::Living).of("dolphin");
    let _view = models::enter(view);
    let display = item_display::drawn(&stack);
    out.push_held(HeldItemModel {
        stack,
        transform: transform * item_display::Context::Ground.matrix(&display),
        sky_light: f32::from(light.0[0]) / 255.0,
        block_light: f32::from(light.1) / 255.0,
        block: None,
        icon: None,
        tint: None,
        view,
    });
}

/// The layer's `translate` for a pitch in degrees (`xRot`, down positive).
fn dolphin_item_offset(pitch: f32) -> Vec3 {
    let k = pitch.abs() / 60.0;
    if pitch < 0.0 {
        Vec3::new(0.0, 1.0 - 0.5 * k, -1.0 + 0.5 * k)
    } else {
        Vec3::new(0.0, 1.0 + 0.8 * k, -1.0 + 0.2 * k)
    }
}

// -------------------------------------------------------------- axolotl

/// `AdultAxolotlModel.setupAnim`: four poses, each blended in by how far
/// the axolotl has eased into the water, onto the ground, into moving and
/// into playing dead; the right legs mirror the left except while it
/// crawls.
fn axolotl_pose(m: &Mob, age: f32, alpha: f32) -> Parts {
    use axolotl::adult::*;
    use std::f32::consts::FRAC_PI_4;
    let w = &m.anim.water;
    let (dead, wet, ground, moving) =
        (w.playing_dead.factor(alpha), w.in_water.factor(alpha), w.on_ground.factor(alpha), w.moving.factor(alpha));
    let mut r = Rig::new(axolotl::AXOLOTL_BONES);
    let mut add = |bone: usize, turn: [f32; 3]| {
        for (r, v) in r.rot[bone].iter_mut().zip(turn) {
            *r += v;
        }
    };
    let mut up = 0.0;
    add(BODY, [0.0, m.head_yaw, 0.0]);
    let f = moving.min(wet);
    if f > 1e-5 {
        // `setupSwimmingAnimation`.
        let (sin, cos) = (age * 0.33).sin_cos();
        let sway = 0.13 * sin;
        add(BODY, [(m.move_ctl.pitch.to_radians() + sway) * f, 0.0, 0.0]);
        add(HEAD, [-sway * 1.8 * f, 0.0, 0.0]);
        up += 0.45 * cos * f;
        add(TOP_GILLS, [(-0.5 * sin - 0.8) * f, 0.0, 0.0]);
        let gills = (0.3 * sin + 0.9) * f;
        add(LEFT_GILLS, [0.0, gills, 0.0]);
        add(RIGHT_GILLS, [0.0, -gills, 0.0]);
        add(TAIL, [0.0, 0.3 * (age * 0.33 * 0.9).cos() * f, 0.0]);
        add(LEFT_HIND_LEG, [1.884_955_8 * f, -0.4 * sin * f, FRAC_PI_2 * f]);
        add(LEFT_FRONT_LEG, [1.884_955_8 * f, (-0.2 * cos - 0.1) * f, FRAC_PI_2 * f]);
    }
    let f = (1.0 - moving).min(wet);
    if f > 1e-5 {
        // `setupWaterHoveringAnimation`.
        let (sin, cos) = (age * 0.075).sin_cos();
        let pitch = (-0.15 + 0.075 * cos) * f;
        add(BODY, [pitch, 0.0, 0.0]);
        up += sin * 0.15 * f;
        add(HEAD, [-pitch, 0.0, 0.0]);
        add(TOP_GILLS, [0.2 * cos * f, 0.0, 0.0]);
        let gills = (-0.3 * cos - 0.19) * f;
        add(LEFT_GILLS, [0.0, gills, 0.0]);
        add(RIGHT_GILLS, [0.0, -gills, 0.0]);
        add(LEFT_HIND_LEG, [(3.0 * FRAC_PI_4 - cos * 0.11) * f, 0.471_238_94 * f, 1.727_876 * f]);
        add(LEFT_FRONT_LEG, [(FRAC_PI_4 - cos * 0.2) * f, 2.042_035 * f, 0.0]);
        add(TAIL, [0.0, 0.5 * cos * f, 0.0]);
    }
    let f = moving.min(ground);
    if f > 1e-5 {
        // `setupGroundCrawlingAnimation`.
        let (sin, cos) = (age * 0.11).sin_cos();
        let hind = (cos * cos - 2.0 * cos) / 5.0;
        let front = 0.7 * cos;
        let wag = 0.09 * cos * f;
        add(HEAD, [0.0, wag, 0.0]);
        add(TAIL, [0.0, wag, 0.0]);
        let gills = (0.6 - 0.08 * (cos * cos + 2.0 * sin)) * f;
        add(TOP_GILLS, [gills, 0.0, 0.0]);
        add(LEFT_GILLS, [0.0, -gills, 0.0]);
        add(RIGHT_GILLS, [0.0, gills, 0.0]);
        let (hind_x, front_x) = (0.942_477_9 * f, 1.099_557_4 * f);
        add(LEFT_HIND_LEG, [hind_x, (1.5 - hind) * f, -0.1 * f]);
        add(LEFT_FRONT_LEG, [front_x, (FRAC_PI_2 - front) * f, 0.0]);
        add(RIGHT_HIND_LEG, [hind_x, (-1.0 - hind) * f, 0.0]);
        add(RIGHT_FRONT_LEG, [front_x, (-FRAC_PI_2 - front) * f, 0.0]);
    }
    let f = (1.0 - moving).min(ground);
    if f > 1e-5 {
        // `setupLayStillOnGroundAnimation`.
        let (sin, cos) = (age * 0.09).sin_cos();
        let (breath, breath2) = (sin * sin - 2.0 * sin, cos * cos - 3.0 * sin);
        add(HEAD, [-0.09 * breath * f, 0.0, -0.2 * f]);
        add(TAIL, [0.0, (-0.1 + 0.1 * breath) * f, 0.0]);
        let gills = (0.6 + 0.05 * breath2) * f;
        add(TOP_GILLS, [gills, 0.0, 0.0]);
        add(LEFT_GILLS, [0.0, -gills, 0.0]);
        add(RIGHT_GILLS, [0.0, gills, 0.0]);
        add(LEFT_HIND_LEG, [1.1 * f, f, 0.0]);
        add(LEFT_FRONT_LEG, [0.8 * f, 2.3 * f, -0.5 * f]);
    }
    if dead > 1e-5 {
        // `setupPlayDeadAnimation`.
        add(LEFT_HIND_LEG, [1.413_716_7 * dead, 1.099_557_4 * dead, FRAC_PI_4 * dead]);
        add(LEFT_FRONT_LEG, [FRAC_PI_4 * dead, 2.042_035 * dead, 0.0]);
        add(BODY, [-0.15 * dead, 0.0, 0.35 * dead]);
    }
    // `applyMirrorLegRotations`.
    let mirrored = 1.0 - ground.min(moving);
    for (right, left) in [(RIGHT_HIND_LEG, LEFT_HIND_LEG), (RIGHT_FRONT_LEG, LEFT_FRONT_LEG)] {
        let [x, y, z] = r.rot[left];
        for (r, v) in r.rot[right].iter_mut().zip([x, -y, -z]) {
            *r += v * mirrored;
        }
    }
    r.at[BODY][1] -= up;
    dressed(&r, skins::AXOLOTL + axolotl_colour(m))
}

/// `Axolotl.getVariant`: lucy, wild, gold, cyan or blue.
pub(super) fn axolotl_colour(m: &Mob) -> skins::Tex {
    skins::Tex::from(m.aquatic.as_ref().map_or(0, |a| a.variant).min(4))
}

// --------------------------------------------------------------- turtle

/// `TurtleModel` (a `QuadrupedModel`): on land the flippers sweep round at
/// five times the walk position (front ones four times as fast and twice as
/// far while it lays its eggs), off it they row. An adult with eggs shows
/// `AdultTurtleModel`'s egg belly and stands a pixel higher.
fn turtle_pose(m: &Mob) -> Parts {
    use turtle::*;
    let baby = m.is_baby();
    let mut r = Rig::new(if baby { TURTLE_BABY_BONES } else { TURTLE_BONES });
    r.look(HEAD_BONE, m);
    r.quadruped_walk(m, [RIGHT_HIND_LEG, LEFT_HIND_LEG, RIGHT_FRONT_LEG, LEFT_FRONT_LEG], motion::LEG_SWING);
    let (pos, speed) = (m.limb_phase, m.limb_amp);
    if !m.in_water && m.on_ground {
        let (rate, reach) = if m.laying_egg() { (4.0, 2.0) } else { (1.0, 1.0) };
        let front = (rate * pos * 5.0).cos() * 8.0 * speed * reach;
        let hind = (pos * 5.0).cos() * 3.0 * speed;
        r.y_rot(RIGHT_FRONT_LEG, -front);
        r.y_rot(LEFT_FRONT_LEG, front);
        r.y_rot(RIGHT_HIND_LEG, -hind);
        r.y_rot(LEFT_HIND_LEG, hind);
    } else {
        let swing = (pos * motion::WALK_FREQ * 0.6).cos() * 0.5 * speed;
        r.x_rot(RIGHT_HIND_LEG, swing);
        r.x_rot(LEFT_HIND_LEG, -swing);
        r.z_rot(RIGHT_FRONT_LEG, -swing);
        r.z_rot(LEFT_FRONT_LEG, swing);
    }
    if !baby {
        r.shown[EGG_BELLY] = m.has_egg();
        if m.has_egg() {
            r.at[MODEL_ROOT][1] -= 1.0;
        }
    }
    dressed(&r, if baby { skins::TURTLE_BABY } else { skins::TURTLE })
}

// ----------------------------------------------------------------- frog

use frog::part::*;
include!("keyframe_defs/frog.rs");

/// `FrogModel.setupAnim`: its jump, croak and tongue keyframes from when
/// each pose began, the walk or the swim on the walk position, and the idle
/// swim. The croaking sac shows only while it croaks.
fn frog_pose(m: &Mob, alpha: f32) -> Parts {
    let w = &m.anim.water;
    let mut r = Rig::new(frog::FROG_BONES);
    for (anim, start) in [(&FROG_JUMP, w.jump), (&FROG_CROAK, w.croak), (&FROG_TONGUE, w.tongue)] {
        if let Some(t) = since(m, start, alpha) {
            anim.apply(&mut r, t);
        }
    }
    if m.in_water {
        FROG_SWIM.apply_walk(&mut r, m.limb_phase, m.limb_amp, 1.0, 2.5);
    } else {
        FROG_WALK.apply_walk(&mut r, m.limb_phase, m.limb_amp, 1.5, 2.5);
    }
    if let Some(t) = since(m, w.swim_idle, alpha) {
        FROG_IDLE_WATER.apply(&mut r, t);
    }
    r.shown[CROAKING_BODY] = w.croak.is_some();
    dressed(&r, skins::FROG + skins::Tex::from(m.frog.as_ref().map_or(0, |s| s.variant).min(2)))
}
