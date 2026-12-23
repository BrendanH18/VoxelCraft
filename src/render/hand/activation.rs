//! v1.14 Track 7: the item spinning up over the view when a totem of
//! undying (or another stack with `death_protection`) saves the player (`ScreenEffectRenderer
//! .renderItemActivationAnimation`): out of the depths to just before the
//! eye and back, two and a half turns each way, at full brightness.

use std::f32::consts::PI;

use glam::{Mat4, Vec3};

use super::{SpriteMasks, extrude, rot_x, rot_y, rot_z, translate};
use crate::render::block_model::{BlockVertex, GLINT};
use voxelcraft::content::{item_display, item_models};
use voxelcraft::inventory::Stack;
use voxelcraft::resource_pack::models::{DisplayContext, Holder, Kind, View, enter, item_kind};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Activation {
    pub stack: Stack,
    /// 0 as it starts, 1 forty ticks later.
    pub progress: f32,
    /// Where it swings out to, -1 to 1 across and up.
    pub off: [f32; 2],
}

/// The item's pose in the view frame, for a view `aspect` times as wide as
/// it is high.
fn pose(a: &Activation, aspect: f32) -> Mat4 {
    let s = a.progress;
    let smooth = 10.25 * s.powi(5) - 24.95 * s.powi(4) + 25.5 * s.powi(3) - 13.8 * s.powi(2) + 4.0 * s;
    let turn = smooth * PI;
    let out = (turn * 2.0).sin().abs();
    translate(a.off[0] * 0.3 * aspect * out, a.off[1] * 0.3 * out, -10.0 + 9.0 * turn.sin())
        * Mat4::from_scale(Vec3::splat(0.8))
        * rot_y(900.0 * turn.sin().abs())
        * rot_x(6.0 * (s * 8.0).cos())
        * rot_z(6.0 * (s * 8.0).cos())
}

/// Its triangles; `to_world` takes the view frame to the frame's own.
pub(super) fn build(a: &Activation, to_world: Mat4, aspect: f32, masks: &mut SpriteMasks) -> Vec<BlockVertex> {
    let mut out = Vec::new();
    let _view = enter(View::new(DisplayContext::Fixed, Holder::Player));
    let glint = if a.stack.has_foil() { GLINT } else { 0 };
    let mut quad = |m: Mat4, corners: [Vec3; 4], uv: [[f32; 2]; 4], layer: u16, tint: [u8; 4]| {
        let corners = corners.map(|c| m.transform_point3(c));
        let n = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
        // `Lighting.Entry.ITEMS_3D`; a slot's pose flips y, this one doesn't.
        let shade = item_display::gui_shade(Vec3::new(n.x, -n.y, n.z), false);
        for i in [0, 1, 2, 2, 3, 0] {
            out.push(BlockVertex {
                pos: to_world.transform_point3(corners[i]).to_array(),
                uv: uv[i],
                layer: u32::from(layer) | glint,
                light: [1.0, shade, 1.0],
                tint,
            });
        }
    };
    let pose = pose(a, aspect);
    let solid = a.stack.item.block().filter(|b| !b.flat_icon() && item_kind(&a.stack) == Kind::Own);
    if let Some(mesh) = item_models::mesh(&a.stack).or_else(|| item_models::in_hand_mesh(&a.stack)) {
        let m = pose * item_models::Context::Fixed.matrix(&mesh.display);
        for q in &mesh.quads {
            quad(m, q.corners, q.uv, q.layer, q.tint.unwrap_or([255; 4]));
        }
    } else if let Some(block) = solid {
        let m = pose * item_display::Context::Fixed.matrix(&item_display::drawn(&a.stack));
        for q in crate::render::ui::block_item_quads(block) {
            quad(m, q.corners, q.uv, q.layer, [255; 4]);
        }
    } else if let Some(layer) = crate::item::stack_flat_layer(&a.stack) {
        let t = item_display::drawn(&a.stack).transform(item_display::Context::Fixed);
        let m = pose * t.matrix() * translate(-0.5, -0.5, -0.5 / 16.0);
        let tint = match item_kind(&a.stack) {
            Kind::Own => [255; 4],
            _ => voxelcraft::inventory::components::dye_tint_bytes(a.stack),
        };
        extrude(masks.get(layer), |c, uv| quad(m, c, uv, layer, tint));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;

    fn at(progress: f32) -> Activation {
        Activation { stack: Stack::new(Item::TOTEM_OF_UNDYING, 1), progress, off: [1.0, -0.5] }
    }

    /// Java's own numbers: ten blocks off at both ends, one block off at
    /// the middle of the curve, and 0.3 of the offset at the widest.
    #[test]
    fn the_totem_comes_up_to_the_eye_and_goes_again() {
        let depth = |p: f32| pose(&at(p), 1.5).transform_point3(Vec3::ZERO);
        assert!(depth(0.0).abs_diff_eq(Vec3::new(0.0, 0.0, -10.0), 1e-4));
        assert!(depth(1.0).abs_diff_eq(Vec3::new(0.0, 0.0, -10.0), 1e-3), "{}", depth(1.0));
        let path: Vec<Vec3> = (0..=400).map(|i| depth(i as f32 / 400.0)).collect();
        let nearest = path.iter().map(|p| p.z).fold(f32::MIN, f32::max);
        assert!((nearest + 1.0).abs() < 1e-3, "{nearest}");
        let widest = path.iter().map(|p| p.x).fold(0.0, f32::max);
        assert!((widest - 0.3 * 1.5).abs() < 1e-3, "{widest}");
        let lowest = path.iter().map(|p| p.y).fold(0.0, f32::min);
        assert!((lowest + 0.15).abs() < 1e-3, "{lowest}");
    }

    #[test]
    fn it_is_drawn_at_full_brightness_whatever_the_hands_do() {
        let hand = crate::render::hand::Hand { invisible: true, activation: Some(at(0.5)), ..Default::default() };
        let fov = 70f32.to_radians();
        let drawn = crate::render::hand::hands(&hand, Vec3::X, fov, 1.5, Mat4::IDENTITY, &mut SpriteMasks::default());
        let [main, off, totem] = &drawn;
        assert!(main.0.is_empty() && off.0.is_empty(), "no hands");
        assert!(!totem.0.is_empty() && totem.0.iter().all(|v| v.light[0] == 1.0 && v.light[2] == 1.0));
        // Straight ahead of a view along +x.
        assert!(totem.0.iter().all(|v| v.pos[0] > 0.2), "in front of the eye");
    }

    /// Any stack may have a `death_protection` of its own: a block spins up
    /// as its model, a stick as its sprite.
    #[test]
    fn a_block_that_saved_the_player_spins_up_whole() {
        let give = |name: &str| voxelcraft::agent::item_argument::parse(name).unwrap();
        let drawn = |name: &str| {
            let stack = give(name);
            let a = Activation { stack, progress: 0.5, off: [0.0; 2] };
            build(&a, Mat4::IDENTITY, 1.5, &mut SpriteMasks::default())
        };
        for name in ["stone", "oak_fence"] {
            let block = give(name).item.block().unwrap();
            let model = crate::render::ui::block_item_quads(block);
            let layers = |all: &mut dyn Iterator<Item = u32>| all.collect::<std::collections::BTreeSet<_>>();
            let drawn = drawn(name);
            assert_eq!(drawn.len(), model.len() * 6, "{name}");
            let shown = layers(&mut drawn.iter().map(|v| v.layer));
            assert_eq!(shown, layers(&mut model.iter().map(|q| u32::from(q.layer))), "{name}");
        }
        for name in ["stick", "torch", "totem_of_undying", "grass_block", "white_bed"] {
            assert!(!drawn(name).is_empty(), "{name}");
        }
    }
}
