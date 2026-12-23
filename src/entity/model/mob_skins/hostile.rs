//! v1.10 Track 4: the creeper on Java 26.4's `CreeperModel` (64 × 32) and
//! the spider and cave spider on `SpiderModel` (64 × 32), with the
//! spider's eyes (`SpiderEyesLayer`, `spider_eyes`, drawn at full
//! brightness over the head). `CaveSpiderRenderer` draws the same model
//! scaled by 0.7 (`MeshTransformer.scaling(0.7)`, about the feet) with
//! `cave_spider`.

use std::f32::consts::{FRAC_PI_4, FRAC_PI_8, PI};

use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::*;

// ---------------------------------------------------------------- creeper

const C_HEAD: usize = 0;
const C_LEGS: [usize; 4] = [2, 3, 4, 5];

static CREEPER_HEAD: &[Cuboid] = &[jtex([-4.0, -8.0, -4.0], [8.0, 8.0, 8.0], [0, 0])];
static CREEPER_BODY: &[Cuboid] = &[jtex([-4.0, 0.0, -2.0], [8.0, 12.0, 4.0], [16, 16])];
static CREEPER_LEG: &[Cuboid] = &[jtex([-2.0, 0.0, -2.0], [4.0, 6.0, 4.0], [0, 16])];

pub(in crate::entity::model) static CREEPER_BONES: &[Bone] = &[
    bone(CREEPER_HEAD, ROOT, [0.0, 6.0, 0.0], [0.0; 3]),
    bone(CREEPER_BODY, ROOT, [0.0, 6.0, 0.0], [0.0; 3]),
    bone(CREEPER_LEG, ROOT, [-2.0, 18.0, 4.0], [0.0; 3]),
    bone(CREEPER_LEG, ROOT, [2.0, 18.0, 4.0], [0.0; 3]),
    bone(CREEPER_LEG, ROOT, [-2.0, 18.0, -4.0], [0.0; 3]),
    bone(CREEPER_LEG, ROOT, [2.0, 18.0, -4.0], [0.0; 3]),
];

/// `CreeperModel.setupAnim`: the head looks; the legs swing as a
/// quadruped's (`cos(pos * 0.6662) * 1.4 * speed`).
pub(in crate::entity::model) fn creeper(m: &Mob) -> Parts {
    let mut r = Rig::new(CREEPER_BONES);
    r.look(C_HEAD, m);
    r.quadruped_walk(m, C_LEGS, motion::LEG_SWING);
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::CREEPER));
    p
}

/// `CreeperPowerLayer`: `CreeperModel` again, grown by two pixels
/// (`LayerDefinitions`' `outerArmorDeformation` for `CREEPER_ARMOR`), in a
/// sheet that slides a hundredth of itself a tick both ways, added at half
/// its brightness whatever the light.
pub(super) fn power(m: &Mob, posed: &Parts, time: f32, draw: &mut dyn FnMut(&Part, &skins::blended::Blend)) {
    use skins::blended::{Blend, Mode};
    if !m.lightning_charged {
        return;
    }
    let slide = (m.age_in_ticks(time) * 0.01) % 1.0;
    let layer = Blend {
        color: [128, 128, 128, 255],
        emissive: true,
        shaded: false,
        grow: 2.0,
        scroll: [slide, slide],
        ..Blend::new(skins::CREEPER_ARMOR, Mode::Add)
    };
    for p in posed.iter() {
        draw(p, &layer);
    }
}

/// The charge: threads of lightning over the whole sheet, its edges
/// meeting, since it slides round.
pub(super) fn paint_armor(img: &mut Image) {
    use std::f32::consts::TAU;
    for y in 0..32 {
        for x in 0..64 {
            let (u, v) = ((x as f32 + 0.5) / 64.0 * TAU, (y as f32 + 0.5) / 32.0 * TAU);
            let a = (u * 3.0 + (v * 2.0 + (u * 2.0).sin()).sin() * 1.9).sin();
            let b = (v * 2.0 - u + (u * 3.0 + 0.7).cos() * 1.4 + (v * 3.0).sin() * 0.6).sin();
            let near = a.abs().min(b.abs() * 1.2) + hash(x, y, 0xC4E) * 0.12;
            if near < 0.3 {
                let c = mix([244, 252, 255], [64, 132, 226], near / 0.3);
                img.set(x, y, [c[0], c[1], c[2], 255]);
            }
        }
    }
}

// ---------------------------------------------------------------- spider

const S_HEAD: usize = 0;
/// The legs, right then left: hind, middle hind, middle front, front.
const S_LEGS: [[usize; 2]; 4] = [[3, 4], [5, 6], [7, 8], [9, 10]];
const S_EYES: usize = 11;

static SPIDER_HEAD: &[Cuboid] = &[jtex([-4.0, -4.0, -8.0], [8.0, 8.0, 8.0], [32, 4])];
static SPIDER_NECK: &[Cuboid] = &[jtex([-3.0, -3.0, -3.0], [6.0, 6.0, 6.0], [0, 0])];
static SPIDER_ABDOMEN: &[Cuboid] = &[jtex([-5.0, -4.0, -6.0], [10.0, 8.0, 12.0], [0, 12])];
static RIGHT_LEG: &[Cuboid] = &[jtex([-15.0, -1.0, -1.0], [16.0, 2.0, 2.0], [18, 0])];
static LEFT_LEG: &[Cuboid] = &[jtex([-1.0, -1.0, -1.0], [16.0, 2.0, 2.0], [18, 0]).mirrored()];
/// `SpiderEyesLayer`: the model again with `spider_eyes`; here only the
/// head (the texture is clear everywhere else), a hair larger so the two
/// don't fight.
pub(in crate::entity::model) static SPIDER_EYE_BOXES: &[Cuboid] =
    &[jtexg([-4.0, -4.0, -8.0], [8.0, 8.0, 8.0], 0.02, [32, 4])];
const MID: f32 = 0.581_194_64;

pub(in crate::entity::model) static SPIDER_BONES: &[Bone] = &[
    bone(SPIDER_HEAD, ROOT, [0.0, 15.0, -3.0], [0.0; 3]),
    bone(SPIDER_NECK, ROOT, [0.0, 15.0, 0.0], [0.0; 3]),
    bone(SPIDER_ABDOMEN, ROOT, [0.0, 15.0, 9.0], [0.0; 3]),
    bone(RIGHT_LEG, ROOT, [-4.0, 15.0, 2.0], [0.0, FRAC_PI_4, -FRAC_PI_4]),
    bone(LEFT_LEG, ROOT, [4.0, 15.0, 2.0], [0.0, -FRAC_PI_4, FRAC_PI_4]),
    bone(RIGHT_LEG, ROOT, [-4.0, 15.0, 1.0], [0.0, FRAC_PI_8, -MID]),
    bone(LEFT_LEG, ROOT, [4.0, 15.0, 1.0], [0.0, -FRAC_PI_8, MID]),
    bone(RIGHT_LEG, ROOT, [-4.0, 15.0, 0.0], [0.0, -FRAC_PI_8, -MID]),
    bone(LEFT_LEG, ROOT, [4.0, 15.0, 0.0], [0.0, FRAC_PI_8, MID]),
    bone(RIGHT_LEG, ROOT, [-4.0, 15.0, -1.0], [0.0, -FRAC_PI_4, -FRAC_PI_4]),
    bone(LEFT_LEG, ROOT, [4.0, 15.0, -1.0], [0.0, FRAC_PI_4, FRAC_PI_4]),
    bone(SPIDER_EYE_BOXES, S_HEAD as u8, [0.0; 3], [0.0; 3]),
];

/// `SpiderModel.setupAnim`: the head looks; each pair of legs sweeps
/// (`yRot`) at twice the walk's rate and steps (`zRot`) at its rate, the
/// pairs a quarter cycle apart (hind, middle hind, middle front, front at
/// 0, π, π/2 and 3π/2), the right and left mirrored.
pub(in crate::entity::model) fn spider(m: &Mob) -> Parts {
    let mut r = Rig::new(SPIDER_BONES);
    r.look(S_HEAD, m);
    let (pos, speed) = (m.limb_phase * motion::WALK_FREQ, m.limb_amp);
    for ([right, left], phase) in S_LEGS.into_iter().zip([0.0, PI, PI / 2.0, PI * 1.5]) {
        let swing = -((pos * 2.0 + phase).cos() * 0.4) * speed;
        let step = ((pos + phase).sin() * 0.4).abs() * speed;
        r.rot[right][1] += swing;
        r.rot[left][1] -= swing;
        r.rot[right][2] += step;
        r.rot[left][2] -= step;
    }
    let mut p = r.parts();
    let coat = if m.kind == MobKind::CaveSpider { skins::CAVE_SPIDER } else { skins::SPIDER };
    p.skin_all(skins::Skin::one(coat));
    if let Some(i) = find(&p, SPIDER_EYE_BOXES) {
        p.data[i].skin = skins::Skin::one(skins::SPIDER_EYES);
    }
    p
}

// ---------------------------------------------------------------- art

const GREEN: Rgb = [94, 172, 80];
const GREEN_LIGHT: Rgb = [140, 206, 118];
const GREEN_DARK: Rgb = [58, 122, 52];
const FACE: Rgb = [20, 26, 20];

/// The creeper's face on its head's front (texel row and column from the
/// top left): square eyes and the long mouth.
fn creeper_face(row: i32, col: i32) -> bool {
    let eyes = (2..=3).contains(&row) && matches!(col, 1 | 2 | 5 | 6);
    let mouth = (4..=6).contains(&row) && (3..=4).contains(&col);
    let jowls = (5..=7).contains(&row) && matches!(col, 2 | 5);
    eyes || mouth || jowls
}

/// The creeper's mottled hide: blotches of three greens, darker low on
/// the legs.
fn creeper_texel(at: &At) -> Option<Rgba> {
    if at.bone == C_HEAD && at.front() && creeper_face(at.row(), at.col()) {
        return Some(speckle(FACE, at, 0.1));
    }
    let blotch = hash(at.texel[0] / 2, at.texel[1] / 2, 0xC4EE);
    let base = if blotch > 0.78 {
        GREEN_LIGHT
    } else if blotch < 0.22 {
        GREEN_DARK
    } else {
        GREEN
    };
    let low = C_LEGS.contains(&at.bone) && at.row() >= 4;
    Some(speckle(if low { mix(base, GREEN_DARK, 0.4) } else { base }, at, 0.08))
}

/// A spider's colours: hide, its darker marking, its bristles, and its
/// eyes on the base texture.
struct Spider {
    hide: Rgb,
    mark: Rgb,
    hair: Rgb,
    eye: Rgb,
}

const SPIDER: Spider = Spider { hide: [52, 44, 40], mark: [76, 60, 50], hair: [34, 28, 26], eye: [150, 24, 20] };
const CAVE_SPIDER: Spider = Spider { hide: [34, 68, 80], mark: [62, 104, 112], hair: [20, 44, 54], eye: [150, 24, 20] };
const EYE_GLOW: Rgb = [236, 40, 30];

/// The spider's eyes on its head's front (row and column from the top
/// left): two big ones, a small pair above, four along the sides; and on
/// each side, one at the front edge.
fn spider_eye(at: &At) -> bool {
    let (row, col) = (at.row(), at.col());
    if at.front() {
        (2..=3).contains(&row) && matches!(col, 1 | 2 | 5 | 6)
            || row == 1 && matches!(col, 3 | 4)
            || row == 4 && matches!(col, 0 | 1 | 6 | 7)
            || row == 5 && matches!(col, 2 | 5)
    } else {
        at.side() && row == 4 && at.depth() == 0
    }
}

fn spider_texel(s: &Spider, at: &At) -> Option<Rgba> {
    if at.bone == S_EYES {
        return None;
    }
    if at.bone == S_HEAD && spider_eye(at) {
        return Some(shade(s.eye, 1.0));
    }
    if at.bone >= 3 {
        // The legs: banded, bristly.
        let along = (at.p - Vec3::new(0.0, at.p.y, 0.0)).length() as i32;
        let c = if along % 5 == 0 { s.mark } else { s.hide };
        return Some(fur(if at.noise(0xB2) > 0.8 { s.hair } else { c }, at, 0.25));
    }
    if at.bone == 2 && at.top() {
        // The abdomen's marking: a pale chevron down the back.
        let (side, depth) = (at.inset(), at.depth());
        if side == 4 && depth >= 2 || side == 3 && depth % 3 == 1 {
            return Some(speckle(s.mark, at, 0.08));
        }
    }
    Some(fur(if at.noise(0x5B1) > 0.75 { s.hair } else { s.hide }, at, 0.2))
}

/// Paints the creeper, the spiders or the eyes.
pub(super) fn paint(t: Tex, img: &mut Image) {
    match t {
        skins::CREEPER => paint_bones(img, CREEPER_BONES, creeper_texel),
        skins::SPIDER => paint_bones(img, SPIDER_BONES, |at| spider_texel(&SPIDER, at)),
        skins::CAVE_SPIDER => paint_bones(img, SPIDER_BONES, |at| spider_texel(&CAVE_SPIDER, at)),
        _ => paint_bones(img, SPIDER_BONES, |at| {
            (at.bone == S_EYES && spider_eye(at)).then(|| shade(EYE_GLOW, if at.row() == 2 { 1.1 } else { 1.0 }))
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;
    use glam::DVec3;

    /// The creeper and spider are Java's models box by box with their
    /// nets, standing on the ground.
    #[test]
    fn creeper_and_spider_are_java_s_textured_models() {
        let leg = ([-2.0, 0.0, -2.0], [4.0, 6.0, 4.0], [0, 16]);
        assert_nets(
            CREEPER_BONES,
            &[
                ([-4.0, -8.0, -4.0], [8.0, 8.0, 8.0], [0, 0]),
                ([-4.0, 0.0, -2.0], [8.0, 12.0, 4.0], [16, 16]),
                leg,
                leg,
                leg,
                leg,
            ],
        );
        let (right, left) =
            (([-15.0, -1.0, -1.0], [16.0, 2.0, 2.0], [18, 0]), ([-1.0, -1.0, -1.0], [16.0, 2.0, 2.0], [18, 0]));
        assert_nets(
            SPIDER_BONES,
            &[
                ([-4.0, -4.0, -8.0], [8.0, 8.0, 8.0], [32, 4]),
                ([-3.0, -3.0, -3.0], [6.0, 6.0, 6.0], [0, 0]),
                ([-5.0, -4.0, -6.0], [10.0, 8.0, 12.0], [0, 12]),
                right,
                left,
                right,
                left,
                right,
                left,
                right,
                left,
                ([-4.0, -4.0, -8.0], [8.0, 8.0, 8.0], [32, 4]),
            ],
        );
        assert!(LEFT_LEG[0].tex.unwrap().mirror && !RIGHT_LEG[0].tex.unwrap().mirror);
        let lowest = |p: &Parts| {
            p.iter()
                .flat_map(|q| {
                    q.boxes.iter().flat_map(move |c| {
                        (0..8).map(move |i| {
                            let v = Vec3::new(
                                if i & 1 == 0 { c.min[0] } else { c.max[0] },
                                if i & 2 == 0 { c.min[1] } else { c.max[1] },
                                if i & 4 == 0 { c.min[2] } else { c.max[2] },
                            );
                            (q.pivot + q.rot * v).y
                        })
                    })
                })
                .fold(f32::MAX, f32::min)
        };
        let creeper_mob = Mob::new(MobKind::Creeper, DVec3::ZERO, 0.0);
        assert!(lowest(&creeper(&creeper_mob)).abs() < 1e-3);
        // The spider's leg tips reach down to (about) the ground, as Java's.
        let spider_mob = Mob::new(MobKind::Spider, DVec3::ZERO, 0.0);
        let low = lowest(&spider(&spider_mob));
        assert!((-1.0..0.5).contains(&low), "{low}");
    }

    /// The spider walks its legs in Java's order, the cave spider wears
    /// its own texture, and the eyes are their own part over the head.
    #[test]
    fn spiders_walk_and_wear_their_textures() {
        let mut m = Mob::new(MobKind::Spider, DVec3::ZERO, 0.0);
        let rest = spider(&m);
        (m.limb_phase, m.limb_amp) = (0.7, 1.0);
        let walk = spider(&m);
        for i in 3..11 {
            assert_ne!(rest[i].rot, walk[i].rot, "leg {i}");
        }
        assert_eq!(rest[0].skin, skins::Skin::one(skins::SPIDER));
        let eyes = find(&rest, SPIDER_EYE_BOXES).unwrap();
        assert_eq!(rest[eyes].skin, skins::Skin::one(skins::SPIDER_EYES));
        let cave = spider(&Mob::new(MobKind::CaveSpider, DVec3::ZERO, 0.0));
        assert_eq!(cave[0].skin, skins::Skin::one(skins::CAVE_SPIDER));
        let c = creeper(&Mob::new(MobKind::Creeper, DVec3::ZERO, 0.0));
        assert!(c.iter().all(|q| q.skin == skins::Skin::one(skins::CREEPER)));
    }

    /// The textures are opaque where Java's are; the eyes texture is clear
    /// but for the eyes (a quarter of the head's front, a few texels of
    /// its sides).
    #[test]
    fn creeper_and_spider_textures_are_clear_where_java_s_are() {
        for face in [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South] {
            assert_eq!(opaque(skins::CREEPER, &CREEPER_HEAD[0], face), 1.0, "{face:?}");
            assert_eq!(opaque(skins::SPIDER, &SPIDER_ABDOMEN[0], face), 1.0, "{face:?}");
            assert_eq!(opaque(skins::CAVE_SPIDER, &RIGHT_LEG[0], face), 1.0, "{face:?}");
        }
        let front = opaque(skins::SPIDER_EYES, &SPIDER_EYE_BOXES[0], Face::North);
        assert!((0.2..0.3).contains(&front), "{front}");
        let side = opaque(skins::SPIDER_EYES, &SPIDER_EYE_BOXES[0], Face::West);
        assert!(side > 0.0 && side < 0.06, "{side}");
        assert_eq!(opaque(skins::SPIDER_EYES, &SPIDER_ABDOMEN[0], Face::Down), 0.0);
    }
}
