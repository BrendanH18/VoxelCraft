//! v1.10 Track 4: the pig on Java 26.4's `PigModel` (`QuadrupedModel.
//! createBodyMesh(6, true, false)`, 64 × 64) and the cold pig's
//! `ColdPigModel` (the body's coat grown half a pixel), the piglet on
//! `BabyPigModel` (32 × 32), and the saddle (`PIG_SADDLE`: `PigModel`
//! grown half a pixel, `equipment/pig_saddle`). `PigRenderer` picks the
//! model by the variant's model type (the warm pig uses the normal
//! model) and the texture by the variant (`pig_temperate`, `pig_warm`,
//! `pig_cold`, `_baby` for a piglet); the saddle layer has no baby model.
//! `QuadrupedModel.setupAnim`: the head looks, the legs swing on
//! `cos(pos * 0.6662) * 1.4 * speed`, the right hind and left front
//! together.

use std::f32::consts::FRAC_PI_2;

use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::*;
use crate::content::farm_variant::FarmVariant;

const HEAD: usize = 0;
const BODY: usize = 1;
const RIGHT_HIND_LEG: usize = 2;
const LEFT_HIND_LEG: usize = 3;
const RIGHT_FRONT_LEG: usize = 4;
const LEFT_FRONT_LEG: usize = 5;
const COAT: usize = 6;
const SADDLE: usize = 7;
const LEGS: [usize; 4] = [RIGHT_HIND_LEG, LEFT_HIND_LEG, RIGHT_FRONT_LEG, LEFT_FRONT_LEG];

static HEAD_BOXES: &[Cuboid] =
    &[jtex([-4.0, -4.0, -8.0], [8.0, 8.0, 8.0], [0, 0]), jtex([-2.0, 0.0, -9.0], [4.0, 3.0, 1.0], [16, 16])];
const BODY_BOX: ([f32; 3], [f32; 3]) = ([-5.0, -10.0, -7.0], [10.0, 16.0, 8.0]);
static BODY_BOXES: &[Cuboid] = &[jtex(BODY_BOX.0, BODY_BOX.1, [28, 8])];
/// `ColdPigModel`'s coat, on the body.
static COAT_BOXES: &[Cuboid] = &[jtexg(BODY_BOX.0, BODY_BOX.1, 0.5, [28, 32])];
/// `PIG_SADDLE`'s body (its head and legs, grown alike, are clear in
/// Java's saddle texture, so only the body is drawn).
static SADDLE_BOXES: &[Cuboid] = &[jtexg(BODY_BOX.0, BODY_BOX.1, 0.5, [28, 8])];
const LEG: ([f32; 3], [f32; 3]) = ([-2.0, 0.0, -2.0], [4.0, 6.0, 4.0]);
static RIGHT_LEG_BOXES: &[Cuboid] = &[jtex(LEG.0, LEG.1, [0, 16])];
/// `mirrorLeftLeg`: the left legs' nets mirrored.
static LEFT_LEG_BOXES: &[Cuboid] = &[jtex(LEG.0, LEG.1, [0, 16]).mirrored()];

pub(in crate::entity::model) static PIG_BONES: &[Bone] = &[
    bone(HEAD_BOXES, ROOT, [0.0, 12.0, -6.0], [0.0; 3]),
    bone(BODY_BOXES, ROOT, [0.0, 11.0, 2.0], [FRAC_PI_2, 0.0, 0.0]),
    bone(RIGHT_LEG_BOXES, ROOT, [-3.0, 18.0, 7.0], [0.0; 3]),
    bone(LEFT_LEG_BOXES, ROOT, [3.0, 18.0, 7.0], [0.0; 3]),
    bone(RIGHT_LEG_BOXES, ROOT, [-3.0, 18.0, -5.0], [0.0; 3]),
    bone(LEFT_LEG_BOXES, ROOT, [3.0, 18.0, -5.0], [0.0; 3]),
    bone(COAT_BOXES, BODY as u8, [0.0; 3], [0.0; 3]),
    bone(SADDLE_BOXES, BODY as u8, [0.0; 3], [0.0; 3]),
];

// `BabyPigModel` (32 × 32).
static PIGLET_HEAD: &[Cuboid] = &[
    jtexg([-3.5, -5.0, -5.0], [7.0, 6.0, 6.0], 0.025, [0, 15]),
    jtexg([-1.5, -1.975, -6.0], [3.0, 2.0, 1.0], 0.015, [6, 27]),
];
static PIGLET_BODY: &[Cuboid] = &[jtex([-3.5, -3.0, -4.5], [7.0, 6.0, 9.0], [0, 0])];
const HOOF: ([f32; 3], [f32; 3]) = ([-1.0, 0.0, -1.0], [2.0, 2.0, 2.0]);

pub(in crate::entity::model) static PIGLET_BONES: &[Bone] = &[
    bone(PIGLET_HEAD, ROOT, [0.0, 19.0, -2.0], [0.0; 3]),
    bone(PIGLET_BODY, ROOT, [0.0, 19.0, 0.5], [0.0; 3]),
    bone(&[jtex(HOOF.0, HOOF.1, [23, 4])], ROOT, [-2.5, 22.0, 4.0], [0.0; 3]),
    bone(&[jtex(HOOF.0, HOOF.1, [0, 4])], ROOT, [2.5, 22.0, 4.0], [0.0; 3]),
    bone(&[jtex(HOOF.0, HOOF.1, [23, 0])], ROOT, [-2.5, 22.0, -3.0], [0.0; 3]),
    bone(&[jtex(HOOF.0, HOOF.1, [0, 0])], ROOT, [2.5, 22.0, -3.0], [0.0; 3]),
];

pub(super) fn variant_index(m: &Mob) -> Tex {
    match m.farm_variant() {
        FarmVariant::Temperate => 0,
        FarmVariant::Warm => 1,
        FarmVariant::Cold => 2,
    }
}

/// The adult pig: `PigModel` (or `ColdPigModel` with its coat), its
/// variant's texture, and the saddle when saddled.
pub(in crate::entity::model) fn pig(m: &Mob) -> Parts {
    let mut r = Rig::new(PIG_BONES);
    r.look(HEAD, m);
    r.quadruped_walk(m, LEGS, motion::LEG_SWING);
    r.shown[COAT] = m.farm_variant() == FarmVariant::Cold;
    r.shown[SADDLE] = m.mount.as_ref().is_some_and(|s| s.saddled());
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::PIG + variant_index(m)));
    if let Some(i) = find(&p, SADDLE_BOXES) {
        p.data[i].skin = skins::Skin::one(skins::PIG_SADDLE);
    }
    p
}

/// The piglet: `BabyPigModel` with its variant's `_baby` texture.
pub(in crate::entity::model) fn piglet(m: &Mob) -> Parts {
    let mut r = Rig::new(PIGLET_BONES);
    r.look(HEAD, m);
    r.quadruped_walk(m, LEGS, motion::LEG_SWING);
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::PIG_BABY + variant_index(m)));
    p
}

// ---------------------------------------------------------------- art

/// A pig's colours by variant: skin, its shadow, snout, hooves, and (the
/// cold pig's) coat.
struct Hide {
    skin: Rgb,
    dark: Rgb,
    snout: Rgb,
    hoof: Rgb,
    coat: Rgb,
}

const HIDES: [Hide; 3] = [
    // Temperate: pink.
    Hide { skin: [238, 160, 158], dark: [214, 130, 132], snout: [246, 178, 176], hoof: [150, 96, 96], coat: [0; 3] },
    // Warm: a sun-browned, mud-spotted terracotta.
    Hide { skin: [202, 120, 84], dark: [150, 82, 56], snout: [222, 146, 112], hoof: [96, 60, 44], coat: [0; 3] },
    // Cold: pale skin under a shaggy chestnut coat.
    Hide {
        skin: [236, 184, 178],
        dark: [208, 150, 148],
        snout: [242, 196, 190],
        hoof: [120, 90, 86],
        coat: [116, 74, 48],
    },
];

const EYE_WHITE: Rgb = [244, 242, 236];
const EYE_DARK: Rgb = [36, 28, 30];
const NOSTRIL: Rgb = [150, 82, 88];

/// One pig texel: `head`, `body` and `legs` are the bones of whichever
/// model (adult or piglet) is painted; `face_row` the eyes' row.
fn pig_texel(v: usize, at: &At, baby: bool) -> Option<Rgba> {
    let h = &HIDES[v];
    let skin = |at: &At, c: Rgb| {
        if v == 1 && at.noise(0x3D) > 0.8 {
            // The warm pig's mud spots.
            return speckle(h.dark, at, 0.06);
        }
        speckle(c, at, 0.05)
    };
    let eye_row = if baby { 2 } else { 3 };
    Some(match (at.bone, at.cube) {
        (HEAD, 0) => {
            if at.front() {
                let (row, col) = (at.row(), at.col());
                let last = at.size.x.round() as i32 - 1;
                if row == eye_row && (col == 0 || col == last) {
                    return Some(shade(EYE_WHITE, 1.0));
                }
                if row == eye_row && (col == 1 || col == last - 1) {
                    return Some(shade(EYE_DARK, 1.0));
                }
            }
            if at.top() && at.depth() >= (if baby { 4 } else { 5 }) && at.noise(0xE4) > 0.5 {
                // Ears, folded back on the crown.
                skin(at, h.dark)
            } else {
                skin(at, h.skin)
            }
        }
        (HEAD, _) => {
            if at.back() {
                return None;
            }
            let (row, col) = (at.row(), at.col());
            let last = at.size.x.round() as i32 - 1;
            if at.front() && row == (if baby { 0 } else { 1 }) && (col == 0 || col == last) {
                return Some(shade(NOSTRIL, 1.0));
            }
            speckle(h.snout, at, 0.04)
        }
        (BODY, _) => {
            if at.bottom() {
                skin(at, mix(h.skin, [255; 3], 0.15))
            } else if at.top() && at.inset() == (if baby { 3 } else { 4 }) && at.noise(0xB1) > 0.6 {
                // A bristly line down the spine.
                skin(at, h.dark)
            } else if at.back() && at.row() <= 1 && at.inset() == (if baby { 3 } else { 4 }) {
                // The curly tail's root.
                skin(at, h.dark)
            } else {
                skin(at, h.skin)
            }
        }
        (COAT, _) => {
            // Open under the belly (as Java's cold pig coat is), thinning
            // here and there.
            if at.bottom() || at.noise(0xC0A7) > 0.93 {
                return None;
            }
            let shag = if at.top() || at.row() < 2 { 1.0 } else { 0.88 };
            return Some(fur(mix(h.coat, [60, 38, 24], 1.0 - shag), at, 0.3));
        }
        _ => {
            // The legs: hooves at their feet.
            let rows = at.size.y.round() as i32;
            if at.bottom() || at.row() >= rows - if baby { 1 } else { 2 } {
                speckle(h.hoof, at, 0.05)
            } else {
                skin(at, h.skin)
            }
        }
    })
}

const STRAP: Rgb = [96, 54, 30];
const SEAT: Rgb = [140, 82, 44];
const IRON: Rgb = [196, 196, 200];

/// The saddle (measured: 61% of the back grown half a pixel, an eighth of
/// its sides; nothing on the head or legs): a seat with a darker rim and
/// a girth down each side with a ring.
fn saddle_texel(at: &At) -> Option<Rgba> {
    if at.bone != SADDLE {
        return None;
    }
    let (side, depth) = (at.inset(), at.depth());
    if at.top() {
        if side < 1 || !(2..=13).contains(&depth) {
            return None;
        }
        let rim = side == 1 || depth == 2 || depth == 13;
        return Some(speckle(if rim { STRAP } else { SEAT }, at, 0.06));
    }
    if at.side() && (7..=8).contains(&depth) && at.row() < 7 {
        return Some(if at.row() == 5 { shade(IRON, 1.0) } else { speckle(STRAP, at, 0.05) });
    }
    None
}

/// Paints a pig texture.
pub(super) fn paint(t: Tex, img: &mut Image) {
    match t {
        skins::PIG_SADDLE => paint_bones(img, PIG_BONES, saddle_texel),
        t if t < skins::PIG_SADDLE => {
            let v = usize::from(t - skins::PIG);
            paint_bones(img, PIG_BONES, |at| {
                if at.bone == SADDLE || at.bone == COAT && v != 2 { None } else { pig_texel(v, at, false) }
            });
        }
        t => {
            let v = usize::from(t - skins::PIG_BABY);
            paint_bones(img, PIGLET_BONES, |at| pig_texel(v, at, true));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;
    use glam::DVec3;

    fn pig_of(v: FarmVariant, baby: bool) -> Mob {
        let mut m = Mob::new(MobKind::Pig, DVec3::ZERO, 0.0);
        m.set_farm_variant(v);
        m.baby = baby;
        m
    }

    /// The pig is `PigModel` (with `ColdPigModel`'s coat and `PIG_SADDLE`'s
    /// body) and the piglet `BabyPigModel`, box by box with their nets;
    /// both stand on the ground.
    #[test]
    fn the_pig_is_java_s_textured_model() {
        assert_nets(
            PIG_BONES,
            &[
                ([-4.0, -4.0, -8.0], [8.0, 8.0, 8.0], [0, 0]),
                ([-2.0, 0.0, -9.0], [4.0, 3.0, 1.0], [16, 16]),
                ([-5.0, -10.0, -7.0], [10.0, 16.0, 8.0], [28, 8]),
                ([-2.0, 0.0, -2.0], [4.0, 6.0, 4.0], [0, 16]),
                ([-2.0, 0.0, -2.0], [4.0, 6.0, 4.0], [0, 16]),
                ([-2.0, 0.0, -2.0], [4.0, 6.0, 4.0], [0, 16]),
                ([-2.0, 0.0, -2.0], [4.0, 6.0, 4.0], [0, 16]),
                ([-5.0, -10.0, -7.0], [10.0, 16.0, 8.0], [28, 32]),
                ([-5.0, -10.0, -7.0], [10.0, 16.0, 8.0], [28, 8]),
            ],
        );
        assert!(LEFT_LEG_BOXES[0].tex.unwrap().mirror && !RIGHT_LEG_BOXES[0].tex.unwrap().mirror);
        assert_nets(
            PIGLET_BONES,
            &[
                ([-3.5, -5.0, -5.0], [7.0, 6.0, 6.0], [0, 15]),
                ([-1.5, -1.975, -6.0], [3.0, 2.0, 1.0], [6, 27]),
                ([-3.5, -3.0, -4.5], [7.0, 6.0, 9.0], [0, 0]),
                (HOOF.0, HOOF.1, [23, 4]),
                (HOOF.0, HOOF.1, [0, 4]),
                (HOOF.0, HOOF.1, [23, 0]),
                (HOOF.0, HOOF.1, [0, 0]),
            ],
        );
        for p in [pig(&pig_of(FarmVariant::Temperate, false)), piglet(&pig_of(FarmVariant::Temperate, true))] {
            let lowest = p
                .iter()
                .flat_map(|q| q.boxes.iter().map(move |c| (q.pivot + q.rot * Vec3::from(c.min)).y))
                .fold(f32::MAX, f32::min);
            assert!(lowest.abs() < 1e-3, "{lowest}");
        }
        // The body lies along the pig, 8 pixels deep, 6 to 14 up.
        let body = pig(&pig_of(FarmVariant::Temperate, false));
        let b = &body[find(&body, BODY_BOXES).unwrap()];
        let ys = [b.pivot + b.rot * Vec3::from(b.boxes[0].min), b.pivot + b.rot * Vec3::from(b.boxes[0].max)];
        assert!((ys[0].y.min(ys[1].y) - 6.0).abs() < 1e-4 && (ys[0].y.max(ys[1].y) - 14.0).abs() < 1e-4);
    }

    /// Each variant draws its own texture; the cold pig wears its coat;
    /// a saddled adult its textured saddle; a piglet never a saddle.
    #[test]
    fn pig_variants_coats_and_saddles() {
        for (i, v) in [FarmVariant::Temperate, FarmVariant::Warm, FarmVariant::Cold].into_iter().enumerate() {
            let mut m = pig_of(v, false);
            let p = pig(&m);
            assert_eq!(p[0].skin, skins::Skin::one(skins::PIG + i as Tex));
            assert_eq!(find(&p, COAT_BOXES).is_some(), v == FarmVariant::Cold, "{v:?}");
            assert!(find(&p, SADDLE_BOXES).is_none());
            m.mount.as_mut().unwrap().slots[0] = Some(crate::inventory::Stack::new(crate::item::Item::SADDLE, 1));
            let p = pig(&m);
            assert_eq!(p[find(&p, SADDLE_BOXES).unwrap()].skin, skins::Skin::one(skins::PIG_SADDLE));
            m.baby = true;
            let p = piglet(&m);
            assert!(p.iter().all(|q| q.skin == skins::Skin::one(skins::PIG_BABY + i as Tex)));
            assert_eq!(p.len(), 6);
        }
        // The walk swings the legs, the right hind with the left front.
        let mut m = pig_of(FarmVariant::Temperate, false);
        (m.limb_phase, m.limb_amp) = (1.0, 1.0);
        let p = pig(&m);
        assert_eq!(p[RIGHT_HIND_LEG].rot, p[LEFT_FRONT_LEG].rot);
        assert_ne!(p[RIGHT_HIND_LEG].rot, p[LEFT_HIND_LEG].rot);
    }

    /// The cut-outs are where Java's are: the snout's back, the cold coat's
    /// belly, everything but the saddle's back and girths.
    #[test]
    fn pig_textures_are_clear_where_java_s_are() {
        for t in skins::PIG..skins::PIG + 3 {
            assert_eq!(opaque(t, &HEAD_BOXES[1], Face::South), 0.0);
            assert_eq!(opaque(t, &HEAD_BOXES[0], Face::North), 1.0);
            assert_eq!(opaque(t, &BODY_BOXES[0], Face::West), 1.0);
        }
        // The body turns a quarter: its local north is the belly.
        assert_eq!(opaque(skins::PIG + 2, &COAT_BOXES[0], Face::North), 0.0);
        let coat = opaque(skins::PIG + 2, &COAT_BOXES[0], Face::West);
        assert!((0.85..1.0).contains(&coat), "{coat}");
        let back = opaque(skins::PIG_SADDLE, &SADDLE_BOXES[0], Face::South);
        assert!((0.5..0.72).contains(&back), "{back}");
        let side = opaque(skins::PIG_SADDLE, &SADDLE_BOXES[0], Face::West);
        assert!((0.05..0.2).contains(&side), "{side}");
        assert_eq!(opaque(skins::PIG_SADDLE, &SADDLE_BOXES[0], Face::North), 0.0);
        for t in skins::PIG_BABY..skins::PIG_BABY + 3 {
            assert_eq!(opaque(t, &PIGLET_HEAD[1], Face::South), 0.0);
            assert_eq!(opaque(t, &PIGLET_BODY[0], Face::Down), 1.0);
        }
    }
}
