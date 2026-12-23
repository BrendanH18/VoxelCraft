//! v1.14 Track 10: the evoker's fangs on Java 26.4.1's textured
//! `EvokerFangsModel` (64 × 32): a stone root that rises out of the ground
//! with two toothed jaws that swing shut on whatever stands over it, then
//! sinks and shrinks away over the last tenth of its bite.

use std::f32::consts::{FRAC_PI_2, PI};

use glam::DVec3;

use super::super::rig::{Bone, MODEL_ROOT, ROOT, Rig, bone, jtex};
use super::*;
use crate::entity::illager::Fang;

const BASE: usize = 0;
const UPPER: usize = 1;
const LOWER: usize = 2;
const ZERO: [f32; 3] = [0.0; 3];

static F_BASE: &[Cuboid] = &[jtex(ZERO, [10.0, 12.0, 10.0], [0, 0])];
static F_JAW: &[Cuboid] = &[jtex(ZERO, [4.0, 14.0, 8.0], [40, 0])];

/// `EvokerFangsModel.createBodyLayer`.
pub(in crate::entity::model) static FANG_BONES: &[Bone] = &[
    bone(F_BASE, ROOT, [-5.0, 24.0, -5.0], ZERO),
    bone(F_JAW, BASE as u8, [6.5, 0.0, 1.0], [0.0, 0.0, 2.042_035]),
    bone(F_JAW, BASE as u8, [3.5, 0.0, 9.0], [0.0, PI, 4.241_150_4]),
];

/// `EvokerFangsModel.setupAnim` at a bite's progress (0 to 1).
fn pose(bite: f32) -> Parts {
    let mut r = Rig::new(FANG_BONES);
    let shut = (bite * 2.0).min(1.0);
    let open = (1.0 - shut * shut * shut) * 0.35 * PI;
    r.z_rot(UPPER, PI - open);
    r.z_rot(LOWER, PI + open);
    r.at[BASE][1] -= (bite + (bite * 2.7).sin()) * 7.2;
    let scale = if bite > 0.9 { (1.0 - bite) / 0.1 } else { 1.0 };
    r.at[MODEL_ROOT] = [0.0, 24.0 - 20.0 * scale, 0.0];
    r.scale[MODEL_ROOT] = [scale; 3];
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::EVOKER_FANGS));
    p
}

/// `EvokerFangsRenderer.submit`: every fang above the ground.
pub fn build(fangs: &[Fang], camera: DVec3, alpha: f64, out: &mut EntityMesh) {
    for f in fangs {
        let bite = f.progress(alpha as f32);
        if bite <= 0.0 {
            continue;
        }
        let rel = (f.pos - camera).as_vec3();
        let light = ([(f.light.0 * 255.0) as u8, 0, 0, 0], (f.light.1 * 255.0) as u8);
        // `rotateDegrees(YP, 90 - yRot)`, where `yRot` is the cast's own
        // angle in degrees: the jaws open to either side of its line.
        let body = Quat::from_rotation_y(-FRAC_PI_2 - f.yaw);
        for p in pose(bite).iter() {
            let xf = |v: Vec3| rel + body * (p.pivot + p.rot * (p.stretch * v)) / 16.0;
            let frame = BoxFrame::new(&xf, body * p.rot);
            for c in p.boxes {
                let tex = c.tex.as_ref().expect("a textured box");
                skins::push(out, c, tex, (p.skin, None), &frame, light, (FIRE, 0.0));
            }
        }
    }
}

// ------------------------------------------------------------------- art

const STONE: Rgb = [92, 86, 79];
const STONE_DARK: Rgb = [60, 55, 51];
const STONE_LIT: Rgb = [122, 115, 105];
const FANG: Rgb = [204, 198, 174];
const FANG_DARK: Rgb = [158, 150, 126];

/// How far a tooth reaches from the jaw's bone at `y` down it (texels):
/// long and short by turns.
fn tooth(y: i32) -> i32 {
    [2, 4, 3, 1][(y.rem_euclid(4)) as usize]
}

fn texel(at: &At) -> Option<Rgba> {
    let [tx, ty] = at.texel;
    let grain = hash(tx.div_euclid(2), ty.div_euclid(2), 0xFA0);
    let stone = mix(STONE, if grain > 0.6 { STONE_LIT } else { STONE_DARK }, 0.45);
    let c = if at.bone == BASE {
        let crack = (tx + ty * 2) % 9 == 0 && at.noise(0xFA1) > 0.3;
        if crack { STONE_DARK } else { stone }
    } else {
        use skins::Face;
        let (face, x, y) = net_face(&F_JAW[0], at.texel);
        // The side the jaws hinge on is stone; teeth stand out from it on
        // the three round it, and the last is open.
        match face {
            Face::East => {
                if x == 0 || x == 7 {
                    STONE_DARK
                } else {
                    stone
                }
            }
            Face::West => return None,
            Face::North => {
                let out = 3 - x;
                if out >= tooth(y) {
                    return None;
                } else if out == 0 {
                    stone
                } else {
                    mix(FANG_DARK, FANG, out as f32 / 3.0)
                }
            }
            Face::South => {
                if x >= tooth(y + 2) {
                    return None;
                } else if x == 0 {
                    stone
                } else {
                    mix(FANG_DARK, FANG, x as f32 / 3.0)
                }
            }
            _ => {
                let out = 3 - x;
                if out >= tooth(y) {
                    return None;
                } else if out == 0 {
                    stone
                } else {
                    FANG
                }
            }
        }
    };
    Some(speckle(c, at, 0.06))
}

/// Paints the fangs' texture.
pub(super) fn paint(img: &mut Image) {
    paint_bones(img, FANG_BONES, texel);
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_model, assert_painted, assert_turn};
    use super::*;
    use crate::entity::model::skins::Face;

    /// `EvokerFangsModel.createBodyLayer`; the jaws are open on one side.
    #[test]
    fn the_fangs_are_java_s_textured_model() {
        let jaw = (ZERO, [4.0, 14.0, 8.0], [40, 0], 0.0, false);
        assert_model(
            FANG_BONES,
            &[
                (ROOT, [-5.0, 24.0, -5.0], ZERO, &[(ZERO, [10.0, 12.0, 10.0], [0, 0], 0.0, false)]),
                (0, [6.5, 0.0, 1.0], [0.0, 0.0, 2.042_035], &[jaw]),
                (0, [3.5, 0.0, 9.0], [0.0, PI, 4.241_150_4], &[jaw]),
            ],
        );
        assert_painted(skins::EVOKER_FANGS, FANG_BONES, &[(UPPER, 0, Face::West), (LOWER, 0, Face::West)]);
    }

    /// `EvokerFangsModel.setupAnim`: the root rises out of the ground, the
    /// jaws are shut by half way, and the last tenth shrinks it away.
    #[test]
    fn the_fangs_rise_bite_and_shrink() {
        // Before the bite the root's top is 4 pixels under the ground.
        let start = pose(0.0);
        assert!((start[BASE].pivot.y + 4.0).abs() < 1e-4, "{}", start[BASE].pivot.y);
        assert_turn(&start[UPPER], [0.0, 0.0, PI - 0.35 * PI]);
        assert_turn(&start[LOWER], [0.0, PI, PI + 0.35 * PI]);
        let shut = pose(0.5);
        assert_turn(&shut[UPPER], [0.0, 0.0, PI]);
        let up = (0.5 + (0.5f32 * 2.7).sin()) * 7.2 - 4.0;
        assert!((shut[BASE].pivot.y - up).abs() < 1e-3, "{}", shut[BASE].pivot.y);
        assert_eq!(shut[BASE].stretch, glam::Mat3::IDENTITY);
        let half_gone = pose(0.95);
        assert!((half_gone[BASE].stretch.x_axis.x - 0.5).abs() < 1e-3);
        assert!(half_gone.iter().all(|p| p.skin == skins::Skin::one(skins::EVOKER_FANGS)));
    }

    /// A fang is a few of the textured boxes, and nothing before its own
    /// bite starts.
    #[test]
    fn fangs_draw_as_textured_boxes() {
        let mut fangs = [Fang::new(DVec3::new(2.0, 0.0, 0.0), 0.0, 5, 0), Fang::new(DVec3::ZERO, 0.0, 0, 0)];
        let mut out = EntityMesh::default();
        build(&fangs, DVec3::ZERO, 0.5, &mut out);
        assert!(out.skinned().is_empty(), "both still wait");
        (fangs[0].warmup, fangs[0].life) = (-1, 12);
        build(&fangs, DVec3::ZERO, 0.0, &mut out);
        assert_eq!((out.skinned().len(), out.boxes().len(), out.len()), (3, 0, 0));
    }

    /// `EvokerFangs.getAnimationProgress(a)`: `1 - (lifeTicks - 2 - a) / 20`,
    /// so the bite moves with every frame and one tick runs into the next.
    #[test]
    fn a_bite_moves_between_ticks() {
        let mut fang = Fang::new(DVec3::ZERO, 0.0, -1, 0);
        for (life, alpha, progress) in
            [(22, 0.0, 0.0), (22, 0.5, 0.025), (12, 0.5, 0.525), (3, 1.0, 1.0), (2, 0.5, 1.0)]
        {
            fang.life = life;
            assert!((fang.progress(alpha) - progress).abs() < 1e-6, "{life} {alpha}: {}", fang.progress(alpha));
        }
        // The root's height in what is drawn, in blocks.
        let height = |fang: &Fang, alpha: f64| {
            let mut out = EntityMesh::default();
            build(std::slice::from_ref(fang), DVec3::ZERO, alpha, &mut out);
            out.skinned()[0].rows[1][3]
        };
        fang.life = 18;
        let (start, mid, end) = (height(&fang, 0.0), height(&fang, 0.5), height(&fang, 1.0));
        assert!(start < mid && mid < end, "{start} {mid} {end}");
        fang.life = 17;
        assert!((height(&fang, 0.0) - end).abs() < 1e-5);
    }
}
