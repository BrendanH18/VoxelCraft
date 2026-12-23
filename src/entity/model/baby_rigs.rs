//! v1.0 gap Track 7c: Java 26.3's own baby models for the kinds Track 7b
//! left drawing their adults halved: every `Baby*Model` (and the snifflet's
//! `SniffletModel` and the baby nautilus's `NautilusModel.createBabyBodyLayer`)
//! that `LayerDefinitions` registers, drawn at full scale by
//! `AgeableMobRenderer`. Each is a [`Rig`]: Java's part tree with its pivots,
//! rotations and box proportions, and this game's own colours, patterns and
//! details (eyes with glints, noses, markings) in the adults' palettes. They
//! animate with their Java models' `setupAnim` (the adult class's, which the
//! baby extends, with the baby's overrides) and, where Java's babies run
//! keyframe animations of their own, those keyframes
//! ([`super::keyframe_defs`]). No Mojang geometry file, texture or UV is used.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_6, FRAC_PI_8, PI};

use super::keyframes::{Anim, Pos, Rot, Scale, c, ch, l};
use super::rig::{Bone, MODEL_ROOT, ROOT, Rig, bone, face, jbox, jboxg, jtex, jtexg};
use super::*;

/// `LivingEntityRenderState.ageScale` for a baby (`getAgeScale`).
const AGE_SCALE: f32 = 0.5;

/// Ticks since an animation state started, with the partial tick.
fn since(m: &Mob, start: Option<u32>, alpha: f32) -> Option<f32> {
    start.map(|s| m.age_in_ticks(alpha) - s as f32)
}

const EYE: Rgb = [28, 26, 24];

// ---------------------------------------------------------------- camel

#[allow(dead_code)]
pub(super) mod camel {
    use super::*;

    pub const BODY: usize = 0;
    pub const TAIL: usize = 1;
    pub const HEAD: usize = 2;
    pub const RIGHT_EAR: usize = 3;
    pub const LEFT_EAR: usize = 4;
    pub const RIGHT_FRONT_LEG: usize = 5;
    pub const LEFT_FRONT_LEG: usize = 6;
    pub const LEFT_HIND_LEG: usize = 7;
    pub const RIGHT_HIND_LEG: usize = 8;

    include!("keyframe_defs/camel_baby.rs");

    /// v1.10 Track 4: `BabyCamelModel`'s boxes with their nets, drawn
    /// from `camel_baby` (64 × 64).
    const LEG: [f32; 3] = [-1.5, -0.5, -1.5];
    const LEG_SIZE: [f32; 3] = [3.0, 13.0, 3.0];
    pub(in crate::entity::model) static BONES: &[Bone] = &[
        bone(&[jtex([-4.5, -4.0, -8.0], [9.0, 8.0, 16.0], [0, 14])], ROOT, [0.0, 7.0, 0.0], [0.0; 3]),
        bone(&[jtex([-1.5, -0.5, 0.0], [3.0, 9.0, 0.0], [50, 38])], BODY as u8, [0.0, -1.5, 8.05], [0.0; 3]),
        bone(
            &[
                jtex([-2.5, -3.0, -7.5], [5.0, 5.0, 7.0], [20, 0]),
                jtex([-2.5, -12.0, -7.5], [5.0, 9.0, 5.0], [0, 0]),
                jtex([-2.5, -12.0, -10.5], [5.0, 4.0, 3.0], [0, 14]),
            ],
            BODY as u8,
            [0.0, 1.0, -7.5],
            [0.0; 3],
        ),
        bone(&[jtex([-3.0, -0.5, -1.0], [3.0, 1.0, 2.0], [37, 0])], HEAD as u8, [-2.5, -11.0, -4.0], [0.0; 3]),
        bone(&[jtex([0.0, -0.5, -1.0], [3.0, 1.0, 2.0], [47, 0])], HEAD as u8, [2.5, -11.0, -4.0], [0.0; 3]),
        bone(&[jtex(LEG, LEG_SIZE, [36, 14])], ROOT, [-3.0, 11.5, -5.5], [0.0; 3]),
        bone(&[jtex(LEG, LEG_SIZE, [48, 14])], ROOT, [3.0, 11.5, -5.5], [0.0; 3]),
        bone(&[jtex(LEG, LEG_SIZE, [12, 38])], ROOT, [3.0, 11.5, 5.5], [0.0; 3]),
        bone(&[jtex(LEG, LEG_SIZE, [0, 38])], ROOT, [-3.0, 11.5, 5.5], [0.0; 3]),
    ];

    /// `CamelModel` with `BabyCamelModel`'s keyframes (`CamelBabyAnimation`):
    /// the head turns within 30 degrees and pitches from -25 to 45
    /// (`applyHeadRotation`), the walk keyframes run on the walk
    /// (`applyWalk(pos, speed, 2, 2.5)`), sitting, standing up and the
    /// dash play on the pose clock Track 3 keeps, and (v1.0 gap Track 7d)
    /// the idle animation flicks the ears and swings the tail from its
    /// `idleAnimationState`, which the camel restarts every 80 to 119 ticks
    /// (`Mob::tick_anim`). Each animation adds to the pose, as Java's do.
    pub fn pose(m: &Mob, alpha: f32) -> Parts {
        let mut r = Rig::new(BONES);
        let s = m.mount.as_ref();
        let mut pitch = (-m.head_pitch.to_degrees()).clamp(-25.0, 45.0);
        if let Some(cooldown) = s.map(|s| s.dash_cooldown).filter(|&c| c > 0) {
            pitch = (pitch + 45.0 * f32::from(cooldown) / 55.0).clamp(-25.0, 70.0);
        }
        r.x_rot(HEAD, pitch.to_radians());
        r.y_rot(HEAD, m.head_yaw.to_degrees().clamp(-30.0, 30.0).to_radians());
        CAMEL_BABY_WALK.apply_walk(&mut r, m.limb_phase, m.limb_amp, 2.0, 2.5);
        if let Some(s) = s {
            let t = s.pose_time as f32 + alpha;
            if s.camel_sitting {
                if s.pose_time < crate::entity::mounts::camel::SITDOWN_TICKS {
                    CAMEL_BABY_SIT.apply(&mut r, t);
                } else {
                    CAMEL_BABY_SIT_POSE.apply(&mut r, t);
                }
            } else {
                if s.in_pose_transition() {
                    CAMEL_BABY_STANDUP.apply(&mut r, t);
                }
                if s.dashing {
                    CAMEL_BABY_DASH.apply(&mut r, f32::from(s.dash_ticks) + alpha);
                }
            }
        }
        if let Some(t) = since(m, m.anim.idle_start, alpha) {
            CAMEL_BABY_IDLE.apply(&mut r, t);
        }
        let mut p = r.parts();
        p.skin_all(skins::Skin::one(skins::CAMEL_BABY));
        p
    }
}

// ---------------------------------------------------------------- fox

pub(super) mod fox {
    use super::*;

    pub const HEAD: usize = 0;
    pub const RIGHT_HIND_LEG: usize = 1;
    pub const LEFT_HIND_LEG: usize = 2;
    pub const RIGHT_FRONT_LEG: usize = 3;
    pub const LEFT_FRONT_LEG: usize = 4;
    pub const BODY: usize = 5;
    pub const TAIL: usize = 6;

    include!("keyframe_defs/fox_baby.rs");

    /// `FoxModel` with `BabyFoxModel`'s poses: the walk keyframes
    /// (`FOX_BABY_WALK`, `applyWalk(pos, speed, 1, 2.5)`) and (v1.0 gap
    /// Track 7e) Track 2e's states, as [`super::super::fox_model::setup`]
    /// poses them with the kit's overrides.
    pub fn pose(m: &Mob, time: f32, alpha: f32) -> Parts {
        use super::super::fox_model as f;
        let s = f::state(m, alpha);
        let mut r = Rig::new(super::super::mob_skins::fox::BABY);
        let ids = f::Ids {
            head: HEAD,
            body: BODY,
            legs: [RIGHT_HIND_LEG, LEFT_HIND_LEG, RIGHT_FRONT_LEG, LEFT_FRONT_LEG],
            tail: TAIL,
        };
        f::setup(&mut r, &ids, &s, m, time, true, |r| {
            FOX_BABY_WALK.apply_walk(r, m.limb_phase, m.limb_amp, 1.0, 2.5);
        });
        let mut p = r.parts();
        p.skin_all(skins::Skin::one(super::super::mob_skins::fox::texture(m, true)));
        f::pitch(&mut p, &s, m);
        p
    }
}

// ---------------------------------------------------------------- cat, ocelot

pub(super) mod feline {
    use super::*;

    const HEAD: usize = 0;
    const LEFT_FRONT_LEG: usize = 1;
    const RIGHT_FRONT_LEG: usize = 2;
    const LEFT_HIND_LEG: usize = 3;
    const BODY: usize = 4;
    const RIGHT_HIND_LEG: usize = 5;
    const TAIL: usize = 6;

    /// `BabyFelineModel.setupAnim`: the head looks; standing, the legs walk
    /// `cos(pos * 0.6662) * speed` (sprinting, each pair 0.3 apart);
    /// crouching lowers the body, head and tail; sitting tips the body up.
    pub fn pose(m: &Mob, alpha: f32) -> Parts {
        let cat = m.kind == MobKind::Cat;
        let mut r = Rig::new(super::super::mob_skins::feline::BABY);
        // R11c: cats crouch and sprint too (`mob::feline`).
        let (crouching, sprinting) = match m.ocelot.as_ref() {
            Some(s) => (s.crouching, s.sprinting),
            None => m.feline_pose(),
        };
        let sitting = cat && m.animal.as_ref().is_some_and(|a| a.sit_pose);
        if crouching {
            r.at[BODY][1] += AGE_SCALE;
            r.at[HEAD][1] += 2.0 * AGE_SCALE;
            r.at[TAIL][1] += AGE_SCALE;
            r.x_rot(TAIL, FRAC_PI_2);
        } else if sprinting {
            r.x_rot(TAIL, FRAC_PI_2);
        }
        r.look(HEAD, m);
        let a = m.limb_phase * motion::WALK_FREQ;
        let leg = |offset: f32| (a + offset).cos() * m.limb_amp;
        if !sitting {
            let [lh, rh, lf, rf] = if sprinting {
                [leg(0.0), leg(0.3), leg(PI + 0.3), leg(PI)]
            } else {
                [leg(0.0), leg(PI), leg(PI), leg(0.0)]
            };
            r.x_rot(LEFT_HIND_LEG, lh);
            r.x_rot(RIGHT_HIND_LEG, rh);
            r.x_rot(LEFT_FRONT_LEG, lf);
            r.x_rot(RIGHT_FRONT_LEG, rf);
        } else {
            r.rot[BODY][0] += -0.436_332_32;
            r.at[BODY][1] += 1.0;
            r.at[HEAD][2] += 0.75;
            r.rot[TAIL][0] += 0.545_415_4;
            r.at[TAIL][1] += 4.0;
            r.at[TAIL][2] -= 0.9;
            r.at[LEFT_HIND_LEG][2] -= 0.9;
            r.at[RIGHT_HIND_LEG][2] -= 0.9;
        }
        // R11f: `BabyFelineModel`'s lying and relaxed poses, then
        // `CatRenderer`'s roll (`adult_feline::lie_roll`).
        let an = &m.anim;
        let lie = if cat { crate::entity::mob_anim::lerp(alpha, an.o_lie, an.lie) } else { 0.0 };
        if lie > 0.0 {
            let lie_tail = crate::entity::mob_anim::lerp(alpha, an.o_lie_tail, an.lie_tail);
            let rot_lerp = |from: f32, to: f32, t: f32| from + (to - from) * t;
            r.at[BODY][0] += 1.0;
            r.rot[HEAD][0] = rot_lerp(r.rot[HEAD][0], PI / 18.0, lie);
            r.rot[HEAD][2] = rot_lerp(r.rot[HEAD][2], -PI * 5.0 / 12.0, lie);
            r.at[HEAD][0] += 1.0;
            r.at[HEAD][1] += 0.75;
            r.at[HEAD][2] -= 0.5;
            r.x_rot(RIGHT_FRONT_LEG, -PI / 4.0);
            r.at[RIGHT_FRONT_LEG][0] += 3.5;
            r.at[RIGHT_FRONT_LEG][1] -= 0.5;
            r.x_rot(LEFT_FRONT_LEG, -FRAC_PI_2);
            r.at[LEFT_FRONT_LEG][0] += 1.0;
            r.at[LEFT_FRONT_LEG][1] -= 1.0;
            r.at[LEFT_FRONT_LEG][2] -= 2.0;
            r.rot[RIGHT_HIND_LEG] = [PI * 2.0 / 9.0, PI / 9.0, -PI / 9.0];
            r.at[RIGHT_HIND_LEG][0] += 2.5;
            r.at[RIGHT_HIND_LEG][1] -= 0.25;
            r.at[RIGHT_HIND_LEG][2] += 0.5;
            r.at[LEFT_HIND_LEG][0] += 1.0;
            r.at[LEFT_HIND_LEG][2] -= 1.0;
            // `tail1.xRot += rotLerp(t, tail1.xRot, -pi/6)`, and so on: Java
            // adds the lerp to the angle.
            let [x, y, z] = r.rot[TAIL];
            r.rot[TAIL] = [
                x + rot_lerp(x, -PI / 6.0, lie_tail),
                y + rot_lerp(y, 0.0, lie_tail),
                z + rot_lerp(z, -PI / 18.0, lie_tail),
            ];
            r.at[TAIL][0] += 1.0;
            r.at[TAIL][1] += 0.5;
            r.at[TAIL][2] -= 0.25;
        }
        if cat {
            let relax = crate::entity::mob_anim::lerp(alpha, an.o_relax, an.relax);
            if relax > 0.0 {
                r.rot[HEAD][0] += (-0.581_776_44 - r.rot[HEAD][0]) * relax;
            }
        }
        let mut p = r.parts();
        p.skin_all(super::super::mob_skins::feline::skin(m, true));
        super::super::adult_feline::lie_roll(m, lie, &mut p);
        p
    }
}

// ---------------------------------------------------------------- rabbit

pub(super) mod rabbit {
    use super::*;

    pub const BODY: usize = 0;
    pub const TAIL: usize = 2;
    pub const HEAD: usize = 4;
    pub const RIGHT_EAR: usize = 5;
    pub const LEFT_EAR: usize = 6;
    pub const FRONTLEGS: usize = 7;
    pub const LEFT_FRONT_LEG: usize = 8;
    pub const RIGHT_FRONT_LEG: usize = 10;
    pub const BACKLEGS: usize = 12;
    pub const LEFT_HIND_LEG: usize = 13;
    pub const RIGHT_HIND_LEG: usize = 15;

    include!("keyframe_defs/rabbit_baby.rs");

    /// v1.3 Track 1: `BabyRabbitModel.createBodyLayer`'s boxes with their
    /// `texOffs` (32 × 32): body, tail, head, right and left ear, left and
    /// right front leg, left and right haunch.
    const BODY_BOX: &[Cuboid] = &[jtex([-2.0, -2.0, -3.0], [4.0, 3.0, 6.0], [0, 8])];
    const TAIL_BOX: &[Cuboid] = &[jtex([-1.4, -2.0268, -1.0177], [3.0, 3.0, 3.0], [0, 21])];
    const HEAD_BOX: &[Cuboid] = &[jtex([-2.5, -3.0, -3.0], [5.0, 4.0, 4.0], [0, 0])];
    const RIGHT_EAR_BOX: &[Cuboid] = &[jtex([-1.0, -3.5, -0.5], [2.0, 4.0, 1.0], [18, 0])];
    const LEFT_EAR_BOX: &[Cuboid] = &[jtex([-1.0, -3.5, -0.5], [2.0, 4.0, 1.0], [24, 0])];
    const LEFT_PAW: &[Cuboid] = &[jtex([-0.5, -1.5, -0.5], [1.0, 3.0, 1.0], [18, 8])];
    const RIGHT_PAW: &[Cuboid] = &[jtex([-0.5, -1.5, -0.5], [1.0, 3.0, 1.0], [14, 8])];
    const LEFT_HAUNCH: &[Cuboid] = &[jtex([-2.0, -0.5, 0.0], [2.0, 1.0, 3.0], [10, 17])];
    const RIGHT_HAUNCH: &[Cuboid] = &[jtex([-2.0, -0.5, 0.0], [2.0, 1.0, 3.0], [0, 17])];

    /// The nine nets, in `skin_art::rabbit_baby`'s order.
    pub(in crate::entity::model) const NETS: [skins::TexBox; 9] = {
        const fn net(c: Cuboid) -> skins::TexBox {
            match c.tex {
                Some(t) => t,
                None => panic!("untextured baby rabbit box"),
            }
        }
        [
            net(BODY_BOX[0]),
            net(TAIL_BOX[0]),
            net(HEAD_BOX[0]),
            net(LEFT_EAR_BOX[0]),
            net(RIGHT_EAR_BOX[0]),
            net(RIGHT_PAW[0]),
            net(LEFT_PAW[0]),
            net(RIGHT_HAUNCH[0]),
            net(LEFT_HAUNCH[0]),
        ]
    };

    /// `RabbitRenderer.getTextureLocation` for a baby (`BABY_RABBIT_LOCATIONS` / `TOAST_BABY`).
    pub fn texture(m: &Mob) -> skins::Tex {
        let variant = m.animal.as_ref().map_or(0, |a| a.variant);
        if m.name.as_str() == Some("Toast") {
            skins::RABBIT_TOAST_BABY
        } else if variant == crate::entity::mob::rabbit_evil() {
            skins::RABBIT_EVIL_BABY
        } else {
            skins::RABBIT_BABY + skins::Tex::from(variant % 6)
        }
    }

    static BONES: &[Bone] = &[
        bone(&[], ROOT, [0.0, 23.0, 1.6], [0.0; 3]),
        bone(BODY_BOX, BODY as u8, [0.0, -2.0, -1.6], [-FRAC_PI_6, 0.0, 0.0]),
        bone(&[], BODY as u8, [0.0, -2.2, 2.0], [0.0; 3]),
        bone(TAIL_BOX, TAIL as u8, [-0.1, 0.0, 0.0], [-FRAC_PI_6, 0.0, 0.0]),
        bone(HEAD_BOX, BODY as u8, [0.0, -5.0, -2.6], [0.0; 3]),
        bone(RIGHT_EAR_BOX, HEAD as u8, [-1.5, -3.5, -0.5], [0.0; 3]),
        bone(LEFT_EAR_BOX, HEAD as u8, [1.5, -3.5, -0.5], [0.0; 3]),
        bone(&[], BODY as u8, [0.0, -2.5, -2.6], [0.0; 3]),
        bone(&[], FRONTLEGS as u8, [1.0, 1.0, -0.5], [FRAC_PI_8, 0.0, 0.0]),
        bone(LEFT_PAW, LEFT_FRONT_LEG as u8, [0.0, 1.0, 0.0], [-FRAC_PI_8, 0.0, 0.0]),
        bone(&[], FRONTLEGS as u8, [-1.0, 1.0, -0.5], [FRAC_PI_8, 0.0, 0.0]),
        bone(RIGHT_PAW, RIGHT_FRONT_LEG as u8, [0.0, 1.0, 0.0], [-FRAC_PI_8, 0.0, 0.0]),
        bone(&[], ROOT, [0.0, 23.0, 2.0], [0.0; 3]),
        bone(&[], BACKLEGS as u8, [1.5, 0.5, 0.5], [0.0, PI, 0.0]),
        bone(LEFT_HAUNCH, LEFT_HIND_LEG as u8, [1.0, 0.0, 0.5], [0.0, -FRAC_PI_4, 0.0]),
        bone(&[], BACKLEGS as u8, [-1.5, 0.5, 0.5], [0.0, PI, 0.0]),
        bone(RIGHT_HAUNCH, RIGHT_HIND_LEG as u8, [0.5, 0.0, -0.9], [0.0, FRAC_PI_4, 0.0]),
    ];

    /// `RabbitModel.setupAnim` on `BabyRabbitModel`'s parts with
    /// `BabyRabbitAnimation`: the head looks unless the idle tilt plays,
    /// the hop's keyframes from the tick it left the ground and the head
    /// tilt's every 180 to 220 idle ticks (Track 7b's states).
    pub fn pose(m: &Mob, alpha: f32) -> Parts {
        let mut r = Rig::new(BONES);
        let tilt = since(m, m.anim.tilt_start, alpha).filter(|&t| t < IDLE_HEAD_TILT.length * 20.0);
        if tilt.is_none() {
            r.look(HEAD, m);
        }
        if let Some(t) = since(m, m.anim.hop_start, alpha) {
            HOP.apply(&mut r, t);
        }
        if let Some(t) = tilt {
            IDLE_HEAD_TILT.apply(&mut r, t);
        }
        let mut p = r.parts();
        p.skin_all(skins::Skin::one(texture(m)));
        p
    }
}

// ---------------------------------------------------------------- turtle

pub(super) mod turtle {
    use super::*;

    const SKIN: Rgb = [102, 168, 96];
    static BONES: &[Bone] = &[
        bone(
            &[
                jbox([-2.0, -1.0, -2.0], [4.0, 2.0, 4.0], [70, 110, 62], 26).with(Pattern::Mottle),
                jbox([-2.05, 0.4, -2.05], [4.1, 0.65, 4.1], [214, 204, 150], 12),
                jbox([-0.15, -1.05, -1.6], [0.3, 0.05, 3.2], [52, 84, 46], 0),
            ],
            ROOT,
            [0.0, 22.9, 1.0],
            [0.0; 3],
        ),
        bone(
            &[
                jbox([-1.5, -2.0, -3.0], [3.0, 3.0, 3.0], SKIN, 16),
                jbox([-1.6, -1.2, -2.6], [0.1, 0.7, 0.7], EYE, 0),
                jbox([1.5, -1.2, -2.6], [0.1, 0.7, 0.7], EYE, 0),
                face([-1.0, 1.0], [-0.1, 0.15], -3.0, 0.05, [52, 86, 48]),
            ],
            ROOT,
            [0.0, 22.9, -1.0],
            [0.0; 3],
        ),
        bone(&[jbox([-2.0, -0.3, -0.5], [2.0, 0.3, 1.0], SKIN, 14)], ROOT, [-2.0, 23.9, 2.5], [0.0; 3]),
        bone(&[jbox([0.0, -0.3, -0.5], [2.0, 0.3, 1.0], SKIN, 14)], ROOT, [2.0, 23.9, 2.5], [0.0; 3]),
        bone(&[jbox([-2.0, -0.3, -0.5], [2.0, 0.3, 1.0], SKIN, 14)], ROOT, [-2.0, 23.9, -0.5], [0.0; 3]),
        bone(&[jbox([0.0, -0.3, -0.5], [2.0, 0.3, 1.0], SKIN, 14)], ROOT, [2.0, 23.9, -0.5], [0.0; 3]),
    ];

    /// `TurtleModel` (a `QuadrupedModel`): on land the flippers sweep
    /// round at five times the walk position, in water they row.
    pub fn pose(m: &Mob) -> Parts {
        let mut r = Rig::new(BONES);
        let (rh, lh, rf, lf) = (2, 3, 4, 5);
        r.look(1, m);
        r.quadruped_walk(m, [rh, lh, rf, lf], motion::LEG_SWING);
        let (pos, speed) = (m.limb_phase, m.limb_amp);
        if !m.in_water && m.on_ground {
            let (front, hind) = ((pos * 5.0).cos(), (pos * 5.0).cos());
            r.y_rot(rf, -front * 8.0 * speed);
            r.y_rot(lf, front * 8.0 * speed);
            r.y_rot(rh, -hind * 3.0 * speed);
            r.y_rot(lh, hind * 3.0 * speed);
        } else {
            let swing = (pos * motion::WALK_FREQ * 0.6).cos() * 0.5 * speed;
            r.x_rot(rh, swing);
            r.x_rot(lh, -swing);
            r.z_rot(rf, -swing);
            r.z_rot(lf, swing);
        }
        r.parts()
    }
}

// ---------------------------------------------------------------- axolotl

#[allow(dead_code)]
pub(super) mod axolotl {
    use super::*;

    pub const BODY: usize = 1;
    pub const RIGHT_FRONT_LEG: usize = 2;
    pub const RIGHT_HIND_LEG: usize = 3;
    pub const LEFT_FRONT_LEG: usize = 5;
    pub const LEFT_HIND_LEG: usize = 6;
    pub const TAIL: usize = 7;
    pub const HEAD: usize = 8;
    pub const LEFT_GILLS: usize = 9;
    pub const RIGHT_GILLS: usize = 10;
    pub const TOP_GILLS: usize = 11;

    include!("keyframe_defs/axolotl_baby.rs");

    /// The body colours `aquatic`'s variants repaint, and the gills'.
    const SKIN: Rgb = [237, 160, 184];
    const FIN: Rgb = [243, 179, 198];
    const GILL: Rgb = super::super::aquatic::AXOLOTL_GILL;
    const LEG: &[Cuboid] = &[jbox([0.0, -0.15, -0.5], [3.0, 0.3, 1.0], [235, 151, 183], 12)];
    static BONES: &[Bone] = &[
        bone(&[], ROOT, [0.0, 24.0, 0.0], [0.0; 3]),
        bone(
            &[
                jbox([-2.0, -0.75, -2.75], [4.0, 2.0, 6.0], SKIN, 14),
                jbox([-0.15, -1.75, -2.75], [0.3, 1.0, 5.0], FIN, 10),
            ],
            0,
            [0.0, -1.25, 1.75],
            [0.0; 3],
        ),
        bone(&[jbox([-3.0, -0.15, -0.5], [3.0, 0.3, 1.0], [235, 151, 183], 12)], 1, [-2.0, 0.25, -1.25], [0.0; 3]),
        bone(&[], 1, [-2.0, 0.25, 1.75], [0.0, FRAC_PI_2, FRAC_PI_2]),
        bone(LEG, 3, [0.0; 3], [-FRAC_PI_2, 0.0, FRAC_PI_2]),
        bone(LEG, 1, [2.0, 0.25, -1.25], [0.0; 3]),
        bone(LEG, 1, [2.0, 0.25, 1.75], [0.0; 3]),
        bone(&[jbox([-0.15, -1.5, -1.0], [0.3, 3.0, 8.0], FIN, 14)], 1, [0.0, -0.25, 3.25], [0.0; 3]),
        bone(
            &[
                jbox([-3.0, -2.0, -4.0], [6.0, 3.0, 4.0], SKIN, 14),
                // Eyes with glints on the face's corners and a smile.
                face([-2.6, -1.6], [-1.4, -0.4], -4.0, 0.1, [22, 20, 29]),
                face([1.6, 2.6], [-1.4, -0.4], -4.0, 0.1, [22, 20, 29]),
                face([-2.35, -2.05], [-1.3, -1.0], -4.1, 0.05, [236, 230, 236]),
                face([2.05, 2.35], [-1.3, -1.0], -4.1, 0.05, [236, 230, 236]),
                face([-1.2, 1.2], [0.2, 0.45], -4.0, 0.05, [150, 92, 112]),
            ],
            1,
            [0.0, 0.25, -2.75],
            [0.0; 3],
        ),
        bone(&[jbox([0.0, -3.5, -0.15], [3.0, 5.0, 0.3], GILL, 0)], HEAD as u8, [3.0, -0.5, -2.0], [0.0; 3]),
        bone(&[jbox([-3.0, -3.5, -0.15], [3.0, 5.0, 0.3], GILL, 0)], HEAD as u8, [-3.0, -0.5, -2.0], [0.0; 3]),
        bone(&[jbox([-3.0, -3.0, -0.15], [6.0, 3.0, 0.3], GILL, 0)], HEAD as u8, [0.0, -2.0, -2.0], [0.0; 3]),
    ];

    /// `BabyAxolotlModel.setupAnim`: one `BabyAxolotlAnimation` at a time,
    /// as `Axolotl.setupAnimationStates` picks it (playing dead; moving:
    /// swimming, walking on the floor or under water; still: floating,
    /// resting on the floor under water or on land). The walk runs on the
    /// walk (`applyWalk(pos, speed, 15, 30)`) and, as Java's model writes
    /// it, so does the underwater walk's keyframes on the walk's state.
    pub fn pose(m: &Mob, alpha: f32) -> Parts {
        use crate::entity::mob_anim::AxolotlAnim as A;
        let mut r = Rig::new(BONES);
        let t = since(m, m.anim.axolotl_start, alpha).unwrap_or(0.0);
        match m.anim.axolotl {
            A::PlayDead => BABY_AXOLOTL_PLAY_DEAD.apply(&mut r, t),
            A::Swim => BABY_AXOLOTL_SWIM.apply(&mut r, t),
            A::Walk => {
                AXOLOTL_WALK_FLOOR.apply_walk(&mut r, m.limb_phase, m.limb_amp, 15.0, 30.0);
                WALK_FLOOR_UNDERWATER.apply(&mut r, t);
            }
            A::WalkUnderWater => {}
            A::IdleUnderWater => IDLE_UNDERWATER.apply(&mut r, t),
            A::IdleFloorUnderWater => IDLE_FLOOR_UNDERWATER.apply(&mut r, t),
            A::IdleFloor => BABY_AXOLOTL_IDLE_FLOOR.apply(&mut r, t),
        }
        r.parts()
    }
}

// ---------------------------------------------------------------- squid

pub(super) mod squid {
    use super::*;

    const SKIN: Rgb = [49, 71, 80];
    const TENTACLE: &[Cuboid] = &[jbox([-1.0, -0.5, -1.0], [2.0, 6.0, 2.0], SKIN, 16)];
    macro_rules! tentacle {
        ($i:expr) => {{
            let a = $i as f32 * PI * 2.0 / 8.0;
            bone(TENTACLE, ROOT, [0.0, 18.5, 0.0], [0.0, -a + FRAC_PI_2, 0.0])
        }};
    }
    /// Tentacle `i` stands at `(cos(a) * 3, 18.5, sin(a) * 3)`, `a` an eighth
    /// of a turn each; the offsets are filled in at pose time.
    static BONES: &[Bone] = &[
        bone(
            &[
                jbox([-4.0, -5.0, -4.0], [8.0, 10.0, 8.0], SKIN, 22),
                // Eyes with dark pupils, the mantle's stripes and a beak.
                face([-3.0, -1.0], [1.0, 3.0], -4.0, 0.1, [232, 232, 232]),
                face([1.0, 3.0], [1.0, 3.0], -4.0, 0.1, [232, 232, 232]),
                face([-2.0, -1.0], [2.0, 3.0], -4.1, 0.1, [15, 20, 23]),
                face([1.0, 2.0], [2.0, 3.0], -4.1, 0.1, [15, 20, 23]),
                jbox([-4.05, -5.05, -0.5], [8.1, 5.0, 1.0], super::super::aquatic::SQUID_STRIPE, 0),
                face([-0.6, 0.6], [4.3, 4.9], -4.0, 0.05, [30, 34, 36]),
            ],
            ROOT,
            [0.0, 13.0, 0.0],
            [0.0; 3],
        ),
        tentacle!(0),
        tentacle!(1),
        tentacle!(2),
        tentacle!(3),
        tentacle!(4),
        tentacle!(5),
        tentacle!(6),
        tentacle!(7),
    ];

    /// `SquidModel`: every tentacle opens by `tentacleAngle`;
    /// `SquidRenderer.setupRotations` turns the baby about a quarter block
    /// up by `xBodyRot` then `zBodyRot`, the model set 0.6 blocks below.
    pub fn pose(m: &Mob, alpha: f32) -> Parts {
        use crate::entity::mob_anim::lerp;
        let mut r = Rig::new(BONES);
        let a = &m.anim;
        let open = lerp(alpha, a.o_tentacle_angle, a.tentacle_angle);
        for i in 0..8 {
            let angle = i as f32 * PI * 2.0 / 8.0;
            r.at[1 + i] = [angle.cos() * 3.0, 18.5, angle.sin() * 3.0];
            r.x_rot(1 + i, open);
        }
        let mut p = r.parts();
        let (x, z) = (lerp(alpha, a.o_x_body_rot, a.x_body_rot), lerp(alpha, a.o_z_body_rot, a.z_body_rot));
        let turn = Quat::from_rotation_x(-x.to_radians()) * Quat::from_rotation_y(z.to_radians());
        p.transform(Vec3::new(0.0, 4.0, 0.0) + turn * Vec3::new(0.0, -9.6, 0.0), turn);
        p
    }
}

// ---------------------------------------------------------------- dolphin

pub(super) mod dolphin {
    use super::*;

    const BODY: usize = 0;
    const TAIL: usize = 5;
    const TAIL_FIN: usize = 6;

    const GREY: Rgb = [128, 155, 165];
    const FIN: Rgb = [116, 146, 156];
    const FLIPPER: &[Cuboid] = &[jbox([-0.5, -1.5, -0.5], [1.0, 3.0, 6.0], FIN, 10)];
    static BONES: &[Bone] = &[
        bone(
            &[
                jbox([-3.0, -2.5, -4.0], [6.0, 5.0, 8.0], GREY, 14),
                // A paler belly.
                face([-2.5, 2.5], [0.5, 2.5], -4.0, 0.05, [186, 204, 208]),
            ],
            ROOT,
            [0.0, 21.5, 0.0],
            [0.0; 3],
        ),
        bone(
            &[
                jbox([-3.0, -3.5, -4.0], [6.0, 5.0, 4.0], [140, 164, 172], 12),
                // Eyes on the sides and the smile along the jaw.
                jbox([-3.05, -1.9, -3.0], [0.05, 0.8, 0.8], [20, 25, 29], 0),
                jbox([3.0, -1.9, -3.0], [0.05, 0.8, 0.8], [20, 25, 29], 0),
                face([-1.5, 1.5], [0.3, 0.55], -4.0, 0.05, [80, 100, 108]),
            ],
            BODY as u8,
            [0.0, 1.0, -4.0],
            [0.0; 3],
        ),
        bone(&[jbox([-1.0, -1.0, -2.0], [2.0, 2.0, 2.0], [150, 172, 178], 10)], 1, [0.0, 0.5, -4.0], [0.0; 3]),
        bone(FLIPPER, BODY as u8, [1.8, 0.85, -2.6], [0.8727, 0.0, 1.7017]),
        bone(FLIPPER, BODY as u8, [-1.8, 0.85, -2.6], [0.8727, 0.0, -1.7017]),
        bone(&[jbox([-2.0, -1.5, 0.0], [4.0, 3.0, 7.0], GREY, 12)], BODY as u8, [0.0, 1.0, 4.0], [0.0; 3]),
        bone(&[jbox([-4.0, -0.5, -1.0], [8.0, 1.0, 4.0], [124, 150, 160], 10)], TAIL as u8, [0.0, 0.0, 6.0], [0.0; 3]),
        bone(
            &[jbox([-0.5, -1.0, 1.0], [1.0, 3.0, 4.0], [110, 140, 152], 10)],
            BODY as u8,
            [0.0, -1.0, -2.7],
            [0.8727, 0.0, 0.0],
        ),
    ];

    /// `DolphinModel` on `BabyDolphinModel`'s parts: the body pitches with
    /// its swimming pitch and turns with its head; moving, it rocks on
    /// `cos(ageInTicks * 0.3)` and the tail and fluke beat.
    pub fn pose(m: &Mob, time: f32) -> Parts {
        let mut r = Rig::new(BONES);
        let age = age_ticks(time);
        r.x_rot(BODY, m.move_ctl.pitch.to_radians());
        r.y_rot(BODY, m.head_yaw);
        if m.limb_amp > 1e-3 {
            r.rot[BODY][0] += -0.05 - 0.05 * (age * 0.3).cos();
            r.x_rot(TAIL, -0.1 * (age * 0.3).cos());
            r.x_rot(TAIL_FIN, -0.2 * (age * 0.3).cos());
        }
        r.parts()
    }
}

// ---------------------------------------------------------------- armadillo

#[allow(dead_code)]
pub(super) mod armadillo {
    use super::super::mob_skins::armadillo as art;
    use super::*;

    pub const BODY: usize = 0;
    pub const TAIL: usize = 1;
    pub const HEAD: usize = 3;
    pub const RIGHT_EAR: usize = 5;
    pub const LEFT_EAR: usize = 6;
    pub const RIGHT_HIND_LEG: usize = 7;
    pub const LEFT_HIND_LEG: usize = 8;
    pub const RIGHT_FRONT_LEG: usize = 9;
    pub const LEFT_FRONT_LEG: usize = 10;
    pub const CUBE: usize = 11;

    include!("keyframe_defs/armadillo_baby.rs");

    /// `ArmadilloModel` on `BabyArmadilloModel`'s parts: walking, the head
    /// looks (yaw within 32.5 degrees, pitch -22.5 to 25) and the baby walk
    /// keyframes run (`applyWalk(pos, speed, 16.5, 2.5)`). v1.0 gap Track
    /// 7d: hidden in its shell (`ArmadilloState.shouldHideInShell`: rolling
    /// after 5 ticks, scared, unrolling for its first 26) the ball (`cube`)
    /// shows, the body's own boxes, the hind legs and the tail don't, and the
    /// head and front legs stay drawn where the keyframes tuck them: the
    /// roll-up while it rolls, the roll-out while it unrolls and, scared,
    /// the peek, which a peek restarts and which otherwise holds its last
    /// frame (`Armadillo.setupAnimationStates` fast-forwards it to its end).
    pub fn pose(m: &Mob, alpha: f32) -> Parts {
        use crate::entity::armadillo as a;
        let mut r = Rig::new(art::BABY);
        let s = m.armadillo.as_ref();
        let (state, ticks) = s.map_or((a::IDLE, 0), |s| (s.pose, s.pose_ticks));
        let hidden = match state {
            a::ROLLING => ticks > 5,
            a::SCARED => true,
            a::UNROLLING => ticks < 26,
            _ => false,
        };
        r.skip[BODY] = hidden;
        r.shown[LEFT_HIND_LEG] = !hidden;
        r.shown[RIGHT_HIND_LEG] = !hidden;
        r.shown[TAIL] = !hidden;
        r.shown[CUBE] = hidden;
        if !hidden {
            r.x_rot(HEAD, (-m.head_pitch.to_degrees()).clamp(-22.5, 25.0).to_radians());
            r.y_rot(HEAD, m.head_yaw.to_degrees().clamp(-32.5, 32.5).to_radians());
            ARMADILLO_BABY_WALK.apply_walk(&mut r, m.limb_phase, m.limb_amp, 16.5, 2.5);
        }
        let t = f32::from(ticks) + alpha;
        match state {
            a::ROLLING => ARMADILLO_BABY_ROLL_UP.apply(&mut r, t),
            a::UNROLLING => ARMADILLO_BABY_ROLL_OUT.apply(&mut r, t),
            a::SCARED => {
                // `peeking` counts a peek's 50 ticks down; between peeks the
                // animation rests on its last keyframe.
                let peek = s.map_or(0, |s| s.peeking);
                let t = if peek > 0 { f32::from(50 - peek.min(50)) + alpha } else { 50.0 };
                ARMADILLO_BABY_PEEK.apply(&mut r, t);
            }
            _ => {}
        }
        let mut p = r.parts();
        p.skin_all(skins::Skin::one(skins::land_air::ARMADILLO_BABY));
        p
    }
}

// ---------------------------------------------------------------- zombie villager

pub(super) mod zombie_villager {
    use super::*;

    const BODY: usize = 0;
    const LEFT_LEG: usize = 1;
    const RIGHT_LEG: usize = 2;
    const LEFT_ARM: usize = 3;
    const RIGHT_ARM: usize = 4;
    const HEAD: usize = 5;
    const NOSE: usize = 6;
    const HAT: usize = 7;
    const HAT_RIM: usize = 8;

    const SKIN: Rgb = [92, 148, 78];
    const ROBE: Rgb = super::super::villager_outfit::ROBE;

    /// Box art rasterised onto `BabyZombieVillagerModel`'s 64 × 64 nets
    /// by `villager_outfit::paint_baby`.
    pub(in crate::entity::model) const BODY_ART: &[Cuboid] = &[
        jbox([-2.0, -2.75, -1.5], [4.0, 5.0, 3.0], ROBE, 30).with(Pattern::Cloth),
        jboxg([-2.0, -2.75, -1.5], [4.0, 6.0, 3.0], 0.1, ROBE, 30).with(Pattern::Cloth),
        jbox([-2.15, 1.0, -1.65], [4.3, 0.5, 3.3], super::super::villager_outfit::BELT, 10),
    ];
    pub(in crate::entity::model) const ARM_ART: &[Cuboid] = &[
        jbox([-1.0, -0.5, -1.0], [2.0, 2.5, 2.0], ROBE, 30).with(Pattern::Cloth),
        jbox([-1.0, 2.0, -1.0], [2.0, 2.5, 2.0], SKIN, 24).with(Pattern::Rot),
    ];
    pub(in crate::entity::model) const LEG_ART: &[Cuboid] =
        &[jbox([-1.0, -0.5, -1.0], [2.0, 3.0, 2.0], super::super::villager_outfit::LEGS, 28).with(Pattern::Cloth)];
    pub(in crate::entity::model) const HEAD_ART: &[Cuboid] = &[
        jbox([-4.0, -8.0, -3.5], [8.0, 8.0, 7.0], SKIN, 24).with(Pattern::Rot),
        face([-3.0, -1.0], [-4.5, -3.5], -3.5, 0.1, [160, 40, 36]),
        face([1.0, 3.0], [-4.5, -3.5], -3.5, 0.1, [160, 40, 36]),
        face([-3.0, 3.0], [-5.6, -5.0], -3.5, 0.1, [40, 28, 22]),
        face([-1.5, 1.5], [-1.2, -0.8], -3.5, 0.05, [40, 28, 22]),
    ];
    pub(in crate::entity::model) const NOSE_ART: &[Cuboid] =
        &[jbox([-1.0, -1.0, -0.5], [2.0, 2.0, 1.0], [70, 120, 58], 22)];

    /// v1.3 Track 1: `BabyZombieVillagerModel.createBodyLayer`'s boxes with
    /// their `texOffs` (64 × 64).
    pub(in crate::entity::model) const TV_BODY: &[Cuboid] = &[
        jtex([-2.0, -2.75, -1.5], [4.0, 5.0, 3.0], [0, 15]),
        jtexg([-2.0, -2.75, -1.5], [4.0, 6.0, 3.0], 0.1, [16, 22]),
    ];
    pub(in crate::entity::model) const TV_LEFT_LEG: &[Cuboid] = &[jtex([-1.0, -0.5, -1.0], [2.0, 3.0, 2.0], [0, 23])];
    pub(in crate::entity::model) const TV_RIGHT_LEG: &[Cuboid] = &[jtex([-1.0, -0.5, -1.0], [2.0, 3.0, 2.0], [8, 23])];
    pub(in crate::entity::model) const TV_LEFT_ARM: &[Cuboid] = &[jtex([-1.0, -0.5, -1.0], [2.0, 5.0, 2.0], [16, 15])];
    pub(in crate::entity::model) const TV_RIGHT_ARM: &[Cuboid] = &[jtex([-1.0, -0.5, -1.0], [2.0, 5.0, 2.0], [24, 15])];
    pub(in crate::entity::model) const TV_HEAD: &[Cuboid] = &[jtex([-4.0, -8.0, -3.5], [8.0, 8.0, 7.0], [0, 0])];
    pub(in crate::entity::model) const TV_NOSE: &[Cuboid] = &[jtex([-1.0, -1.0, -0.5], [2.0, 2.0, 1.0], [23, 0])];
    pub(in crate::entity::model) const TV_HAT: &[Cuboid] = &[jtexg([-4.0, -4.0, -3.5], [8.0, 8.0, 7.0], 0.3, [0, 31])];
    pub(in crate::entity::model) const TV_RIM: &[Cuboid] = &[jtex([-7.0, -0.5, -6.0], [14.0, 1.0, 12.0], [0, 46])];

    static BONES: &[Bone] = &[
        bone(TV_BODY, ROOT, [0.0, 18.75, 0.0], [0.0; 3]),
        bone(TV_LEFT_LEG, ROOT, [1.0, 21.5, 0.0], [0.0; 3]),
        bone(TV_RIGHT_LEG, ROOT, [-1.0, 21.5, 0.0], [0.0; 3]),
        bone(TV_LEFT_ARM, ROOT, [3.0, 15.5, 0.0], [0.0; 3]),
        bone(TV_RIGHT_ARM, ROOT, [-3.0, 15.5, 0.0], [0.0; 3]),
        bone(TV_HEAD, ROOT, [0.0, 16.0, 0.0], [0.0; 3]),
        bone(TV_NOSE, HEAD as u8, [0.0, -1.0, -4.0], [0.0; 3]),
        bone(TV_HAT, HEAD as u8, [0.0, -4.0, 0.0], [0.0; 3]),
        bone(TV_RIM, HEAD as u8, [0.0, -4.5, 0.0], [0.0; 3]),
    ];

    /// `ZombieVillagerModel` on `BabyZombieVillagerModel`'s parts: a
    /// humanoid's walk with `animateZombieArms` (raised, higher while
    /// chasing) and the idle bob; it shakes while it is cured.
    pub fn pose(m: &Mob, time: f32) -> Parts {
        let mut r = Rig::new(BONES);
        r.look(HEAD, m);
        let h = zombie_limbs(m, time, true);
        r.y_rot(BODY, h.body_y);
        r.x_rot(LEFT_LEG, h.left_leg);
        r.x_rot(RIGHT_LEG, h.right_leg);
        r.rot[LEFT_ARM] = [h.left_arm.x, h.left_arm.y, h.left_arm.z];
        r.rot[RIGHT_ARM] = [h.right_arm.x, h.right_arm.y, h.right_arm.z];
        let mut p = r.parts();
        let (head_skin, skin) = super::super::villager_outfit::skins_for_baby(m, true);
        p.skin_all(skin);
        for i in [HEAD, NOSE, HAT, HAT_RIM] {
            p.data[i].skin = head_skin;
        }
        let head = p[HEAD];
        super::super::villager_outfit::dress_baby_standoff(m, &mut p, head);
        if m.convert_left > 0.0 {
            p.transform(Vec3::new((time * 18.0).sin() * 1.5, 0.0, 0.0), Quat::IDENTITY);
        }
        p
    }
}

// ---------------------------------------------------------------- snifflet

pub(super) mod snifflet {
    use super::super::mob_skins::sniffer as art;
    use super::*;

    const BODY: usize = 1;
    const HEAD: usize = 2;
    const LEFT_EAR: usize = 3;
    const RIGHT_EAR: usize = 4;
    const NOSE: usize = 5;
    const RIGHT_FRONT_LEG: usize = 7;
    const RIGHT_MID_LEG: usize = 8;
    const RIGHT_HIND_LEG: usize = 9;
    const LEFT_FRONT_LEG: usize = 10;
    const LEFT_MID_LEG: usize = 11;
    const LEFT_HIND_LEG: usize = 12;

    include!("keyframe_defs/sniffer.rs");

    /// `SnifferModel` on `SniffletModel`'s parts, as `SnifferRenderer`
    /// draws a snifflet (v1.0 gap Track 7d: with `SnifferModel` itself, so
    /// `SniffletModel`'s `BABY_TRANSFORM`, which Track 7c applied, never
    /// runs in 26.3): the head looks; the walk keyframes run on the walk,
    /// the searching walk while it searches (`applyWalk(pos, speed, 9,
    /// 100)`), and the digging, long sniff, standing up, happy and scenting
    /// keyframes from the time in its state, each added to the pose.
    pub fn pose(m: &Mob, alpha: f32) -> Parts {
        use crate::entity::sniffer as s;
        let mut r = Rig::new(art::BABY);
        r.x_rot(HEAD, head_x(m));
        r.y_rot(HEAD, m.head_yaw);
        let (state, elapsed) = m.sniffer.as_ref().map_or((s::IDLE, 0), |s| (s.pose, s.elapsed));
        let walk = if state == s::SEARCHING { &SNIFFER_SNIFF_SEARCH } else { &SNIFFER_WALK };
        walk.apply_walk(&mut r, m.limb_phase, m.limb_amp, 9.0, 100.0);
        let t = f32::from(elapsed) + alpha;
        match state {
            s::DIGGING => SNIFFER_DIG.apply(&mut r, t),
            s::SNIFFING => SNIFFER_LONGSNIFF.apply(&mut r, t),
            s::RISING => SNIFFER_STAND_UP.apply(&mut r, t),
            s::HAPPY => SNIFFER_HAPPY.apply(&mut r, t),
            s::SCENTING => SNIFFER_SNIFFSNIFF.apply(&mut r, t),
            _ => {}
        }
        let mut p = r.parts();
        p.skin_all(skins::Skin::one(skins::land_air::SNIFFLET));
        p
    }
}

// ---------------------------------------------------------------- nautilus

pub(super) mod nautilus {
    use super::*;

    pub const BODY: usize = 2;
    pub const UPPER_MOUTH: usize = 3;
    pub const INNER_MOUTH: usize = 4;
    pub const LOWER_MOUTH: usize = 5;

    include!("keyframe_defs/nautilus.rs");

    /// v1.3 Track 1: `NautilusModel.createBabyBodyLayer`'s boxes with their
    /// `texOffs` (64 × 64): upper/lower shell + back plane, body + back plane,
    /// and the three mouth parts.
    const SHELL_BOXES: &[Cuboid] = &[
        jtex([-6.0, -4.0, -1.0], [7.0, 4.0, 7.0], [0, 0]),
        jtex([-6.0, 0.0, -1.0], [7.0, 4.0, 9.0], [0, 11]),
        jtex([-6.0, 0.0, 5.0], [7.0, 4.0, 0.0], [23, 11]),
    ];
    const BODY_BOXES: &[Cuboid] =
        &[jtex([-2.5, -3.01, -1.0], [5.0, 4.0, 7.0], [0, 24]), jtex([-2.5, -3.01, 4.1], [5.0, 4.0, 0.0], [0, 35])];
    const UPPER_MOUTH_BOX: &[Cuboid] = &[jtexg([-2.5, -1.0, 0.0], [5.0, 2.0, 2.0], -0.001, [24, 24])];
    const INNER_MOUTH_BOX: &[Cuboid] = &[jtex([-1.5, -1.0, -1.0], [3.0, 2.0, 2.0], [24, 32])];
    const LOWER_MOUTH_BOX: &[Cuboid] = &[jtexg([-2.5, -1.0, 0.0], [5.0, 2.0, 2.0], -0.001, [24, 28])];

    /// The eight nets, in `skin_art::nautilus_baby`'s order.
    pub(in crate::entity::model) const NETS: [skins::TexBox; 8] = {
        const fn net(c: Cuboid) -> skins::TexBox {
            match c.tex {
                Some(t) => t,
                None => panic!("untextured baby nautilus box"),
            }
        }
        [
            net(SHELL_BOXES[0]),
            net(SHELL_BOXES[1]),
            net(SHELL_BOXES[2]),
            net(BODY_BOXES[0]),
            net(BODY_BOXES[1]),
            net(UPPER_MOUTH_BOX[0]),
            net(INNER_MOUTH_BOX[0]),
            net(LOWER_MOUTH_BOX[0]),
        ]
    };

    static BONES: &[Bone] = &[
        bone(&[], ROOT, [-0.5, 28.0, -0.5], [0.0; 3]),
        bone(SHELL_BOXES, 0, [3.0, -8.0, -2.0], [0.0; 3]),
        bone(BODY_BOXES, 0, [0.5, -5.0, 3.0], [0.0; 3]),
        bone(UPPER_MOUTH_BOX, BODY as u8, [0.0, -2.01, 3.9], [0.0; 3]),
        bone(INNER_MOUTH_BOX, BODY as u8, [0.0, -1.01, 4.9], [0.0; 3]),
        bone(LOWER_MOUTH_BOX, BODY as u8, [0.0, -0.01, 3.9], [0.0; 3]),
    ];

    /// `NautilusModel` on its baby mesh: the body turns toward the look
    /// (within 10 degrees each way) and the swim keyframes run on the walk
    /// position plus a fifth of `ageInTicks` (`applyWalk(.., speed + 0.2,
    /// 2, 3)`). As in Java, the mouth is at the back: a nautilus swims
    /// shell first.
    pub fn pose(m: &Mob, time: f32) -> Parts {
        let mut r = Rig::new(BONES);
        r.y_rot(BODY, m.head_yaw.to_degrees().clamp(-10.0, 10.0).to_radians());
        r.x_rot(BODY, (-m.head_pitch.to_degrees()).clamp(-10.0, 10.0).to_radians());
        SWIMMING.apply_walk(&mut r, m.limb_phase + age_ticks(time) / 5.0, m.limb_amp + 0.2, 2.0, 3.0);
        let mut p = r.parts();
        p.skin_all(skins::Skin::one(skins::NAUTILUS_BABY));
        p
    }
}
