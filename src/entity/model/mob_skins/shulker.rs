//! v1.14 Track 11: the shulker on Java 26.4.1's `ShulkerModel` (64 × 64,
//! one texture undyed and one for each dye) and its bullet on
//! `ShulkerBulletModel` (64 × 32, `shulker/spark`).

use std::f32::consts::{FRAC_PI_2, PI};

use super::super::rig::{Bone, ROOT, Rig, bone, jtex};
use super::*;
use crate::world::end_blocks::Dir;
use skins::blended::{Blend, Mode};

const ZERO: [f32; 3] = [0.0; 3];
const LID: usize = 0;
const HEAD: usize = 2;

static S_LID: &[Cuboid] = &[jtex([-8.0, -16.0, -8.0], [16.0, 12.0, 16.0], [0, 0])];
static S_BASE: &[Cuboid] = &[jtex([-8.0, -8.0, -8.0], [16.0, 8.0, 16.0], [0, 28])];
static S_HEAD: &[Cuboid] = &[jtex([-3.0, 0.0, -3.0], [6.0; 3], [0, 52])];

pub(in crate::entity::model) static BONES: &[Bone] = &[
    bone(S_LID, ROOT, [0.0, 24.0, 0.0], ZERO),
    bone(S_BASE, ROOT, [0.0, 24.0, 0.0], ZERO),
    bone(S_HEAD, ROOT, [0.0, 12.0, 0.0], ZERO),
];

/// `Direction.getRotation`: from upright to standing out of a face.
fn standing(out: Dir) -> Quat {
    let quarter = Quat::from_rotation_x(FRAC_PI_2);
    match out {
        Dir::Up => Quat::IDENTITY,
        Dir::Down => Quat::from_rotation_x(PI),
        Dir::South => quarter,
        Dir::North => quarter * Quat::from_rotation_z(PI),
        Dir::West => quarter * Quat::from_rotation_z(FRAC_PI_2),
        Dir::East => quarter * Quat::from_rotation_z(-FRAC_PI_2),
    }
}

/// `ShulkerModel.setupAnim`: the lid rises `8 - 8 * sin((0.5 + peek) * pi)`
/// pixels, bobbing `sin(ageInTicks * 0.1) * 0.7` once more than half open,
/// and past 0.3 open twists by `q^4 * pi / 8`, `q = sin(..) - 1`.
/// `ShulkerRenderer.setupRotations` turns the shell half round (the head
/// turns back) and stands it out of the face it clings to, about the
/// middle of its cell.
pub(in crate::entity::model) fn pose(m: &Mob, time: f32, alpha: f32) -> Parts {
    let (attach, amount) =
        m.shulker().map_or((Dir::Down, 0.0), |s| (s.attach, s.amount_before + (s.amount - s.amount_before) * alpha));
    let bs = (0.5 + amount) * PI;
    let q = bs.sin() - 1.0;
    let bob = if bs > PI { (age_ticks(time) * 0.1).sin() * 0.7 } else { 0.0 };
    let mut r = Rig::new(BONES);
    r.at[LID][1] = 16.0 + bs.sin() * 8.0 + bob;
    r.y_rot(LID, if amount > 0.3 { q * q * q * q * PI * 0.125 } else { 0.0 });
    r.look(HEAD, m);
    r.rot[HEAD][1] -= PI;
    let mut p = r.parts();
    let color = m.shulker().and_then(|s| s.color);
    p.skin_all(skins::Skin::one(color.map_or(skins::SHULKER, |c| skins::SHULKER_DYED + c as Tex)));
    p.turn_about(Vec3::new(0.0, 8.0, 0.0), standing(attach.opposite()) * Quat::from_rotation_y(PI));
    p
}

// ---------------------------------------------------------------- bullet

/// `ShulkerBulletModel`: three crossed slabs.
static BULLET: &[Cuboid] = &[
    jtex([-4.0, -4.0, -1.0], [8.0, 8.0, 2.0], [0, 0]),
    jtex([-1.0, -4.0, -4.0], [2.0, 8.0, 8.0], [0, 10]),
    jtex([-4.0, -1.0, -4.0], [8.0, 2.0, 8.0], [20, 0]),
];
static BULLET_BONES: &[Bone] = &[bone(BULLET, ROOT, [0.0, 24.0, 0.0], ZERO)];

/// `ShulkerBulletRenderer`: the spark at half size tumbling about its
/// middle, inside a halo of itself half as large again at an alpha of 38,
/// both at block light 15.
pub fn build_shulker_bullets(
    bullets: &[crate::entity::shulker::Bullet],
    camera: DVec3,
    time: f32,
    alpha: f64,
    out: &mut EntityMesh,
) {
    let age = age_ticks(time);
    // `scale(-0.5, -0.5, 0.5)` turns Java's model round: this game's half
    // turn about X and another about Y.
    let rot = Quat::from_rotation_y((age * 0.1).sin() * PI)
        * Quat::from_rotation_x((age * 0.1).cos() * PI)
        * Quat::from_rotation_z((age * 0.15).sin() * TAU)
        * Quat::from_rotation_y(PI);
    let halo = Blend { color: [255, 255, 255, 38], ..Blend::new(skins::SHULKER_SPARK, Mode::Mix) };
    for b in bullets {
        let origin = (b.previous_pos.lerp(b.pos, alpha) - camera).as_vec3() + Vec3::Y * 0.15;
        // Java also turns the model to its heading (`xRot`, `yRot`) inside
        // the tumble, which hides it: the three slabs look alike from every
        // side.
        let frame = |size: f32| BoxFrame::new(&|v: Vec3| origin + rot * v * size / 16.0, rot);
        let (solid, light) = (frame(0.5), ([255, 0, 0, 0], 255));
        for c in BULLET {
            let tex = c.tex.as_ref().expect("a textured box");
            let skin = (skins::Skin::one(skins::SHULKER_SPARK), None);
            skins::push(out, c, tex, skin, &solid, light, ([0.0; 3], 0.0));
            skins::blended::push(out, c, &halo, None, &frame(0.75), light);
        }
    }
}

// ---------------------------------------------------------------- art

const SHELL: Rgb = [152, 108, 154];
const SKIN: Rgb = [226, 214, 150];
const SKIN_DARK: Rgb = [184, 168, 104];
const EYE: Rgb = [44, 38, 62];

/// Where the lid laps over the base, in the four rows they share: a post
/// at each corner, tapering down either side of a broad tongue of the
/// base's. Lid and base meet along it and never overlap.
fn lapped(across: i32, row: i32) -> bool {
    let edge = across.min(15 - across);
    edge < [5, 5, 4, 3][row as usize & 3]
}

/// How light the shell is at a texel of its plates.
fn plate(at: &At) -> Option<f32> {
    let across = if at.side() { at.depth() } else { at.col() };
    let (row, edge) = (at.row(), across.min(15 - across));
    if at.top() || at.bottom() {
        let ring = at.inset().min(at.depth().min(15 - at.depth()));
        if at.bone == LID && at.bottom() || at.bone == 1 && at.top() {
            // Only the thickness of the shell's wall shows from inside, under
            // the lid's posts and on the base's tongues.
            let (x, z) = (at.col(), at.depth());
            let post = |across: i32| if at.bone == LID { lapped(across, 3) } else { !lapped(across, 0) };
            let wall = at.inset() == 0 && post(z) || z.min(15 - z) == 0 && post(x);
            return wall.then_some(0.55);
        }
        if at.bottom() {
            return Some(if ring % 4 == 0 { 0.7 } else { 0.8 });
        }
        return Some(match ring {
            0 => 1.14,
            1 => 0.72,
            5 => 0.78,
            6 | 7 => 1.2,
            _ => 1.0,
        });
    }
    if at.bone == LID {
        if row >= 8 && !lapped(across, row - 8) {
            return None;
        }
        let lap = |x: i32, y: i32| (0..4).contains(&y) && lapped(x, y);
        let lip = row >= 8 && !(lap(across, row - 7) && lap(across - 1, row - 8) && lap(across + 1, row - 8));
        return Some(match (row, edge) {
            _ if lip => 1.22,
            (0, _) => 1.14,
            (1, _) => 0.76,
            (_, 0) => 0.86,
            (3..=6, 4) => 0.78,
            _ => 1.0,
        });
    }
    if row < 4 && lapped(across, row) {
        return None;
    }
    let lip = row < 4 && (row == 0 || lapped(across - 1, row) || lapped(across + 1, row) || lapped(across, row - 1));
    Some(match (row, edge) {
        (7, _) => 0.7,
        _ if lip => 1.16,
        (4, _) => 0.74,
        (_, 0) => 0.86,
        _ => 0.95,
    })
}

fn texel(shell: Rgb, at: &At) -> Option<Rgba> {
    if at.bone == HEAD {
        let (row, inset) = (at.row(), at.inset());
        let c = if at.front() && (2..=3).contains(&row) && inset <= 1 {
            // Heavy-lidded eyes at its corners.
            if row == 2 && inset == 0 { SKIN_DARK } else { EYE }
        } else if at.front() && row == 5 && inset == 2 || at.top() && (at.depth() + at.col()) % 5 == 0 || at.bottom() {
            // The corners of its mouth, its scalp's mottling and its neck.
            SKIN_DARK
        } else {
            mix(SKIN, SKIN_DARK, row as f32 / 9.0)
        };
        return Some(speckle(c, at, 0.05));
    }
    let k = plate(at)?;
    // Shade the plates in the shell's own hue: lighter toward white.
    let c = if k > 1.0 { mix(shell, [255; 3], (k - 1.0) * 1.3) } else { shell.map(|v| (f32::from(v) * k) as u8) };
    Some(speckle(c, at, 0.05))
}

/// The bullet: a pale spark, white at its heart, violet at its rims.
fn spark_texel(at: &At) -> Option<Rgba> {
    let d = at.p;
    let far = d.abs().max_element() / 4.0;
    let c = if far > 0.8 {
        [206, 178, 224]
    } else if (d.x + d.y + d.z).rem_euclid(3.0) < 1.0 {
        [236, 226, 244]
    } else {
        [252, 250, 240]
    };
    Some(speckle(c, at, 0.04))
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    if t == skins::SHULKER_SPARK {
        return paint_bones(img, BULLET_BONES, spark_texel);
    }
    let shell = if t == skins::SHULKER {
        SHELL
    } else {
        crate::color::DyeColor::ALL[usize::from(t - skins::SHULKER_DYED)].rgb()
    };
    paint_bones(img, BONES, |at| texel(shell, at));
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::color::DyeColor;
    use crate::entity::model::skins::Face;

    fn shulker(edit: impl FnOnce(&mut crate::entity::shulker::State)) -> Mob {
        let mut m = Mob::new(MobKind::Shulker, DVec3::ZERO, FRAC_PI_2);
        edit(m.shulker.as_mut().unwrap());
        m
    }

    /// `ShulkerModel.createLidMesh`'s and `createBodyLayer`'s numbers and
    /// `ShulkerBulletModel`'s.
    #[test]
    fn the_shulker_and_its_bullet_are_java_s_textured_models() {
        assert_nets(
            BONES,
            &[
                ([-8.0, -16.0, -8.0], [16.0, 12.0, 16.0], [0, 0]),
                ([-8.0, -8.0, -8.0], [16.0, 8.0, 16.0], [0, 28]),
                ([-3.0, 0.0, -3.0], [6.0; 3], [0, 52]),
            ],
        );
        assert_nets(
            BULLET_BONES,
            &[
                ([-4.0, -4.0, -1.0], [8.0, 8.0, 2.0], [0, 0]),
                ([-1.0, -4.0, -4.0], [2.0, 8.0, 8.0], [0, 10]),
                ([-4.0, -1.0, -4.0], [8.0, 2.0, 8.0], [20, 0]),
            ],
        );
    }

    /// Shut, the shell is one block; open, the lid is a block higher and
    /// twisted. It stands out of whichever face it clings to, and every dye
    /// has its own texture.
    #[test]
    fn the_shulker_opens_out_of_its_face_in_its_dye() {
        let top = |m: &Mob, along: Vec3| {
            let p = pose(m, 0.0, 1.0);
            let c = &p[LID].boxes[0];
            let ends = [c.min[1], c.max[1]].map(|y| p[LID].pivot + p[LID].rot * Vec3::new(0.0, y, 0.0));
            ends.map(|v| (v - Vec3::new(0.0, 8.0, 0.0)).dot(along)).into_iter().fold(f32::MIN, f32::max)
        };
        for (attach, out) in Dir::ALL.map(|d| (d, -d.offset().as_vec3())) {
            let shut = shulker(|s| s.attach = attach);
            assert!((top(&shut, out) - 8.0).abs() < 1e-3, "{attach:?}: {}", top(&shut, out));
            let open = shulker(|s| {
                s.attach = attach;
                (s.amount, s.amount_before) = (1.0, 1.0);
            });
            assert!((top(&open, out) - 24.0).abs() < 1e-3, "{attach:?}: {}", top(&open, out));
        }
        // On the floor the head looks where the shulker does (its body
        // yaw is always 0: south).
        let mut m = shulker(|_| {});
        for (yaw, want) in [(0.0, Vec3::Z), (FRAC_PI_2, Vec3::NEG_X)] {
            m.head_yaw = yaw;
            let p = pose(&m, 0.0, 1.0);
            assert!((p[HEAD].rot * Vec3::Z - want).length() < 1e-4, "{yaw}: {}", p[HEAD].rot * Vec3::Z);
        }
        for (i, c) in DyeColor::ALL.into_iter().enumerate() {
            let p = pose(&shulker(|s| s.color = Some(c)), 0.0, 1.0);
            let skin = skins::SHULKER_DYED + i as Tex;
            assert!(p.iter().all(|p| p.skin == skins::Skin::one(skin)), "{c:?}");
            assert_eq!(skins::java_path(skin), format!("shulker/shulker_{}", skins::DYE_NAMES[i]));
        }
        assert_eq!(pose(&m, 0.0, 1.0)[LID].skin, skins::Skin::one(skins::SHULKER));
    }

    /// `getClientPeekAmount(partialTicks)`: the lid moves smoothly between
    /// ticks, however long the shulker has lived.
    #[test]
    fn a_lid_opens_between_ticks() {
        let m = shulker(|s| (s.amount_before, s.amount) = (0.2, 0.25));
        for tick in [0.0, 30_000.0, 8_000_000.0] {
            for alpha in [0.0, 0.3, 0.75, 1.0] {
                let time = (tick + alpha) * 0.05;
                let peek = 0.2 + 0.05 * alpha;
                let still = shulker(|s| (s.amount_before, s.amount) = (peek, peek));
                let (got, want) = (pose(&m, time, alpha)[LID].pivot, pose(&still, time, 1.0)[LID].pivot);
                assert!((got - want).length() < 1e-4, "tick {tick}, {alpha}: {got} not {want}");
            }
        }
    }

    /// Lid and base share four rows on one plane when shut: exactly one of
    /// the two shows at each texel, so they neither fight nor gape.
    #[test]
    fn lid_and_base_fit_together() {
        let texel = |c: &Cuboid, face: Face, x: i32, y: i32| {
            let [ox, oy] = skins::ORIGINS[usize::from(skins::SHULKER)].map(i32::from);
            let [u, v, ..] = skins::rect(face, &c.tex.unwrap()).map(|v| v as i32);
            skins::atlas_texel(ox + u + x, oy + v + y)[3] > 25
        };
        for face in [Face::West, Face::North, Face::East, Face::South] {
            for y in 0..4 {
                for x in 0..16 {
                    let (lid, base) = (texel(&S_LID[0], face, x, 8 + y), texel(&S_BASE[0], face, x, y));
                    assert!(lid != base, "{face:?} ({x}, {y}): lid {lid}, base {base}");
                }
            }
        }
        assert_eq!(opaque(skins::SHULKER, &S_LID[0], Face::Down), 1.0);
        assert_eq!(opaque(skins::SHULKER, &S_BASE[0], Face::Up), 1.0);
    }

    /// A bullet is three textured slabs in a blended halo half as large
    /// again, all about the same point.
    #[test]
    fn a_bullet_glows_in_a_halo() {
        let b = crate::entity::shulker::Bullet::replica(DVec3::new(0.0, 0.0, 5.0), DVec3::new(0.0, 0.0, 5.0));
        let mut out = EntityMesh::default();
        build_shulker_bullets(&[b], DVec3::ZERO, 1.0, 1.0, &mut out);
        assert_eq!(out.skinned().len(), 3);
        assert!(out.skinned().iter().all(|b| b.light[1] == 255), "block light 15");
        let middle = Vec3::new(0.0, 0.15, 5.0);
        let reach =
            |v: &[EntityVertex]| v.iter().map(|v| (Vec3::from_array(v.pos) - middle).length()).fold(0.0f32, f32::max);
        let solid: Vec<_> = out.skinned().iter().flat_map(|b| b.expand()).collect();
        let corner = Vec3::new(4.0, 4.0, 1.0).length() / 16.0;
        assert!((reach(&solid) - corner * 0.5).abs() < 1e-4, "{}", reach(&solid));
        assert!((reach(out.translucent()) - corner * 0.75).abs() < 1e-4);
        assert!(out.translucent().iter().all(|v| v.color == [255, 255, 255, 38]));
    }
}
