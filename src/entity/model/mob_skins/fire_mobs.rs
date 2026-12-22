//! v1.12 Track 3: the Nether's fiery mobs on Java 26.4's textured models.
//!
//! - The blaze on `BlazeModel` (64 × 32): a head and twelve rods in three
//!   turning rings. `BlazeRenderer` lights it at block light 15.
//! - The ghast on `GhastModel` (64 × 32): a 16-pixel body and nine
//!   tentacles of 8 to 14 pixels (the lengths `GhastModel` draws from its
//!   seeded random, 1660), all scaled by 4.5 about the feet
//!   (`MeshTransformer.scaling`), so the tentacles hang below the
//!   hitbox. `GhastRenderer` draws `ghast_shooting` while it charges.
//! - The magma cube on `MagmaCubeModel` (64 × 64): eight one-pixel slices
//!   stacked round a small core. `MagmaCubeRenderer` lights it at block
//!   light 15; `AbstractCubeMobRenderer` scales it by its size.

use std::f32::consts::PI;

use super::super::rig::{Bone, MODEL_ROOT, ROOT, Rig, bone, jtex};
use super::*;

const ZERO: [f32; 3] = [0.0; 3];

// ---------------------------------------------------------------- blaze

const BLAZE_HEAD: usize = 0;

static B_HEAD: &[Cuboid] = &[jtex([-4.0, -4.0, -4.0], [8.0; 3], [0, 0])];
static B_ROD: &[Cuboid] = &[jtex([0.0; 3], [2.0, 8.0, 2.0], [0, 16])];

pub(in crate::entity::model) static BLAZE_BONES: &[Bone] = &[
    bone(B_HEAD, ROOT, ZERO, ZERO),
    bone(B_ROD, ROOT, ZERO, ZERO),
    bone(B_ROD, ROOT, ZERO, ZERO),
    bone(B_ROD, ROOT, ZERO, ZERO),
    bone(B_ROD, ROOT, ZERO, ZERO),
    bone(B_ROD, ROOT, ZERO, ZERO),
    bone(B_ROD, ROOT, ZERO, ZERO),
    bone(B_ROD, ROOT, ZERO, ZERO),
    bone(B_ROD, ROOT, ZERO, ZERO),
    bone(B_ROD, ROOT, ZERO, ZERO),
    bone(B_ROD, ROOT, ZERO, ZERO),
    bone(B_ROD, ROOT, ZERO, ZERO),
    bone(B_ROD, ROOT, ZERO, ZERO),
];

/// `BlazeModel.setupAnim`: three rings of four rods. Rod i's top sits at
/// `-2`, `2` or `11` plus `cos((i * 2 + age) * 0.25)` (the bottom ring
/// `cos((i * 1.5 + age) * 0.5)`), 9, 7 or 5 pixels out, at angles
/// starting `age * pi * -0.1`, `pi / 4 + age * pi * 0.03` and `0.471 +
/// age * pi * -0.05`, a radian apart; the head looks.
pub(in crate::entity::model) fn blaze(m: &Mob, time: f32) -> Parts {
    let mut r = Rig::new(BLAZE_BONES);
    let age = age_ticks(time);
    let rings = [
        (9.0, age * PI * -0.1, -2.0f32, 2.0f32, 0.25f32),
        (7.0, PI / 4.0 + age * PI * 0.03, 2.0, 2.0, 0.25),
        (5.0, 0.471_238_94 + age * PI * -0.05, 11.0, 1.5, 0.5),
    ];
    for (ring, (radius, start, y, step, rate)) in rings.into_iter().enumerate() {
        for j in 0..4 {
            let i = ring * 4 + j;
            let a = start + j as f32;
            r.at[1 + i] = [a.cos() * radius, y + ((i as f32 * step + age) * rate).cos(), a.sin() * radius];
        }
    }
    r.look(BLAZE_HEAD, m);
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::BLAZE));
    p
}

// ---------------------------------------------------------------- ghast

/// `GhastModel`'s tentacles: their offsets (x, z) and lengths.
const TENTACLES: [(f32, f32, f32); 9] = [
    (-3.75, -5.0, 8.0),
    (1.25, -5.0, 13.0),
    (6.25, -5.0, 9.0),
    (-6.25, 0.0, 11.0),
    (-1.25, 0.0, 11.0),
    (3.75, 0.0, 10.0),
    (-3.75, 5.0, 12.0),
    (1.25, 5.0, 9.0),
    (6.25, 5.0, 12.0),
];
const fn tentacle(len: f32) -> Cuboid {
    jtex([-1.0, 0.0, -1.0], [2.0, len, 2.0], [0, 0])
}
static G_BODY: &[Cuboid] = &[jtex([-8.0; 3], [16.0; 3], [0, 0])];
static G_T8: &[Cuboid] = &[tentacle(8.0)];
static G_T9: &[Cuboid] = &[tentacle(9.0)];
static G_T10: &[Cuboid] = &[tentacle(10.0)];
static G_T11: &[Cuboid] = &[tentacle(11.0)];
static G_T12: &[Cuboid] = &[tentacle(12.0)];
static G_T13: &[Cuboid] = &[tentacle(13.0)];
const fn t(boxes: &'static [Cuboid], i: usize) -> Bone {
    bone(boxes, ROOT, [TENTACLES[i].0, 24.6, TENTACLES[i].1], ZERO)
}

pub(in crate::entity::model) static GHAST_BONES: &[Bone] = &[
    bone(G_BODY, ROOT, [0.0, 17.6, 0.0], ZERO),
    t(G_T8, 0),
    t(G_T13, 1),
    t(G_T9, 2),
    t(G_T11, 3),
    t(G_T11, 4),
    t(G_T10, 5),
    t(G_T12, 6),
    t(G_T9, 7),
    t(G_T12, 8),
];
/// `MeshTransformer.scaling(4.5)`: the root scaled about a point 24.016
/// pixels down (the feet).
const GHAST_SCALE: f32 = 4.5;

/// `GhastModel.animateTentacles`: each trails back by `0.2 * sin(age *
/// 0.3 + i) + 0.4`; charging, it wears `ghast_shooting`.
pub(in crate::entity::model) fn ghast(m: &Mob, time: f32) -> Parts {
    let mut r = Rig::new(GHAST_BONES);
    r.at[MODEL_ROOT] = [0.0, 24.016 * (1.0 - GHAST_SCALE), 0.0];
    r.scale[MODEL_ROOT] = [GHAST_SCALE; 3];
    let age = age_ticks(time);
    for i in 0..9 {
        r.x_rot(1 + i, 0.2 * (age * 0.3 + i as f32).sin() + 0.4);
    }
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(if m.charged { skins::GHAST_SHOOTING } else { skins::GHAST }));
    p
}

// ---------------------------------------------------------------- magma cube

const fn slice(i: usize) -> Cuboid {
    let (u, v) = if i < 4 { (0, 9 * i as i16) } else { (32, 9 * i as i16 - 36) };
    jtex([-4.0, 16.0 + i as f32, -4.0], [8.0, 1.0, 8.0], [u, v])
}
static M_0: &[Cuboid] = &[slice(0)];
static M_1: &[Cuboid] = &[slice(1)];
static M_2: &[Cuboid] = &[slice(2)];
static M_3: &[Cuboid] = &[slice(3)];
static M_4: &[Cuboid] = &[slice(4)];
static M_5: &[Cuboid] = &[slice(5)];
static M_6: &[Cuboid] = &[slice(6)];
static M_7: &[Cuboid] = &[slice(7)];
static M_CORE: &[Cuboid] = &[jtex([-2.0, 18.0, -2.0], [4.0; 3], [24, 40])];
const CORE: usize = 8;

pub(in crate::entity::model) static MAGMA_CUBE_BONES: &[Bone] = &[
    bone(M_0, ROOT, ZERO, ZERO),
    bone(M_1, ROOT, ZERO, ZERO),
    bone(M_2, ROOT, ZERO, ZERO),
    bone(M_3, ROOT, ZERO, ZERO),
    bone(M_4, ROOT, ZERO, ZERO),
    bone(M_5, ROOT, ZERO, ZERO),
    bone(M_6, ROOT, ZERO, ZERO),
    bone(M_7, ROOT, ZERO, ZERO),
    bone(M_CORE, ROOT, ZERO, ZERO),
];

/// `MagmaCubeModel.setupAnim`: the slices spread as it stretches (v1.14
/// Track 11).
pub(in crate::entity::model) fn magma_cube(m: &Mob, alpha: f32) -> Parts {
    let mut r = Rig::new(MAGMA_CUBE_BONES);
    super::cubes::squash_magma(&mut r, 0..CORE, m, alpha);
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::MAGMA_CUBE));
    p
}

// ---------------------------------------------------------------- art

const BLAZE_SKIN: Rgb = [238, 176, 46];
const BLAZE_DARK: Rgb = [180, 100, 26];
const BLAZE_FACE: Rgb = [90, 38, 10];
const BLAZE_HOT: Rgb = [255, 238, 152];
const BLAZE_ROD: Rgb = [252, 208, 72];
const BLAZE_BAND: Rgb = [212, 146, 38];

/// The blaze's head: mottled gold, a smoky crown, a face of dark eyes with
/// hot pupils, a heavy brow and a grim mouth; its rods banded.
fn blaze_texel(at: &At) -> Option<Rgba> {
    let (row, col) = (at.row(), at.col());
    let c = if at.bone == BLAZE_HEAD {
        let mirrored = 7 - col;
        if at.front() && row == 3 && (1..=2).contains(&col.min(mirrored)) {
            if col.min(mirrored) == 2 { BLAZE_HOT } else { BLAZE_FACE }
        } else if at.front() && row == 2 && (1..=3).contains(&col.min(mirrored)) {
            BLAZE_DARK
        } else if at.front() && row == 6 && (2..=5).contains(&col) {
            BLAZE_FACE
        } else if at.top() || row == 0 {
            mix(BLAZE_DARK, [120, 80, 40], hash(at.texel[0], at.texel[1], 0xB1) * 0.6)
        } else if hash(at.texel[0] / 2, at.texel[1] / 2, 0xB2) > 0.75 {
            BLAZE_DARK
        } else {
            BLAZE_SKIN
        }
    } else if at.top() || at.bottom() || row % 3 == 2 {
        BLAZE_BAND
    } else {
        BLAZE_ROD
    };
    Some(speckle(c, at, 0.07))
}

const GHAST_HIDE: Rgb = [238, 238, 238];
const GHAST_SHADE: Rgb = [206, 206, 212];
const GHAST_LINE: Rgb = [116, 116, 124];
const GHAST_TEAR: Rgb = [178, 180, 190];
const GHAST_MAW: Rgb = [70, 20, 24];
const GHAST_RED: Rgb = [196, 38, 38];

/// The ghast's face on its front (row and column from the top left of 16):
/// shut eyes with tear streaks and a small mouth; shooting, the eyes and
/// mouth wide open and red.
fn ghast_face(shooting: bool, row: i32, col: i32) -> Option<Rgb> {
    let eye = |c: i32| (3..=6).contains(&c) || (9..=12).contains(&c);
    if shooting {
        if (5..=7).contains(&row) && eye(col) {
            let centre = row == 6 && matches!(col, 4 | 5 | 10 | 11);
            return Some(if centre { GHAST_RED } else { GHAST_MAW });
        }
        if (9..=12).contains(&row) && (5..=10).contains(&col) {
            let inner = (10..=11).contains(&row) && (6..=9).contains(&col);
            return Some(if inner { [150, 30, 30] } else { GHAST_MAW });
        }
        return None;
    }
    if row == 6 && eye(col) {
        return Some(GHAST_LINE);
    }
    if (7..=10).contains(&row) && matches!(col, 4 | 11) {
        return Some(GHAST_TEAR);
    }
    ((10..=11).contains(&row) && (6..=9).contains(&col)).then_some(GHAST_LINE)
}

fn ghast_texel(shooting: bool, at: &At) -> Option<Rgba> {
    let c = if at.bone == 0 {
        if at.front()
            && let Some(c) = ghast_face(shooting, at.row(), at.col())
        {
            c
        } else if at.bottom() {
            GHAST_SHADE
        } else {
            GHAST_HIDE
        }
    } else {
        // The tentacles (one net): greyer toward their tips.
        mix(GHAST_HIDE, GHAST_SHADE, at.row() as f32 / 14.0)
    };
    Some(speckle(c, at, 0.04))
}

const CRUST: Rgb = [58, 30, 26];
const CRUST_DARK: Rgb = [36, 18, 18];
const LAVA: Rgb = [246, 104, 18];
const LAVA_HOT: Rgb = [255, 206, 60];

/// The magma cube's crust: dark slices with glowing seams, burning eyes on
/// the front of the third and fourth slices, a white-hot core.
fn magma_texel(at: &At) -> Option<Rgba> {
    let c = if at.bone == CORE {
        mix(LAVA_HOT, LAVA, at.noise(0xC0E) * 0.5)
    } else {
        let i = at.bone as i32;
        let col = at.col();
        let mirrored = 7 - col;
        if at.front() && (i == 2 || i == 3) && (1..=2).contains(&col.min(mirrored)) {
            if i == 2 && col.min(mirrored) == 2 { [120, 30, 8] } else { LAVA_HOT }
        } else if at.side() || at.front() || at.back() {
            // Seams glow along every other slice's edge.
            if i % 2 == 1 && at.noise(0x3A9) > 0.35 {
                LAVA
            } else if at.noise(0x3AA) > 0.85 {
                CRUST_DARK
            } else {
                CRUST
            }
        } else {
            // Tops and bottoms: cracks across the crust.
            let crack = (at.texel[0] + at.texel[1] * 3 + i).rem_euclid(7) == 0 || at.noise(0x3AB) > 0.9;
            if crack { LAVA } else { CRUST }
        }
    };
    Some(speckle(c, at, 0.08))
}

/// Paints the blaze, the ghast (either face) or the magma cube.
pub(super) fn paint(t: Tex, img: &mut Image) {
    match t {
        skins::BLAZE => paint_bones(img, BLAZE_BONES, blaze_texel),
        skins::GHAST => paint_bones(img, GHAST_BONES, |at| ghast_texel(false, at)),
        skins::GHAST_SHOOTING => paint_bones(img, GHAST_BONES, |at| ghast_texel(true, at)),
        _ => paint_bones(img, MAGMA_CUBE_BONES, magma_texel),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;
    use glam::DVec3;

    /// The blaze, ghast and magma cube are Java's models box by box with
    /// their nets.
    #[test]
    fn fire_mobs_are_java_s_textured_models() {
        let rod = ([0.0; 3], [2.0, 8.0, 2.0], [0, 16]);
        let mut blaze = vec![([-4.0; 3], [8.0; 3], [0, 0])];
        blaze.extend([rod; 12]);
        assert_nets(BLAZE_BONES, &blaze);
        let mut ghast = vec![([-8.0; 3], [16.0; 3], [0, 0])];
        ghast.extend(TENTACLES.map(|(_, _, len)| ([-1.0, 0.0, -1.0], [2.0, len, 2.0], [0, 0])));
        assert_nets(GHAST_BONES, &ghast);
        let mut magma: Vec<_> = (0..8)
            .map(|i| {
                let uv = if i < 4 { [0, 9 * i as i16] } else { [32, 9 * i as i16 - 36] };
                ([-4.0, 16.0 + i as f32, -4.0], [8.0, 1.0, 8.0], uv)
            })
            .collect();
        magma.push(([-2.0, 18.0, -2.0], [4.0; 3], [24, 40]));
        assert_nets(MAGMA_CUBE_BONES, &magma);
    }

    /// The rods turn about the head and the bottom ring hangs lowest; the
    /// ghast is scaled 4.5 about its feet, its tentacles below them, and
    /// shows its shooting face while it charges; the magma cube's slices
    /// stack from the ground to 8 pixels.
    #[test]
    fn fire_mobs_pose_and_change_faces() {
        let m = Mob::new(MobKind::Blaze, DVec3::ZERO, 0.0);
        let (a, b) = (blaze(&m, 1.0), blaze(&m, 1.5));
        assert_ne!(a[1].pivot, b[1].pivot);
        assert!(a[9].pivot.y < a[1].pivot.y && a[9].pivot.y < a[5].pivot.y);
        assert!(a.iter().all(|p| p.skin == skins::Skin::one(skins::BLAZE)));
        let mut g = Mob::new(MobKind::Ghast, DVec3::ZERO, 0.0);
        let calm = ghast(&g, 1.0);
        assert_eq!(calm.len(), 10);
        assert!((calm[0].stretch.x_axis.x - 4.5).abs() < 1e-4);
        // The body's top at 64.86 pixels, its bottom 7.14 below the feet.
        let top = calm[0].pivot.y + 8.0 * 4.5;
        assert!((top - 64.856).abs() < 1e-2, "{top}");
        assert!(calm[1].pivot.y < 0.0, "the tentacles hang from below the feet");
        assert_eq!(calm[0].skin, skins::Skin::one(skins::GHAST));
        g.charged = true;
        assert_eq!(ghast(&g, 1.0)[3].skin, skins::Skin::one(skins::GHAST_SHOOTING));
        let cube = magma_cube(&Mob::new(MobKind::MagmaCube, DVec3::ZERO, 0.0), 1.0);
        assert_eq!(cube.len(), 9);
        assert!((cube[0].pivot.y - 24.0).abs() < 1e-4);
        assert!(cube.iter().all(|p| p.skin == skins::Skin::one(skins::MAGMA_CUBE)));
    }

    /// Every face of every texture is opaque, as Java's are; the shooting
    /// face differs from the calm one only on the body's front.
    #[test]
    fn fire_mob_textures_are_opaque_and_the_faces_differ() {
        let all = [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South];
        for face in all {
            assert_eq!(opaque(skins::BLAZE, &B_HEAD[0], face), 1.0);
            assert_eq!(opaque(skins::BLAZE, &B_ROD[0], face), 1.0);
            for t in [skins::GHAST, skins::GHAST_SHOOTING] {
                assert_eq!(opaque(t, &G_BODY[0], face), 1.0);
                assert_eq!(opaque(t, &G_T13[0], face), 1.0);
            }
            for c in [M_0, M_3, M_7, M_CORE] {
                assert_eq!(opaque(skins::MAGMA_CUBE, &c[0], face), 1.0, "{face:?}");
            }
        }
        let all = skins::textures();
        let (calm, shooting) = (&all[usize::from(skins::GHAST)], &all[usize::from(skins::GHAST_SHOOTING)]);
        let front = skins::rect(Face::North, &G_BODY[0].tex.unwrap()).map(|v| v as usize);
        for y in 0..calm.h {
            for x in 0..calm.w {
                let on_front =
                    (front[0]..front[0] + front[2]).contains(&x) && (front[1]..front[1] + front[3]).contains(&y);
                let same = calm.px[y * calm.w + x] == shooting.px[y * calm.w + x];
                assert!(same || on_front, "{x} {y}");
            }
        }
    }
}
