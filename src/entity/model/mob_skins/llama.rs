//! v1.12 Track 4: the llama and trader llama on Java 26.4's textured
//! `LlamaModel` (128 × 64) and the cria on `BabyLlamaModel` (64 × 64),
//! posed by `LlamaModel.setupAnim` (the head's look, the quadruped walk,
//! the chests shown while it carries them).
//!
//! `LlamaRenderer` picks `llama/llama_<variant>` (creamy, white, brown,
//! gray; `_baby` for a cria) and draws an adult's chests (`hasChest` is
//! cleared for babies). `LlamaDecorLayer` draws the carpet in the body
//! slot on an adult (`equipment/llama_body/<colour>`), or else a
//! trader llama's `trader_llama` decor (`trader_llama_baby` on a cria), on
//! a copy of the model grown 0.5 (0.2 on a cria). Java's decor textures
//! cover only the neck and body, so this game draws those two boxes,
//! grown the same, over the coat.
//!
//! The art is this game's own, painted to Java's nets; only how much of
//! each face Java's decor textures cover was measured.

use std::f32::consts::FRAC_PI_2;

use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::equine::{OnFace, chest_texel};
use super::*;
use crate::color::DyeColor;
use crate::entity::model::skins::Skin;

// `LlamaModel.createBodyLayer`'s parts, and the decor layer's neck and
// body.
const HEAD: usize = 0;
const BODY: usize = 1;
const RIGHT_CHEST: usize = 2;
const LEFT_CHEST: usize = 3;
const RIGHT_HIND_LEG: usize = 4;
const LEFT_HIND_LEG: usize = 5;
const RIGHT_FRONT_LEG: usize = 6;
const LEFT_FRONT_LEG: usize = 7;
const DECOR_NECK: usize = 8;
const DECOR_BODY: usize = 9;

/// The snout, the head and neck, and the ears (one `texOffs` for both).
static HEAD_BOXES: &[Cuboid] = &[
    jtex([-2.0, -14.0, -10.0], [4.0, 4.0, 9.0], [0, 0]),
    jtex([-4.0, -16.0, -6.0], [8.0, 18.0, 6.0], [0, 14]),
    jtex([-4.0, -19.0, -4.0], [3.0, 3.0, 2.0], [17, 0]),
    jtex([1.0, -19.0, -4.0], [3.0, 3.0, 2.0], [17, 0]),
];
static BODY_BOXES: &[Cuboid] = &[jtex([-6.0, -10.0, -7.0], [12.0, 18.0, 10.0], [29, 0])];
static RIGHT_CHEST_BOXES: &[Cuboid] = &[jtex([-3.0, 0.0, 0.0], [8.0, 8.0, 3.0], [45, 28])];
static LEFT_CHEST_BOXES: &[Cuboid] = &[jtex([-3.0, 0.0, 0.0], [8.0, 8.0, 3.0], [45, 41])];
const LEG: ([f32; 3], [f32; 3]) = ([-2.0, 0.0, -2.0], [4.0, 14.0, 4.0]);
// The four legs are the same box: arrays in statics keep them four
// distinct slices, where identical promoted `&[...]` may share one, so
// `find` tells the legs apart.
static RIGHT_HIND_BOXES: [Cuboid; 1] = [jtex(LEG.0, LEG.1, [29, 29])];
static LEFT_HIND_BOXES: [Cuboid; 1] = [jtex(LEG.0, LEG.1, [29, 29])];
static RIGHT_FRONT_BOXES: [Cuboid; 1] = [jtex(LEG.0, LEG.1, [29, 29])];
static LEFT_FRONT_BOXES: [Cuboid; 1] = [jtex(LEG.0, LEG.1, [29, 29])];
/// `LlamaDecorLayer`'s model is `createBodyLayer(new CubeDeformation(0.5))`.
static DECOR_NECK_BOXES: &[Cuboid] = &[jtexg([-4.0, -16.0, -6.0], [8.0, 18.0, 6.0], 0.5, [0, 14])];
static DECOR_BODY_BOXES: &[Cuboid] = &[jtexg([-6.0, -10.0, -7.0], [12.0, 18.0, 10.0], 0.5, [29, 0])];
static LLAMA_BONES: &[Bone] = &[
    bone(HEAD_BOXES, ROOT, [0.0, 7.0, -6.0], [0.0; 3]),
    bone(BODY_BOXES, ROOT, [0.0, 5.0, 2.0], [FRAC_PI_2, 0.0, 0.0]),
    bone(RIGHT_CHEST_BOXES, ROOT, [-8.5, 3.0, 3.0], [0.0, FRAC_PI_2, 0.0]),
    bone(LEFT_CHEST_BOXES, ROOT, [5.5, 3.0, 3.0], [0.0, FRAC_PI_2, 0.0]),
    bone(&RIGHT_HIND_BOXES, ROOT, [-3.5, 10.0, 6.0], [0.0; 3]),
    bone(&LEFT_HIND_BOXES, ROOT, [3.5, 10.0, 6.0], [0.0; 3]),
    bone(&RIGHT_FRONT_BOXES, ROOT, [-3.5, 10.0, -5.0], [0.0; 3]),
    bone(&LEFT_FRONT_BOXES, ROOT, [3.5, 10.0, -5.0], [0.0; 3]),
    bone(DECOR_NECK_BOXES, HEAD as u8, [0.0; 3], [0.0; 3]),
    bone(DECOR_BODY_BOXES, BODY as u8, [0.0; 3], [0.0; 3]),
];

// `BabyLlamaModel.createBodyLayer`'s parts (its chests are never drawn:
// `LlamaRenderer` clears `hasChest` for babies) and the decor's head and
// body, grown 0.2.
const CRIA_HEAD: usize = 0;
const CRIA_RIGHT_HIND_LEG: usize = 1;
const CRIA_LEFT_HIND_LEG: usize = 2;
const CRIA_RIGHT_FRONT_LEG: usize = 3;
const CRIA_LEFT_FRONT_LEG: usize = 4;
const CRIA_BODY: usize = 5;
const CRIA_DECOR_HEAD: usize = 6;
const CRIA_DECOR_BODY: usize = 7;
static CRIA_HEAD_BOXES: &[Cuboid] = &[
    jtex([-3.0, -9.0, -4.0], [6.0, 11.0, 4.0], [0, 0]),
    jtex([-1.5, -7.0, -7.0], [3.0, 3.0, 3.0], [0, 15]),
    jtex([0.5, -11.0, -3.0], [2.0, 2.0, 2.0], [20, 4]),
    jtex([-2.5, -11.0, -3.0], [2.0, 2.0, 2.0], [20, 0]),
];
const CRIA_LEG: [f32; 3] = [3.0, 8.0, 3.0];
static CRIA_RIGHT_HIND_BOXES: &[Cuboid] = &[jtex([-1.4, -0.5, -1.5], CRIA_LEG, [0, 45])];
static CRIA_LEFT_HIND_BOXES: &[Cuboid] = &[jtex([-1.6, -0.5, -1.5], CRIA_LEG, [12, 45])];
static CRIA_RIGHT_FRONT_BOXES: &[Cuboid] = &[jtex([-1.4, -0.5, -1.5], CRIA_LEG, [0, 34])];
static CRIA_LEFT_FRONT_BOXES: &[Cuboid] = &[jtex([-1.6, -0.5, -1.5], CRIA_LEG, [12, 34])];
static CRIA_BODY_BOXES: &[Cuboid] = &[jtex([-4.0, -3.0, -8.5], [8.0, 6.0, 13.0], [0, 15])];
static CRIA_DECOR_HEAD_BOXES: &[Cuboid] = &[jtexg([-3.0, -9.0, -4.0], [6.0, 11.0, 4.0], 0.2, [0, 0])];
static CRIA_DECOR_BODY_BOXES: &[Cuboid] = &[jtexg([-4.0, -3.0, -8.5], [8.0, 6.0, 13.0], 0.2, [0, 15])];
static CRIA_BONES: &[Bone] = &[
    bone(CRIA_HEAD_BOXES, ROOT, [0.0, 12.0, -4.0], [0.0; 3]),
    bone(CRIA_RIGHT_HIND_BOXES, ROOT, [-2.5, 16.5, 4.5], [0.0; 3]),
    bone(CRIA_LEFT_HIND_BOXES, ROOT, [2.5, 16.5, 4.5], [0.0; 3]),
    bone(CRIA_RIGHT_FRONT_BOXES, ROOT, [-2.5, 16.5, -3.5], [0.0; 3]),
    bone(CRIA_LEFT_FRONT_BOXES, ROOT, [2.5, 16.5, -3.5], [0.0; 3]),
    bone(CRIA_BODY_BOXES, ROOT, [0.0, 14.0, 2.5], [0.0; 3]),
    bone(CRIA_DECOR_HEAD_BOXES, CRIA_HEAD as u8, [0.0; 3], [0.0; 3]),
    bone(CRIA_DECOR_BODY_BOXES, CRIA_BODY as u8, [0.0; 3], [0.0; 3]),
];

/// The decor `LlamaDecorLayer` draws: the carpet in an adult's body slot,
/// else a trader llama's own decor.
fn decor(m: &Mob) -> Option<Tex> {
    let trader = m.kind == MobKind::TraderLlama;
    if m.is_baby() {
        return trader.then_some(skins::TRADER_LLAMA_BABY);
    }
    let carpet =
        m.mount.as_ref().and_then(|s| s.slots[1]).and_then(|stack| stack.item.block()).and_then(|b| b.carpet_color());
    match carpet {
        Some(dye) => Some(skins::LLAMA_CARPET + Tex::from(dye as u8)),
        None => trader.then_some(skins::TRADER_LLAMA),
    }
}

/// `LlamaRenderer`'s coat: the variant's (a trader llama's too).
fn coat(m: &Mob) -> Tex {
    let variant = Tex::from(m.mount.as_ref().map_or(0, |s| s.variant).min(3));
    if m.is_baby() { skins::LLAMA_BABY + variant } else { skins::LLAMA + variant }
}

/// Every part draws the coat, the decor's draw the decor.
fn dress(r: &Rig, coat: Tex, decor: Option<Tex>, decor_boxes: [&'static [Cuboid]; 2]) -> Parts {
    let mut p = r.parts();
    p.skin_all(Skin::one(coat));
    if let Some(t) = decor {
        for boxes in decor_boxes {
            if let Some(i) = find(&p, boxes) {
                p.data[i].skin = Skin::one(t);
            }
        }
    }
    p
}

/// An adult llama or trader llama: `LlamaModel.setupAnim` turns the head
/// with the look and walks the legs on the quadruped's
/// `cos(pos * 0.6662) * 1.4 * speed`; the chests show while it carries
/// them, the decor over the neck and body when it has one.
pub(in crate::entity::model) fn adult(m: &Mob) -> Parts {
    let mut r = Rig::new(LLAMA_BONES);
    r.look(HEAD, m);
    r.quadruped_walk(m, [RIGHT_HIND_LEG, LEFT_HIND_LEG, RIGHT_FRONT_LEG, LEFT_FRONT_LEG], motion::LEG_SWING);
    let chest = m.mount.as_ref().is_some_and(|s| s.chest);
    r.shown[RIGHT_CHEST] = chest;
    r.shown[LEFT_CHEST] = chest;
    let decor = decor(m);
    r.shown[DECOR_NECK] = decor.is_some();
    r.shown[DECOR_BODY] = decor.is_some();
    dress(&r, coat(m), decor, [DECOR_NECK_BOXES, DECOR_BODY_BOXES])
}

/// A cria (`BabyLlamaModel`, posed as the adult): a trader cria wears its
/// own decor.
pub(in crate::entity::model) fn baby(m: &Mob) -> Parts {
    let mut r = Rig::new(CRIA_BONES);
    r.look(CRIA_HEAD, m);
    let legs = [CRIA_RIGHT_HIND_LEG, CRIA_LEFT_HIND_LEG, CRIA_RIGHT_FRONT_LEG, CRIA_LEFT_FRONT_LEG];
    r.quadruped_walk(m, legs, motion::LEG_SWING);
    let decor = decor(m);
    r.shown[CRIA_DECOR_HEAD] = decor.is_some();
    r.shown[CRIA_DECOR_BODY] = decor.is_some();
    dress(&r, coat(m), decor, [CRIA_DECOR_HEAD_BOXES, CRIA_DECOR_BODY_BOXES])
}

// ---------------------------------------------------------------- art

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    Snout,
    /// The adult's head and neck (one box), the cria's head.
    Head,
    Ear,
    Body,
    Leg,
    Chest,
}

fn role(cria: bool, bone: usize, cube: usize) -> Role {
    match (cria, bone, cube) {
        (false, HEAD, 0) | (true, CRIA_HEAD, 1) => Role::Snout,
        (false, HEAD | DECOR_NECK, 1) | (false, DECOR_NECK, _) => Role::Head,
        (true, CRIA_HEAD | CRIA_DECOR_HEAD, 0) => Role::Head,
        (false, HEAD, _) | (true, CRIA_HEAD, _) => Role::Ear,
        (false, BODY | DECOR_BODY, _) | (true, CRIA_BODY | CRIA_DECOR_BODY, _) => Role::Body,
        (false, RIGHT_CHEST | LEFT_CHEST, _) => Role::Chest,
        _ => Role::Leg,
    }
}

/// A llama's wool: the fleece's colour, its lighter tips and darker
/// depths, the face's short hair, the toes'.
#[derive(Clone, Copy)]
struct Wool {
    base: Rgb,
    tip: Rgb,
    deep: Rgb,
    face: Rgb,
    toe: Rgb,
}

/// `Llama.Variant`'s coats: creamy, white, brown and gray.
const WOOLS: [Wool; 4] = [
    Wool {
        base: [216, 196, 152],
        tip: [236, 222, 186],
        deep: [182, 158, 114],
        face: [226, 210, 172],
        toe: [92, 74, 56],
    },
    Wool {
        base: [232, 230, 222],
        tip: [248, 247, 242],
        deep: [196, 192, 182],
        face: [238, 236, 228],
        toe: [96, 90, 84],
    },
    Wool { base: [124, 86, 56], tip: [152, 112, 76], deep: [92, 62, 40], face: [140, 102, 70], toe: [52, 38, 28] },
    Wool { base: [128, 124, 118], tip: [158, 154, 148], deep: [94, 90, 86], face: [146, 142, 136], toe: [58, 54, 52] },
];

const EYE: Rgb = [26, 22, 20];
const NOSE: Rgb = [48, 38, 34];

/// Curly fleece: tufts of lighter tips over darker depths.
fn fleece(w: &Wool, at: &At) -> Rgba {
    let [x, y] = at.texel;
    let curl = hash(x / 2, y / 2, 0x11A) * 0.6 + hash(x, y, 0x11B) * 0.4;
    let rgb = if curl > 0.72 {
        w.tip
    } else if curl < 0.24 {
        w.deep
    } else {
        w.base
    };
    fur(rgb, at, 0.18)
}

/// A coat's texel on the adult's or cria's rig: fleece over the neck, body
/// and upper legs, a short-haired face with eyes on its sides and a
/// split lip, inner ears, toes; an adult's chests in wood.
fn coat_texel(w: &Wool, cria: bool, bones: &[Bone], at: &At) -> Option<Rgba> {
    let role = role(cria, at.bone, at.cube);
    let smooth = |rgb: Rgb| fur(rgb, at, 0.08);
    Some(match role {
        Role::Chest => chest_texel(OnFace::of(bones, at), at),
        Role::Snout => {
            if at.front() {
                let (row, edge) = (at.row(), at.inset() == 0);
                if row == 0 && edge {
                    shade(NOSE, 1.0)
                } else if row == at.size.y as i32 - 1 && at.inset() == at.size.x as i32 / 2 - 1 {
                    // The split lip.
                    shade(NOSE, 1.2)
                } else {
                    smooth(mix(w.face, NOSE, 0.12))
                }
            } else if at.bottom() {
                smooth(mix(w.face, w.deep, 0.3))
            } else {
                smooth(w.face)
            }
        }
        Role::Head => {
            // The head's rows on the neck's box (all of the cria's head).
            let head_rows = if cria { 7 } else { 5 };
            let row = at.row();
            if row >= head_rows || at.back() && !cria {
                return Some(fleece(w, at));
            }
            let eye = if cria { (2..=3).contains(&row) } else { (1..=2).contains(&row) };
            if at.side() && eye && at.depth() == 1 {
                return Some(shade(if row == 1 + i32::from(cria) { EYE } else { mix(EYE, [90, 64, 44], 0.5) }, 1.0));
            }
            if at.top() { fleece(w, at) } else { smooth(w.face) }
        }
        Role::Ear => {
            if at.front() {
                smooth(mix(w.deep, [120, 84, 78], 0.4))
            } else {
                smooth(w.face)
            }
        }
        Role::Body => {
            if at.bottom() {
                fur(w.deep, at, 0.2)
            } else {
                fleece(w, at)
            }
        }
        Role::Leg => {
            let rows = at.size.y as i32;
            let row = at.row();
            if at.bottom() || row == rows - 1 {
                speckle(w.toe, at, 0.08)
            } else if row >= rows * 2 / 3 {
                smooth(mix(w.face, w.deep, 0.25))
            } else {
                fleece(w, at)
            }
        }
    })
}

/// A decor's cloth: its field, the trim along its edges, the motif's
/// colour, and the cords and tassels.
#[derive(Clone, Copy)]
struct Cloth {
    field: Rgb,
    trim: Rgb,
    motif: Rgb,
    cord: Rgb,
}

/// A carpet's cloth in its colour.
fn carpet_cloth(dye: DyeColor) -> Cloth {
    let field = dye.sheep_rgb();
    let dark = mix(field, [16, 12, 10], 0.38);
    let light = mix(field, [255, 252, 240], 0.42);
    Cloth { field, trim: dark, motif: light, cord: mix(field, [16, 12, 10], 0.2) }
}

/// The trader's blue blanket with gold trim, a red motif and gold cords.
const TRADER: Cloth = Cloth { field: [44, 72, 150], trim: [222, 178, 60], motif: [182, 52, 46], cord: [236, 202, 92] };

/// A decor texel on the adult's neck and body (Java's cover about a third
/// of the neck's top and sides and a quarter of its front, three fifths
/// of the body's top and two fifths of its sides): a halter over the
/// head, a collar with a tassel round the neck, a blanket over the back
/// with a fringe. On a cria the halter and collar lie on its head and the
/// blanket on its back.
fn decor_texel(c: &Cloth, cria: bool, at: &At) -> Option<Rgba> {
    let role = role(cria, at.bone, at.cube);
    let cloth = |rgb: Rgb| speckle(rgb, at, 0.05);
    let (row, depth) = (at.row(), at.depth());
    match role {
        Role::Head => {
            let (strap, collar) = if cria { (0..=2, 8..=10) } else { (3..=4, 11..=15) };
            let on = if at.top() {
                if cria { depth >= 1 } else { strap.contains(&depth) }
            } else if at.bottom() {
                false
            } else if at.front() {
                collar.contains(&row) && (!cria || row < 10)
                    || (row > *collar.end() && row <= collar.end() + 2 && at.inset() >= at.size.x as i32 / 2 - 1)
            } else if at.back() {
                row == *collar.start()
            } else if cria {
                strap.contains(&row) || collar.contains(&row)
            } else {
                // The cheek strap and noseband, then the collar.
                depth == 2 && row <= 4 || row == 3 && depth <= 1 || collar.contains(&row)
            };
            on.then(|| {
                if collar.contains(&row) && (row == *collar.start() || row == *collar.end()) {
                    cloth(c.trim)
                } else if row > *collar.end() {
                    cloth(c.cord)
                } else if collar.contains(&row) && (at.texel[0] + row) % 3 == 0 {
                    cloth(c.motif)
                } else {
                    cloth(c.field)
                }
            })
        }
        Role::Body => {
            let (from, to, hem) = if cria { (2, 9, 4) } else { (3, 13, 7) };
            if !(from..=to).contains(&depth) || at.bottom() || at.front() || at.back() {
                return None;
            }
            if at.top() {
                let edge = depth == from || depth == to || at.inset() == 0;
                let mid = (from + to) / 2;
                let diamond = (depth - mid).abs() + (at.size.x as i32 / 2 - 1 - at.inset());
                return Some(if edge {
                    cloth(c.trim)
                } else if diamond % 4 == 0 {
                    cloth(c.motif)
                } else {
                    cloth(c.field)
                });
            }
            // The sides: the drape, its trim, then a fringe.
            if row < hem - 1 {
                Some(if row == hem / 2 && depth % 2 == 0 { cloth(c.motif) } else { cloth(c.field) })
            } else if row == hem - 1 {
                Some(cloth(c.trim))
            } else if row == hem && depth % 2 == 1 {
                Some(cloth(c.cord))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Paints one llama coat, carpet or trader decor (adult or cria).
pub(super) fn paint(t: Tex, img: &mut Image) {
    use skins::{LLAMA, LLAMA_BABY, LLAMA_CARPET, TRADER_LLAMA, TRADER_LLAMA_BABY};
    match t {
        t if t < LLAMA_CARPET => {
            let w = WOOLS[usize::from(t - LLAMA)];
            paint_bones(img, LLAMA_BONES, |at| coat_texel(&w, false, LLAMA_BONES, at));
        }
        t if t < TRADER_LLAMA => {
            let c = carpet_cloth(DyeColor::ALL[usize::from(t - LLAMA_CARPET)]);
            paint_bones(img, LLAMA_BONES, |at| decor_texel(&c, false, at));
        }
        TRADER_LLAMA => paint_bones(img, LLAMA_BONES, |at| decor_texel(&TRADER, false, at)),
        t if t < TRADER_LLAMA_BABY => {
            let w = WOOLS[usize::from(t - LLAMA_BABY)];
            paint_bones(img, CRIA_BONES, |at| coat_texel(&w, true, CRIA_BONES, at));
        }
        _ => paint_bones(img, CRIA_BONES, |at| decor_texel(&TRADER, true, at)),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;
    use crate::inventory::Stack;
    use crate::world::block::Block;
    use glam::DVec3;

    /// A llama of the first coat; a trader llama has no mount state in
    /// this game (it can't be ridden, tamed or dressed).
    fn llama(kind: MobKind) -> Mob {
        let mut m = Mob::new(kind, DVec3::ZERO, 0.0);
        if let Some(s) = m.mount.as_mut() {
            s.variant = 0;
        }
        m
    }

    /// The parts are `LlamaModel.createBodyLayer`'s and
    /// `BabyLlamaModel.createBodyLayer`'s, box by box with their nets, and
    /// the decor's neck and body are the same boxes grown 0.5 (0.2).
    #[test]
    fn llamas_are_java_s_textured_models() {
        let leg = (LEG.0, LEG.1, [29, 29]);
        assert_nets(
            LLAMA_BONES,
            &[
                ([-2.0, -14.0, -10.0], [4.0, 4.0, 9.0], [0, 0]),
                ([-4.0, -16.0, -6.0], [8.0, 18.0, 6.0], [0, 14]),
                ([-4.0, -19.0, -4.0], [3.0, 3.0, 2.0], [17, 0]),
                ([1.0, -19.0, -4.0], [3.0, 3.0, 2.0], [17, 0]),
                ([-6.0, -10.0, -7.0], [12.0, 18.0, 10.0], [29, 0]),
                ([-3.0, 0.0, 0.0], [8.0, 8.0, 3.0], [45, 28]),
                ([-3.0, 0.0, 0.0], [8.0, 8.0, 3.0], [45, 41]),
                leg,
                leg,
                leg,
                leg,
                ([-4.0, -16.0, -6.0], [8.0, 18.0, 6.0], [0, 14]),
                ([-6.0, -10.0, -7.0], [12.0, 18.0, 10.0], [29, 0]),
            ],
        );
        assert_nets(
            CRIA_BONES,
            &[
                ([-3.0, -9.0, -4.0], [6.0, 11.0, 4.0], [0, 0]),
                ([-1.5, -7.0, -7.0], [3.0, 3.0, 3.0], [0, 15]),
                ([0.5, -11.0, -3.0], [2.0, 2.0, 2.0], [20, 4]),
                ([-2.5, -11.0, -3.0], [2.0, 2.0, 2.0], [20, 0]),
                ([-1.4, -0.5, -1.5], CRIA_LEG, [0, 45]),
                ([-1.6, -0.5, -1.5], CRIA_LEG, [12, 45]),
                ([-1.4, -0.5, -1.5], CRIA_LEG, [0, 34]),
                ([-1.6, -0.5, -1.5], CRIA_LEG, [12, 34]),
                ([-4.0, -3.0, -8.5], [8.0, 6.0, 13.0], [0, 15]),
                ([-3.0, -9.0, -4.0], [6.0, 11.0, 4.0], [0, 0]),
                ([-4.0, -3.0, -8.5], [8.0, 6.0, 13.0], [0, 15]),
            ],
        );
        for (decor, base, g) in [
            (DECOR_NECK_BOXES[0], HEAD_BOXES[1], 0.5),
            (DECOR_BODY_BOXES[0], BODY_BOXES[0], 0.5),
            (CRIA_DECOR_HEAD_BOXES[0], CRIA_HEAD_BOXES[0], 0.2),
            (CRIA_DECOR_BODY_BOXES[0], CRIA_BODY_BOXES[0], 0.2),
        ] {
            for k in 0..3 {
                assert!((base.min[k] - decor.min[k] - g).abs() < 1e-5 && (decor.max[k] - base.max[k] - g).abs() < 1e-5);
            }
        }
    }

    /// The adult's and cria's feet are on the ground; the walk swings the
    /// right hind and left front legs together; a chested llama's chests
    /// show (never a cria's).
    #[test]
    fn llamas_stand_walk_and_carry_chests_as_java_s() {
        let lowest = |p: &Parts| {
            p.iter()
                .flat_map(|q| {
                    q.boxes.iter().flat_map(move |c| [c.min, c.max].map(|v| (q.pivot + q.rot * Vec3::from(v)).y))
                })
                .fold(f32::MAX, f32::min)
        };
        let mut m = llama(MobKind::Llama);
        let rest = adult(&m);
        assert_eq!(rest.len(), 6);
        assert!(lowest(&rest).abs() < 1e-3);
        assert!(rest.iter().all(|q| q.skin == Skin::one(skins::LLAMA)));
        (m.limb_phase, m.limb_amp) = (1.0, 1.0);
        let walk = adult(&m);
        let rot = |boxes: &'static [Cuboid]| walk[find(&walk, boxes).unwrap()].rot;
        assert_eq!(rot(&RIGHT_HIND_BOXES), rot(&LEFT_FRONT_BOXES));
        assert_eq!(rot(&LEFT_HIND_BOXES), rot(&RIGHT_FRONT_BOXES));
        assert_ne!(rot(&RIGHT_HIND_BOXES), rot(&LEFT_HIND_BOXES));
        m.mount.as_mut().unwrap().chest = true;
        let chested = adult(&m);
        assert!(find(&chested, LEFT_CHEST_BOXES).is_some() && find(&chested, RIGHT_CHEST_BOXES).is_some());
        let mut cria = llama(MobKind::Llama);
        (cria.baby, cria.age) = (true, -24000);
        cria.mount.as_mut().unwrap().chest = true;
        let p = baby(&cria);
        assert_eq!(p.len(), 6, "no chests on a cria");
        assert!(lowest(&p).abs() < 1e-3);
        assert!(p.iter().all(|q| q.skin == Skin::one(skins::LLAMA_BABY)));
    }

    /// Every carpet colour dresses the neck and body with its own texture
    /// after the llama's slots are saved and loaded; a trader llama (no
    /// mount state in this game) wears its decor on the creamy coat, a
    /// trader cria its own decor.
    #[test]
    fn carpets_and_the_trader_s_decor_dress_the_llama() {
        let mut m = llama(MobKind::Llama);
        m.mount.as_mut().unwrap().tame = true;
        assert!(find(&adult(&m), DECOR_BODY_BOXES).is_none(), "no decor bare");
        for dye in DyeColor::ALL {
            m.mount.as_mut().unwrap().slots[1] = Some(Stack::new(Block::carpet(dye), 1));
            let saved = m.mount.as_ref().unwrap().save();
            m.mount = Some(crate::entity::mounts::State::load(MobKind::Llama, &saved).unwrap().into());
            let p = adult(&m);
            let want = Skin::one(skins::LLAMA_CARPET + Tex::from(dye as u8));
            for boxes in [DECOR_NECK_BOXES, DECOR_BODY_BOXES] {
                assert_eq!(p[find(&p, boxes).unwrap()].skin, want, "{dye:?}");
            }
            assert_eq!(skins::java_path(want.0[0]), format!("equipment/llama_body/{}", skins::DYE_NAMES[dye as usize]));
        }
        let trader = llama(MobKind::TraderLlama);
        assert!(trader.mount.as_ref().is_some_and(|s| s.slots[1].is_none()));
        let p = adult(&trader);
        for boxes in [DECOR_NECK_BOXES, DECOR_BODY_BOXES] {
            assert_eq!(p[find(&p, boxes).unwrap()].skin, Skin::one(skins::TRADER_LLAMA));
        }
        assert!(
            p.iter()
                .filter(|q| !q.skin.textures().any(|t| t == skins::TRADER_LLAMA))
                .all(|q| q.skin == Skin::one(skins::LLAMA))
        );
        let mut cria = llama(MobKind::TraderLlama);
        (cria.baby, cria.age) = (true, -24000);
        let p = baby(&cria);
        assert_eq!(p.len(), 8);
        for boxes in [CRIA_DECOR_HEAD_BOXES, CRIA_DECOR_BODY_BOXES] {
            assert_eq!(p[find(&p, boxes).unwrap()].skin, Skin::one(skins::TRADER_LLAMA_BABY));
        }
        assert_eq!(p[find(&p, CRIA_BODY_BOXES).unwrap()].skin, Skin::one(skins::LLAMA_BABY));
    }

    /// The coats are opaque; the decor covers what Java's does (within a
    /// margin): about a third of the neck's top and sides, a quarter of its
    /// front, little of its back, three fifths of the body's top (Java's
    /// south face, turned up) and two fifths of its sides; nothing else.
    #[test]
    fn llama_textures_are_clear_where_java_s_are() {
        let misses = std::cell::RefCell::new(Vec::new());
        let near = |t: Tex, c: &Cuboid, face: Face, want: f32| {
            let got = opaque(t, c, face);
            if (got - want).abs() > 0.15 {
                misses.borrow_mut().push(format!(
                    "{} {:?} {face:?}: {got:.2} vs {want}",
                    skins::java_path(t),
                    c.tex.unwrap().uv
                ));
            }
        };
        let faces = [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South];
        for t in skins::LLAMA..skins::LLAMA_CARPET {
            for c in HEAD_BOXES.iter().chain(BODY_BOXES).chain(&RIGHT_HIND_BOXES).chain(LEFT_CHEST_BOXES) {
                for face in faces {
                    near(t, c, face, 1.0);
                }
            }
        }
        for t in [skins::LLAMA_CARPET, skins::LLAMA_CARPET + 7, skins::LLAMA_CARPET + 15, skins::TRADER_LLAMA] {
            let (neck, body) = (&HEAD_BOXES[1], &BODY_BOXES[0]);
            for (face, want) in
                [(Face::Down, 0.33), (Face::Up, 0.0), (Face::West, 0.37), (Face::North, 0.25), (Face::South, 0.06)]
            {
                near(t, neck, face, want);
            }
            for (face, want) in
                [(Face::South, 0.61), (Face::West, 0.44), (Face::East, 0.43), (Face::North, 0.0), (Face::Down, 0.0)]
            {
                near(t, body, face, want);
            }
            assert_eq!(opaque(t, &HEAD_BOXES[0], Face::North), 0.0);
            assert_eq!(opaque(t, &RIGHT_HIND_BOXES[0], Face::West), 0.0);
        }
        let (head, body) = (&CRIA_HEAD_BOXES[0], &CRIA_BODY_BOXES[0]);
        let t = skins::TRADER_LLAMA_BABY;
        for (face, want) in
            [(Face::Down, 0.67), (Face::Up, 0.0), (Face::West, 0.5), (Face::North, 0.21), (Face::South, 0.09)]
        {
            near(t, head, face, want);
        }
        near(t, body, Face::Down, 0.62);
        near(t, body, Face::West, 0.46);
        assert_eq!(opaque(t, &CRIA_HEAD_BOXES[1], Face::North), 0.0);
        for t in skins::LLAMA_BABY..skins::TRADER_LLAMA_BABY {
            for c in CRIA_HEAD_BOXES.iter().chain(CRIA_BODY_BOXES).chain(CRIA_LEFT_FRONT_BOXES) {
                for face in faces {
                    near(t, c, face, 1.0);
                }
            }
        }
        let misses = misses.into_inner();
        assert!(misses.is_empty(), "{misses:#?}");
    }
}
