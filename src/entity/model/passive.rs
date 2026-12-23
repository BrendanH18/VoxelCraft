//! The mooshroom's mushrooms. v1.14: Java 26.4.1's `MushroomCowMushroomLayer`
//! draws three of its variant's mushrooms as blocks, two on the back and one
//! on the head, on a grown one alone.
use glam::Mat4;

use super::*;
use crate::world::block::Block;

/// The mushroom's stem and cap in the block's pixels, for the outline of a
/// glowing mooshroom: the blocks themselves are drawn by the item model
/// pass, which no outline sees.
const OUTLINE: [Cuboid; 2] =
    [cube([7.3, 0.0, 7.3], [8.7, 3.0, 8.7], [255; 3], 0), cube([5.9, 3.0, 5.9], [10.1, 6.0, 10.1], [255; 3], 0)];

/// Where the three stand, in the frames Java draws them from: `root` is its
/// model's, `head` the head's after `translateAndRotate`.
fn places(root: Mat4, head: Mat4) -> [Mat4; 3] {
    let turn = |degrees: f32| Mat4::from_rotation_y(degrees.to_radians());
    let to = |x, y, z| Mat4::from_translation(Vec3::new(x, y, z));
    // `scale(-1, -1, 1)`, `translate(-0.5, -0.5, -0.5)`.
    let block = Mat4::from_rotation_z(PI) * to(-0.5, -0.5, -0.5);
    let back = root * to(0.2, -0.35, 0.5);
    [
        back * turn(-48.0) * block,
        back * turn(42.0) * to(0.1, 0.0, -0.6) * turn(-48.0) * block,
        head * to(0.0, -0.7, -0.2) * turn(-78.0) * block,
    ]
}

/// Draws them on `m`, whose head is `head`. `place` is the model's origin,
/// turn and scale; `hidden` is whether the body is invisible, which hides
/// them too, and the outline's colour when it glows.
pub(super) fn mushrooms(
    m: &Mob,
    head: &Part,
    (origin, body, scale): (Vec3, Quat, f32),
    light: ([u8; 4], u8),
    hidden: (bool, Option<Rgb>),
    out: &mut EntityMesh,
) {
    if m.is_baby() {
        return;
    }
    let brown = m.mooshroom.as_ref().is_some_and(|s| s.brown);
    let block = if brown { Block::BROWN_MUSHROOM } else { Block::RED_MUSHROOM };
    let at = |part: &Part| mob_skins::java_frame(part, origin, body, scale);
    // The root part stands 1.501 blocks up (`LivingEntityRenderer`).
    let root = Part { pivot: Vec3::Y * 1.501 * 16.0, rot: Quat::IDENTITY, ..*head };
    for transform in places(at(&root), at(head)) {
        if !hidden.0 {
            mob_skins::push_block(block, transform, light, out);
        }
        if let Some(rgb) = hidden.1 {
            let mark = out.glow_start().in_color(rgb);
            let corner = |v: Vec3| transform.transform_point3(v / 16.0);
            for c in &OUTLINE {
                push_cuboid(out, c, &corner, body, light, (FIRE, 0.0), 0.0);
            }
            out.glow_only(mark);
        }
    }
}
