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
/// half size in a small one): white as its fuse flashes, else red with the
/// cube when it is hurt.
pub(in crate::entity::model) fn sulfur_block(
    m: &Mob,
    posed: &Parts,
    (origin, body, scale): (Vec3, Quat, f32),
    light: ([u8; 4], u8),
    alpha: f32,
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
    let overlay = if fuse_flash(m, alpha) > 0.0 { Overlay::White(1.0) } else { hurt(light.0) };
    push_block(block, transform, light, overlay, out);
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

// ---------------------------------------------------------------- art

const JELLY: Rgb = [118, 200, 98];
const JELLY_DARK: Rgb = [74, 152, 62];
const JELLY_LIGHT: Rgb = [156, 224, 130];
const CORE: Rgb = [84, 170, 64];
const CORE_DARK: Rgb = [48, 118, 42];
const SLIME_EYE: Rgb = [14, 28, 12];
const SLIME_MOUTH: Rgb = [20, 40, 18];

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

/// The slime's body: green jelly, dark along its edges and denser toward
/// the ground, with near-black eyes and mouth standing out of its face.
fn slime_texel(at: &At) -> Option<Rgba> {
    if at.bone == 1 {
        return Some(speckle(if at.cube == 2 { SLIME_MOUTH } else { SLIME_EYE }, at, 0.05));
    }
    let deep = if at.top() { 0.0 } else { at.row() as f32 / 6.0 * 0.4 };
    let c = if rim(at) == 0 { CORE_DARK } else { mix(CORE, CORE_DARK, deep) };
    let blob = hash(at.texel[0] / 2, at.texel[1] / 2, 0x511);
    Some(speckle(if rim(at) > 0 && blob > 0.7 { mix(c, JELLY, 0.6) } else { c }, at, 0.05))
}

/// The shell: a see-through skin, thicker along its edges, with a few
/// paler bubbles in it. Thin over the middle, where the face shows through:
/// blended in linear light, even a faint skin pales what is dark behind it.
fn slime_shell_texel(at: &At) -> Option<Rgba> {
    let bubble = hash(at.texel[0] / 2, at.texel[1] / 2, 0x5E1) > 0.84;
    let (c, alpha) = match rim(at) {
        0 => (JELLY_DARK, 180),
        1 => (JELLY, 112),
        _ if bubble => (JELLY_LIGHT, 84),
        _ => (JELLY, 60),
    };
    let [r, g, b, _] = speckle(c, at, 0.05);
    Some([r, g, b, alpha])
}

const LEMON: Rgb = [246, 248, 206];
const SULFUR: Rgb = [232, 226, 122];
const SULFUR_DEEP: Rgb = [206, 172, 108];
const SULFUR_JELLY: Rgb = [226, 232, 170];
const SULFUR_EYE: Rgb = [52, 44, 34];
const SULFUR_EMBER: Rgb = [146, 84, 58];

/// The sulfur cube's body: pale lemon crystal on top, running down its
/// sides in uneven drips into yellow and then ochre.
fn sulfur_texel(at: &At) -> Option<Rgba> {
    let n = at.size.x;
    let blob = hash(at.texel[0] / 2, at.texel[1] / 2, 0x50F);
    let c = if at.top() {
        if blob > 0.62 { mix(LEMON, SULFUR, 0.6) } else { LEMON }
    } else if at.bottom() {
        mix(SULFUR_DEEP, SULFUR, if rim(at) as f32 > n * 0.2 { 0.4 } else { 0.0 })
    } else {
        // Each column drips to its own depth.
        let around = if at.side() { at.depth() } else { at.col() };
        let drip = hash(at.texel[0] / 2, 7, 0x50E) * 0.24 + hash(around, 3, 0x50D) * 0.1;
        let down = (at.row() as f32 + 0.5) / n - drip;
        match down {
            d if d < 0.16 => LEMON,
            d if d < 0.36 => mix(LEMON, SULFUR, 0.6),
            d if d < 0.56 => SULFUR,
            d if d < 0.7 => mix(SULFUR, SULFUR_DEEP, 0.5),
            _ => SULFUR_DEEP,
        }
    };
    Some(speckle(c, at, 0.04))
}

/// Its shell: cloudy jelly, thick along the edges and clear in the middle.
/// Its face is on it, so that it shows whatever the cube has swallowed: two
/// wide-set eyes over a small mouth.
fn sulfur_shell_texel(at: &At) -> Option<Rgba> {
    let n = at.size.x.round() as i32;
    if at.front() {
        let (row, inset) = (at.row(), at.inset());
        // Three texels square, two on a small cube.
        let (size, left, top) = if n > 12 { (3, 2, 9) } else { (2, 1, 5) };
        let (x, y) = (inset - left, row - top);
        if (0..size).contains(&x) && (0..size).contains(&y) {
            // The light catches the upper edge, above the nose.
            let ember = y == 0 && x > 0;
            return Some(speckle(if ember { SULFUR_EMBER } else { SULFUR_EYE }, at, 0.05));
        }
        let mouth = top + size + 1;
        if row == mouth && inset == n / 2 - 1 || n > 12 && row == mouth - 1 && inset == n / 2 - 2 {
            return Some(speckle(SULFUR_EYE, at, 0.05));
        }
    }
    // How far from the middle of the face: 0 there, 1 along its edges.
    let far = 1.0 - rim(at) as f32 / (n as f32 * 0.5 - 1.0);
    let grain = at.noise(0x5F0);
    let alpha = if rim(at) == 0 { 214.0 } else { 34.0 + 150.0 * far * far + (grain - 0.5) * 50.0 };
    let c = if grain > 0.93 { LEMON } else { SULFUR_JELLY };
    let [r, g, b, _] = speckle(c, at, 0.04);
    Some([r, g, b, alpha.clamp(28.0, 220.0) as u8])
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
                        // The sulfur cube's eyes and mouth are solid, on its shell.
                        let face = shell && face == Face::North && c.tex.unwrap().size[0] != 8.0 && a == 255;
                        assert_eq!(a < 255 || face, shell, "{} ({xx}, {yy}) alpha {a}", skins::java_path(t));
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
        let place = (Vec3::ZERO, Quat::IDENTITY, 2.0);
        sulfur_block(&m, &full, place, ([255, 255, 0, 0], 0), 1.0, &mut out);
        let t = out.placed_blocks()[0].transform;
        let (lo, hi) = (t.transform_point3(Vec3::ZERO), t.transform_point3(Vec3::ONE));
        assert!((hi.x - lo.x - 0.999).abs() < 1e-3, "a whole block: {lo} {hi}");
        assert!((hi.y + lo.y) / 2.0 > 0.5 && lo.y > 0.0, "inside the shell: {lo} {hi}");
    }

    /// `SulfurCubeInnerLayer`'s overlay: the block goes red with a hurt cube
    /// and white as its fuse flashes, all of it and nothing over it.
    #[test]
    fn a_sulfur_cube_s_block_flashes_with_it() {
        let mut m = Mob::new(MobKind::SulfurCube, DVec3::ZERO, 0.0);
        m.set_sulfur_size(2);
        let tnt = crate::inventory::Stack::new(crate::world::block::Block::TNT, 1);
        m.equipment.set(crate::entity::equipment::Slot::Body, Some(tnt));
        let seen = |m: &Mob| {
            let out = super::super::tests::mesh(m);
            let [block] = out.placed_blocks() else { panic!("one block") };
            (block.overlay, out.translucent().len())
        };
        let (calm, shell) = seen(&m);
        assert_eq!(calm, Overlay::None);
        m.hurt = crate::entity::mob::HURT_TIME;
        assert_eq!(seen(&m), (Overlay::Hurt, shell));
        for (fuse, overlay) in [(9, Overlay::Hurt), (10, Overlay::White(1.0)), (14, Overlay::White(1.0))] {
            m.sulfur_cube.as_mut().unwrap().fuse = fuse;
            assert_eq!(seen(&m), (overlay, shell), "{fuse}");
        }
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
