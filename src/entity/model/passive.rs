//! v1.14 Track 19: `MushroomCowMushroomLayer`: the three mushrooms on a
//! grown mooshroom, each the block itself, a resource pack's model of it
//! included.
use glam::Mat4;

use super::*;
use crate::world::block::Block;

/// Where the layer stands the block (its own space, 0..1): two on the back
/// in the model's root frame, one on the head's.
fn places(root: Mat4, head: Mat4) -> [Mat4; 3] {
    let turn = |degrees: f32| Mat4::from_rotation_y(degrees.to_radians());
    let upright = Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0)) * Mat4::from_translation(Vec3::splat(-0.5));
    let back = root * Mat4::from_translation(Vec3::new(0.2, -0.35, 0.5));
    [
        back * turn(-48.0) * upright,
        back * turn(42.0) * Mat4::from_translation(Vec3::new(0.1, 0.0, -0.6)) * turn(-48.0) * upright,
        head * Mat4::from_translation(Vec3::new(0.0, -0.7, -0.2)) * turn(-78.0) * upright,
    ]
}

/// `outline` is the colour a glowing one is outlined in; an invisible one's
/// mushrooms show in its outline alone.
pub(super) fn mushrooms(
    m: &Mob,
    posed: &Parts,
    (origin, body, scale): (Vec3, Quat, f32),
    (light, torch): ([u8; 4], u8),
    (invisible, outline): (bool, Option<Rgb>),
    out: &mut EntityMesh,
) {
    if m.kind != MobKind::Mooshroom || m.is_baby() || (invisible && outline.is_none()) {
        return;
    }
    let brown = m.mooshroom.as_ref().is_some_and(|s| s.brown);
    let block = if brown { Block::BROWN_MUSHROOM } else { Block::RED_MUSHROOM };
    let head = mob_skins::java_frame(&posed[mob_skins::pasture::HEAD], origin, body, scale);
    for transform in places(java_root(origin, body, scale), head) {
        if !invisible {
            out.push_block(PlacedBlock {
                block,
                transform,
                sky_light: f32::from(light[0]) / 255.0,
                block_light: f32::from(torch) / 255.0,
                overlay: if light[2] > 0 { Overlay::Hurt } else { Overlay::None },
            });
        }
        if let Some(rgb) = outline {
            let mark = out.glow_start().in_color(rgb);
            cross(block, transform, out);
            out.glow_only(mark);
        }
    }
}

/// The block's two crossed planes, for the outline: the renderer's block
/// models have none.
fn cross(block: Block, at: Mat4, out: &mut EntityMesh) {
    let [lo, hi] = block.info().tex[0].to_le_bytes();
    // `block/cross`: from corner to corner, 0.8 to 15.2.
    const NEAR: f32 = 0.05;
    const FAR: f32 = 0.95;
    for (z0, z1) in [(NEAR, FAR), (FAR, NEAR)] {
        for (u, v) in corner_order(true) {
            let p = Vec3::new(NEAR + (FAR - NEAR) * u, v, z0 + (z1 - z0) * u);
            out.push(EntityVertex {
                pos: at.transform_point3(p).to_array(),
                uv: [u, 1.0 - v],
                color: [255; 4],
                light: [255, 255, 0, 0],
                torch: [0, 2, lo, hi],
            });
        }
    }
}
