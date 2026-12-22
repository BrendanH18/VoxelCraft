//! v1.14 Track 11: the slime and the sulfur cube on Java 26.4.1's textured
//! models, and the squash and stretch they share with the magma cube.
//!
//! - The slime on `SlimeModel` (64 × 32): a body with a face, inside a
//!   shell `SlimeOuterLayer` blends over it.
//! - The sulfur cube on `SulfurCubeModel` (128 × 128 grown, 64 × 64 small):
//!   `SulfurCubeInnerLayer`'s body, or the block or skull it holds, inside a
//!   blended shell.
//! - `AbstractCubeMobRenderer.applySizeAndSquish`: a cube flattened by its
//!   squish grows as wide as it loses in height. The size itself is
//!   `model::build`'s.

use super::super::rig::{Bone, MODEL_ROOT, ROOT, Rig, bone, jtex};
use super::*;
use skins::blended::{Blend, Mode};

const ZERO: [f32; 3] = [0.0; 3];

/// `AbstractCubeMobRenderer.downscaleSlightly`, which keeps a shell off
/// the blocks it touches.
const DOWNSCALE: f32 = 0.999;

/// `applySizeAndSquish`: how wide and how high the cube is drawn for its
/// size.
fn squashed(squish: f32, size: u8) -> [f32; 3] {
    let w = 1.0 / (squish / (f32::from(size) * 0.5 + 1.0) + 1.0);
    [w, 1.0 / w, w]
}

/// Scales the model about the feet by `s`, `lift` pixels above them.
fn about_feet(r: &mut Rig, s: [f32; 3], lift: f32) {
    r.at[MODEL_ROOT] = [0.0, 24.0 * (1.0 - s[1]) - lift, 0.0];
    r.scale[MODEL_ROOT] = s;
}

// ---------------------------------------------------------------- slime

static SLIME_BODY: &[Cuboid] = &[jtex([-3.0, 17.0, -3.0], [6.0; 3], [0, 16])];
static SLIME_FACE: &[Cuboid] = &[
    jtex([-3.25, 18.0, -3.5], [2.0; 3], [32, 0]),
    jtex([1.25, 18.0, -3.5], [2.0; 3], [32, 4]),
    jtex([0.0, 21.0, -3.5], [1.0; 3], [32, 8]),
];
/// `SlimeModel.createOuterBodyLayer`.
pub(super) static SLIME_SHELL: &[Cuboid] = &[jtex([-4.0, 16.0, -4.0], [8.0; 3], [0, 0])];

pub(in crate::entity::model) static SLIME_BONES: &[Bone] =
    &[bone(SLIME_BODY, ROOT, ZERO, ZERO), bone(SLIME_FACE, ROOT, ZERO, ZERO)];
static SLIME_SHELL_BONES: &[Bone] = &[bone(SLIME_SHELL, ROOT, ZERO, ZERO)];

pub(in crate::entity::model) fn slime(m: &Mob, alpha: f32) -> Parts {
    let mut r = Rig::new(SLIME_BONES);
    // Just off the ground, which the shell's underside would share.
    about_feet(&mut r, squashed(m.squish(alpha), m.size).map(|s| s * DOWNSCALE), 0.02);
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::SLIME));
    p
}

/// `MagmaCubeModel.setupAnim`'s spreading slices and the magma cube's
/// squash: slice i of `slices` moves `(4 - i) * squish * 1.7` pixels up
/// while it stretches.
pub(super) fn squash_magma(r: &mut Rig, slices: std::ops::Range<usize>, m: &Mob, alpha: f32) {
    let squish = m.squish(alpha);
    about_feet(r, squashed(squish, m.size), 0.0);
    for (i, slice) in slices.enumerate() {
        r.at[slice][1] = -(4.0 - i as f32) * squish.max(0.0) * 1.7;
    }
}

// ---------------------------------------------------------------- sulfur cube

static SULFUR_BODY: &[Cuboid] = &[jtex([-8.0; 3], [16.0; 3], [0, 36])];
static SULFUR_SHELL: &[Cuboid] = &[jtex([-9.0; 3], [18.0; 3], [0, 0])];
static SMALL_BODY: &[Cuboid] = &[jtex([-4.0; 3], [8.0; 3], [0, 20])];
static SMALL_SHELL: &[Cuboid] = &[jtex([-5.0; 3], [10.0; 3], [0, 0])];

pub(in crate::entity::model) static SULFUR_BONES: &[Bone] = &[bone(SULFUR_BODY, ROOT, ZERO, ZERO)];
static SULFUR_SHELL_BONES: &[Bone] = &[bone(SULFUR_SHELL, ROOT, ZERO, ZERO)];
static SMALL_BONES: &[Bone] = &[bone(SMALL_BODY, ROOT, ZERO, ZERO)];
static SMALL_SHELL_BONES: &[Bone] = &[bone(SMALL_SHELL, ROOT, ZERO, ZERO)];

/// `SulfurCubeRenderer.scale`: half size grown and full size small, the
/// swell of a fuse's last ticks (`TntRenderer.getSwellAmount`), and where
/// the cube's middle sits. Its own size is 2 or 1. Returns the scale on
/// each axis and the middle's height in pixels of the model.
fn sulfur_scale(m: &Mob, invisible: bool, alpha: f32) -> ([f32; 3], f32) {
    let small = m.size == 1;
    let (offset, half) = if small { (1.24, 1.0) } else { (0.98, 0.5) };
    let up = if invisible { 0.0 } else { 1.0 / 16.0 };
    let squish = if m.sulfur_has_block() { 0.0 } else { m.squish(alpha) };
    let fuse = m.sulfur_cube.as_ref().filter(|s| s.primed()).map_or(0.0, |s| s.fuse as f32 - alpha + 1.0);
    let swell = if fuse > 0.0 && fuse < 10.0 { (1.0 - fuse / 10.0).powi(4) * 0.3 } else { 0.0 };
    let s = squashed(squish, m.size).map(|s| s * DOWNSCALE * half * (1.0 + swell));
    (s, s[1] * 16.0 * (1.501 - offset + up))
}

pub(in crate::entity::model) fn sulfur_cube(m: &Mob, alpha: f32) -> Parts {
    let invisible = m.effects.has(crate::simulation::effects::Effect::Invisibility);
    let (small, (s, middle)) = (m.size == 1, sulfur_scale(m, invisible, alpha));
    let mut r = Rig::new(if small { SMALL_BONES } else { SULFUR_BONES });
    r.scale[MODEL_ROOT] = s;
    r.at[MODEL_ROOT] = [0.0, 24.0 - middle, 0.0];
    // The body gives way to what the cube holds.
    r.skip[0] = m.sulfur_has_block() || head(m).is_some();
    let mut p = r.parts();
    if p.is_empty() {
        // The shell's place, with nothing of its own to draw.
        r.skip[0] = false;
        p = r.parts();
        p.data[0].boxes = &[];
    }
    p.skin_all(skins::Skin::one(if small { skins::SULFUR_CUBE_INNER_SMALL } else { skins::SULFUR_CUBE_INNER }));
    p
}

/// The skull a sulfur cube holds or wears.
pub(in crate::entity::model) fn head(m: &Mob) -> Option<crate::inventory::Stack> {
    use crate::entity::equipment::Slot;
    worn_head::worn_skull(m.sulfur_body().copied().or_else(|| m.equipment.get(Slot::Head).copied()))
}

/// The block it holds (`SulfurCubeInnerLayer`: about the cube's middle,
/// half size in a small one), as an item model.
pub(in crate::entity::model) fn sulfur_block(
    m: &Mob,
    posed: &Parts,
    origin: Vec3,
    body: Quat,
    scale: f32,
    light: (f32, f32),
    out: &mut EntityMesh,
) {
    use glam::Mat4;
    if head(m).is_some() {
        return;
    }
    let (Some(block), Some(cube)) = (m.sulfur_body().and_then(|s| s.item.block()), posed.first()) else { return };
    let half = if m.size == 1 { 0.5 } else { 1.0 };
    let transform = Mat4::from_scale_rotation_translation(Vec3::splat(scale / 16.0), body, origin)
        * Mat4::from_translation(cube.pivot)
        * Mat4::from_mat3(cube.stretch)
        * Mat4::from_scale(Vec3::splat(16.0 * half))
        * Mat4::from_translation(Vec3::new(-0.5, -0.518, -0.5));
    out.push_held(HeldItemModel {
        stack: crate::inventory::Stack::new(block, 1),
        transform,
        sky_light: light.0,
        block_light: light.1,
        block: Some(block),
        icon: None,
        tint: None,
        view: BLOCK_VIEW,
    });
}

/// Where `CustomHeadLayer` puts a sulfur cube's skull, and the scale of its
/// model there: the head part is the cube's middle, inside the renderer's
/// scale (`worn_head::transform` scales about the feet).
pub(in crate::entity::model) fn head_at(posed: &Parts) -> (Vec3, f32) {
    let Some(cube) = posed.first() else { return (Vec3::ZERO, 1.0) };
    let s = cube.stretch.y_axis.y;
    (cube.pivot / (s * worn_head::Transforms::SULFUR_CUBE.vertical_scale), s)
}

/// How white a sulfur cube's body or block flashes: `TntRenderer.isLit`
/// every other five ticks of its fuse, `OverlayTexture`'s whitest column.
pub(in crate::entity::model) fn fuse_flash(m: &Mob, alpha: f32) -> f32 {
    let Some(s) = m.sulfur_cube.as_ref().filter(|s| s.primed()) else { return 0.0 };
    if ((s.fuse as f32 - alpha + 1.0) as i32 / 5) % 2 == 0 { 0.75 } else { 0.0 }
}

/// The blended shell round either cube, where `posed` puts its body.
pub(super) fn shell(m: &Mob, posed: &Parts, draw: &mut dyn FnMut(&Part, &Blend)) {
    let Some(first) = posed.first() else { return };
    let (boxes, tex) = match m.kind {
        MobKind::Slime => (SLIME_SHELL, skins::SLIME),
        _ if m.size == 1 => (SMALL_SHELL, skins::SULFUR_CUBE_OUTER_SMALL),
        _ => (SULFUR_SHELL, skins::SULFUR_CUBE_OUTER),
    };
    draw(&Part { boxes, ..*first }, &Blend::new(tex, Mode::Mix));
}

/// The white flash over a block the cube holds, which the item model pass
/// can't tint: the lit fuse is TNT's, a whole block.
pub(super) fn block_flash(m: &Mob, posed: &Parts, alpha: f32, draw: &mut dyn FnMut(&Part, &Blend)) {
    let flash = fuse_flash(m, alpha);
    let Some(first) = posed.first().filter(|_| flash > 0.0 && m.sulfur_has_block()) else { return };
    let (boxes, tex) = if m.size == 1 {
        (SMALL_BODY, skins::SULFUR_CUBE_INNER_SMALL)
    } else {
        (SULFUR_BODY, skins::SULFUR_CUBE_INNER)
    };
    let color = [255, 255, 255, (flash * 255.0) as u8];
    draw(&Part { boxes, ..*first }, &Blend { color, flash: 1.0, grow: 0.05, ..Blend::new(tex, Mode::Over) });
}

// ---------------------------------------------------------------- art

const JELLY: Rgb = [112, 188, 92];
const JELLY_DARK: Rgb = [78, 150, 66];
const JELLY_LIGHT: Rgb = [152, 216, 124];
const CORE: Rgb = [88, 160, 70];
const CORE_DARK: Rgb = [62, 128, 54];
const SLIME_EYE: Rgb = [30, 52, 26];
const SLIME_MOUTH: Rgb = [40, 68, 32];

/// How far in from the nearest edge of its face a texel is.
fn rim(at: &At) -> i32 {
    let edge = |i: i32, n: f32| i.min(n.round() as i32 - 1 - i);
    let (row, col, depth) = (edge(at.row(), at.size.y), at.inset(), edge(at.depth(), at.size.z));
    if at.side() {
        row.min(depth)
    } else if at.top() || at.bottom() {
        col.min(depth)
    } else {
        row.min(col)
    }
}

/// The slime's body: green jelly, denser toward the ground, with dark
/// eyes and mouth standing out of its face.
fn slime_texel(at: &At) -> Option<Rgba> {
    if at.bone == 1 {
        let c = if at.cube == 2 {
            SLIME_MOUTH
        } else if at.front() && at.row() == 0 && at.col() == i32::from(at.cube == 0) {
            // A glint in each eye.
            [126, 170, 104]
        } else {
            SLIME_EYE
        };
        return Some(speckle(c, at, 0.05));
    }
    let deep = at.row() as f32 / 6.0;
    let c = mix(CORE, CORE_DARK, if at.top() { 0.0 } else { deep * 0.7 });
    let blob = hash(at.texel[0] / 2, at.texel[1] / 2, 0x511);
    Some(speckle(if blob > 0.78 { mix(c, JELLY, 0.6) } else { c }, at, 0.05))
}

/// The shell: a see-through skin, brighter along its edges, with a shine
/// on the upper corners.
fn slime_shell_texel(at: &At) -> Option<Rgba> {
    let row = at.row();
    let c = match rim(at) {
        0 => JELLY_DARK,
        1 if !at.bottom() && !at.top() && row == 1 && at.inset() == 1 => [206, 242, 184],
        1 => JELLY,
        _ if at.noise(0x5E1) > 0.88 => JELLY_LIGHT,
        _ => JELLY,
    };
    let [r, g, b, _] = speckle(c, at, 0.05);
    Some([r, g, b, 172])
}

const SULFUR: Rgb = [214, 192, 74];
const SULFUR_DEEP: Rgb = [170, 140, 44];
const SULFUR_PALE: Rgb = [240, 226, 134];
const SULFUR_EYE: Rgb = [74, 54, 22];
const SULFUR_EMBER: Rgb = [226, 126, 46];

/// The sulfur cube's body, `n` texels a side: grainy mustard crystal with
/// pores, and a sleepy face.
fn sulfur_texel(at: &At) -> Option<Rgba> {
    let n = at.size.x.round() as i32;
    let (row, inset) = (at.row(), at.inset());
    let k = n / 8;
    if at.front() {
        // Half-shut eyes: a dark lid line over an ember pupil.
        let (r, i) = (row / k, inset / k);
        let across = inset % k;
        if r == 3 && (1..=2).contains(&i) {
            return Some(speckle(if row % k == 0 || k == 1 { SULFUR_EYE } else { SULFUR_EMBER }, at, 0.06));
        }
        // A small wavering mouth.
        if r == 5 && i == 3 && (k == 1 || row % k == across % 2) {
            return Some(speckle(SULFUR_EYE, at, 0.06));
        }
    }
    let blob = hash(at.texel[0] / 3, at.texel[1] / 3, 0x50F);
    let c = if at.noise(0x50E) > 0.94 {
        SULFUR_DEEP
    } else if blob > 0.7 {
        mix(SULFUR, SULFUR_PALE, 0.55)
    } else if blob < 0.22 {
        mix(SULFUR, SULFUR_DEEP, 0.5)
    } else {
        SULFUR
    };
    let c = if at.top() { mix(c, SULFUR_PALE, 0.2) } else { mix(c, SULFUR_DEEP, row as f32 / n as f32 * 0.35) };
    Some(speckle(c, at, 0.06))
}

/// Its shell: cloudy yellow jelly, thick along the edges, thin in the
/// middle and speckled with crystals.
fn sulfur_shell_texel(at: &At) -> Option<Rgba> {
    let edge = rim(at);
    let grain = at.noise(0x5F0);
    let (c, alpha) = match edge {
        0 => (SULFUR_PALE, 214),
        1 => (mix(SULFUR, SULFUR_PALE, 0.5), 150),
        _ if grain > 0.965 => ([255, 246, 190], 230),
        _ if hash(at.texel[0] / 3, at.texel[1] / 3, 0x5F1) > 0.72 => (SULFUR_PALE, 98),
        _ => (SULFUR, 74),
    };
    let [r, g, b, _] = speckle(c, at, 0.05);
    Some([r, g, b, alpha])
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    match t {
        skins::SLIME => {
            paint_bones(img, SLIME_SHELL_BONES, slime_shell_texel);
            paint_bones(img, SLIME_BONES, slime_texel);
        }
        skins::SULFUR_CUBE_OUTER => paint_bones(img, SULFUR_SHELL_BONES, sulfur_shell_texel),
        skins::SULFUR_CUBE_INNER => paint_bones(img, SULFUR_BONES, sulfur_texel),
        skins::SULFUR_CUBE_OUTER_SMALL => paint_bones(img, SMALL_SHELL_BONES, sulfur_shell_texel),
        _ => paint_bones(img, SMALL_BONES, sulfur_texel),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;
    use glam::DVec3;

    const FACES: [Face; 6] = [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South];

    /// `SlimeModel`'s and `SulfurCubeModel`'s `addBox` numbers.
    #[test]
    fn the_cubes_are_java_s_textured_models() {
        assert_nets(
            SLIME_BONES,
            &[
                ([-3.0, 17.0, -3.0], [6.0; 3], [0, 16]),
                ([-3.25, 18.0, -3.5], [2.0; 3], [32, 0]),
                ([1.25, 18.0, -3.5], [2.0; 3], [32, 4]),
                ([0.0, 21.0, -3.5], [1.0; 3], [32, 8]),
            ],
        );
        assert_nets(SLIME_SHELL_BONES, &[([-4.0, 16.0, -4.0], [8.0; 3], [0, 0])]);
        assert_nets(SULFUR_BONES, &[([-8.0; 3], [16.0; 3], [0, 36])]);
        assert_nets(SULFUR_SHELL_BONES, &[([-9.0; 3], [18.0; 3], [0, 0])]);
        assert_nets(SMALL_BONES, &[([-4.0; 3], [8.0; 3], [0, 20])]);
        assert_nets(SMALL_SHELL_BONES, &[([-5.0; 3], [10.0; 3], [0, 0])]);
    }

    /// Bodies are opaque, shells see-through all over but nowhere missing.
    #[test]
    fn shells_are_see_through_and_bodies_are_not() {
        let all = skins::textures();
        for face in FACES {
            for (t, c) in [
                (skins::SLIME, &SLIME_BODY[0]),
                (skins::SLIME, &SLIME_FACE[0]),
                (skins::SLIME, &SLIME_FACE[2]),
                (skins::SULFUR_CUBE_INNER, &SULFUR_BODY[0]),
                (skins::SULFUR_CUBE_INNER_SMALL, &SMALL_BODY[0]),
                (skins::SLIME, &SLIME_SHELL[0]),
                (skins::SULFUR_CUBE_OUTER, &SULFUR_SHELL[0]),
                (skins::SULFUR_CUBE_OUTER_SMALL, &SMALL_SHELL[0]),
            ] {
                assert_eq!(opaque(t, c, face), 1.0, "{} {face:?}", skins::java_path(t));
                let shell = c.tex.unwrap().uv == [0, 0];
                let [x, y, w, h] = skins::rect(face, &c.tex.unwrap()).map(|v| v as i32);
                for yy in y..y + h {
                    for xx in x..x + w {
                        let a = all[usize::from(t)].get(xx, yy)[3];
                        assert_eq!(a < 255, shell, "{} ({xx}, {yy}) alpha {a}", skins::java_path(t));
                    }
                }
            }
        }
    }

    /// `applySizeAndSquish` by hand for a size 2 cube at squish -0.3:
    /// `ss = -0.15`, 1.176 times as wide and 0.85 as high.
    #[test]
    fn a_flattened_cube_is_wider_and_lower() {
        let [x, y, z] = squashed(-0.3, 2);
        assert!((x - 1.0 / 0.85).abs() < 1e-5 && (y - 0.85).abs() < 1e-5 && x == z);
        assert_eq!(squashed(0.0, 4), [1.0; 3]);
        let mut m = Mob::new(MobKind::Slime, DVec3::ZERO, 0.0);
        m.set_size(2);
        m.on_ground = false;
        for _ in 0..3 {
            m.advance_walk(DVec3::ZERO);
        }
        let p = slime(&m, 1.0);
        let (wide, high) = (p[0].stretch.x_axis.x, p[0].stretch.y_axis.y);
        assert!(high > 1.05 && wide < 0.97, "in the air it stretches: {wide} {high}");
        // The feet stay on the ground: the shell's underside at 24 pixels down.
        let foot = p[0].pivot.y - 24.0 * high;
        assert!(foot.abs() < 0.05, "{foot}");
    }

    /// The grown sulfur cube's shell is 18 pixels wide from the ground up
    /// and the small one's 10 (`SulfurCubeRenderer.scale`); a held block
    /// takes the body's place and stops the squash.
    #[test]
    fn sulfur_cubes_are_java_s_sizes_and_hold_their_block() {
        for (size, wide, low) in [(2u8, 18.0f32, 0.33f32), (1, 10.0, 0.17)] {
            let mut m = Mob::new(MobKind::SulfurCube, DVec3::ZERO, 0.0);
            m.set_sulfur_size(size);
            let p = sulfur_cube(&m, 1.0);
            let k = f32::from(size);
            let mut shells = Vec::new();
            shell(&m, &p, &mut |part, blend| shells.push((*part, *blend)));
            let (part, _) = shells[0];
            let half = part.boxes[0].max[0] * part.stretch.x_axis.x * k;
            assert!((half * 2.0 - wide).abs() < 0.05, "size {size}: {half}");
            let bottom = (part.pivot.y + part.boxes[0].min[1] * part.stretch.y_axis.y) * k;
            assert!((bottom - low).abs() < 0.05, "size {size}: {bottom}");
        }
        let mut m = Mob::new(MobKind::SulfurCube, DVec3::ZERO, 0.0);
        m.set_sulfur_size(2);
        let bare = sulfur_cube(&m, 1.0);
        assert!(!bare[0].boxes.is_empty());
        let stone = crate::inventory::Stack::new(crate::world::block::Block::STONE, 1);
        m.equipment.set(crate::entity::equipment::Slot::Body, Some(stone));
        assert!(m.sulfur_has_block());
        let full = sulfur_cube(&m, 1.0);
        assert_eq!(full.len(), 1);
        assert!(full[0].boxes.is_empty() && full[0].pivot == bare[0].pivot);
        let mut out = EntityMesh::default();
        sulfur_block(&m, &full, Vec3::ZERO, Quat::IDENTITY, 2.0, (1.0, 0.0), &mut out);
        let t = out.held_items()[0].transform;
        let (lo, hi) = (t.transform_point3(Vec3::ZERO), t.transform_point3(Vec3::ONE));
        assert!((hi.x - lo.x - 0.999).abs() < 1e-3, "a whole block: {lo} {hi}");
        assert!((hi.y + lo.y) / 2.0 > 0.5 && lo.y > 0.0, "inside the shell: {lo} {hi}");
    }

    /// `MagmaCubeModel.setupAnim`: stretched, the top slice rises
    /// `4 * squish * 1.7` pixels, the fourth a quarter of that, and the
    /// lower half goes the other way; flattened, none move.
    #[test]
    fn a_stretched_magma_cube_spreads_its_slices() {
        let mut m = Mob::new(MobKind::MagmaCube, DVec3::ZERO, 0.0);
        m.set_size(1);
        let bones = super::super::fire_mobs::MAGMA_CUBE_BONES;
        let spread = |m: &Mob| {
            let mut r = Rig::new(bones);
            squash_magma(&mut r, 0..8, m, 1.0);
            std::array::from_fn::<f32, 8, _>(|i| r.at[i][1])
        };
        assert_eq!(spread(&m), [0.0; 8]);
        m.on_ground = false;
        for _ in 0..3 {
            m.advance_walk(DVec3::ZERO);
        }
        let s = m.squish(1.0);
        assert!(s > 0.4);
        let at = spread(&m);
        assert!((at[0] + 6.8 * s).abs() < 1e-4 && (at[3] + 1.7 * s).abs() < 1e-4, "{at:?}");
        assert!(at[4].abs() < 1e-6 && (at[7] - 5.1 * s).abs() < 1e-4, "{at:?}");
        m.on_ground = true;
        for _ in 0..4 {
            m.advance_walk(DVec3::ZERO);
        }
        assert!(m.squish(1.0) < 0.0);
        assert_eq!(spread(&m), [0.0; 8]);
    }
}
