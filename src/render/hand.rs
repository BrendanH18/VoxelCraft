//! The first-person hand: the bare arm, a held block turned 45 degrees, or
//! a held item as an extruded sprite, placed with Minecraft's first-person
//! transforms and swing, equip and walking-bob animations.
//!
//! Vertices are built in Minecraft's view frame (x right, y up, -z ahead,
//! in blocks), squeezed sideways so the hand always looks as if drawn with
//! a 70 degree field of view, then turned to the camera. The block-model
//! pass draws them with depth pulled close to the eye, so the hand never
//! sinks into walls.

use std::f32::consts::PI;

use glam::{EulerRot, Mat4, Quat, Vec3};
use rustc_hash::FxHashMap;

use super::block_model::BlockVertex;
use crate::item::Item;
use crate::world::block::tex;

/// Everything about the hand this frame.
#[derive(Clone, Debug, Default)]
pub struct Hand {
    /// What's held (`None`: the bare arm).
    pub item: Option<Item>,
    /// Optional component-aware block model (statue pose).
    pub block: Option<crate::world::block::Block>,
    /// Swing progress, 0..1 (0 when not swinging).
    pub swing: f32,
    /// 0 when raised, 1 when lowered out of view (switching items).
    pub equip: f32,
    /// Eating: 0..1 while chewing, moving the food to the mouth.
    pub eating: f32,
    pub sky_light: f32,
    pub block_light: f32,
    /// Compass or clock frame, or a drawn bow's or crossbow's pulling
    /// sprite (v1.1 Track 7). Absent for every other item.
    pub icon: Option<u16>,
    pub tint: Option<[u8; 4]>,
    pub map: Option<Box<crate::world::maps::MapData>>,
    pub off_map: Option<Box<crate::world::maps::MapData>>,
    pub map_small: bool,
    /// Invisibility hides the bare arm, as Java's `renderHandsWithItems`
    /// does; a held item still draws.
    pub invisible: bool,
    /// v1.0 gap track 6b: the held stack has the enchantment glint.
    pub glint: bool,
    /// v1.0 gap track 6b: the held stack draws blended (stained glass).
    pub translucent: bool,
    /// v1.0 gap track 6b: the held stack, when it is drawn with a 3D item
    /// mesh (`content::item_models`: beds, banners, the shield, two plants).
    pub mesh: Option<voxelcraft::inventory::Stack>,
    /// v1.0 gap track 6d: the held stack (its display transforms).
    pub stack: Option<voxelcraft::inventory::Stack>,
    /// v1.0 gap track 6e: ticks a held trident has been charged
    /// (`ItemUseAnimation.TRIDENT`), drawn thrown back.
    pub trident_charge: Option<f32>,
    /// v1.0 second gap round R5: ticks a held bow or crossbow has been drawn
    /// (`ItemUseAnimation.BOW`, the crossbow's loading pose), and a
    /// crossbow's charge time in ticks.
    pub draw_ticks: Option<f32>,
    pub charge_ticks: f32,
    /// v1.0 final track F1: the off-hand's item, drawn mirrored on the left
    /// (`ItemInHandRenderer.renderArmWithItem` for `HumanoidArm.LEFT`);
    /// its own `item`, `stack`, `mesh`, `glint` and `equip` apply.
    pub off: Option<Box<Hand>>,
    /// v1.0 R17c: Main Hand is Left (`Player.getMainArm`): the main hand is
    /// drawn on the left (mirrored) and the off-hand on the right, as
    /// `renderHandsWithItems` picks each hand's `HumanoidArm`.
    pub left_handed: bool,
    /// v1.2 Track 7 (GEN-06): Skin Customization hides the right and left
    /// sleeves (`showRightSleeve`, `showLeftSleeve`).
    pub hide_sleeves: [bool; 2],
    /// v1.5 Track 6 (DEF-04): the player's custom skin (`None`: the
    /// default), which the renderer writes into the skin's tiles for this
    /// view, and whether its arms are slim.
    pub skin: Option<voxelcraft::entity::player_skin::SkinImage>,
    pub slim: bool,
}

/// Minecraft draws the hand with this field of view, whatever the setting.
const HAND_FOV: f32 = 70.0 * PI / 180.0;
/// Views narrower than this (side-by-side split-screen) pull the hand in
/// so it stays on screen; wider ones use Minecraft's placement unchanged.
const WIDE_ASPECT: f32 = 16.0 / 9.0;
/// The skin box of the right arm, in 1/16 block, and its pivot.
const ARM_MIN: Vec3 = Vec3::new(-3.0, -2.0, -2.0);
const ARM_MAX: Vec3 = Vec3::new(1.0, 10.0, 2.0);
const ARM_PIVOT: Vec3 = Vec3::new(-5.0, 2.0, 0.0);

/// The side faces of a flat icon, as Java's `ItemModelGenerator`
/// collects them (`getSideFaces`): for each direction (left, right, up,
/// down), the texels with a face on that side, a row of bits per `y`.
/// v1.8 Track 4: a sprite is `n` texels a side (16, or 32 for a resource
/// pack's high-resolution art), and an animated sprite's faces are every
/// frame's.
#[derive(Clone)]
pub(super) struct SpriteMask {
    n: usize,
    faces: [[u32; 32]; 4],
    pub(super) coverage: crate::mesh::material::Coverage,
}

impl SpriteMask {
    /// No faces yet, for a sprite `n` texels a side (at most 32).
    pub(super) fn new(n: usize) -> Self {
        SpriteMask { n: n.min(32), faces: [[0; 32]; 4], coverage: Default::default() }
    }

    /// Adds the side faces of a frame whose texel `(x, y)` is solid where
    /// `solid` says (never outside the sprite): one on each side of a
    /// solid texel that meets a clear one.
    pub(super) fn add(&mut self, solid: impl Fn(i32, i32) -> bool) {
        let n = self.n as i32;
        let solid = |x: i32, y: i32| (0..n).contains(&x) && (0..n).contains(&y) && solid(x, y);
        for y in 0..n {
            for x in 0..n {
                if !solid(x, y) {
                    continue;
                }
                for (face, (dx, dy)) in [(-1, 0), (1, 0), (0, -1), (0, 1)].into_iter().enumerate() {
                    if !solid(x + dx, y + dy) {
                        self.faces[face][y as usize] |= 1 << x;
                    }
                }
            }
        }
    }
}

/// Each flat icon's side faces, by texture layer, cached as icons come
/// into the hand: the game's own art's, or (v1.8 Track 4) a resource
/// pack's for the layers it replaces.
#[derive(Default)]
pub(super) struct SpriteMasks {
    own: FxHashMap<u16, SpriteMask>,
    pack: FxHashMap<u16, SpriteMask>,
}

impl SpriteMasks {
    pub(super) fn blends(&self, layer: u16, fallback: bool) -> bool {
        self.pack.get(&layer).map_or(fallback, |s| s.coverage == crate::mesh::material::Coverage::Blend)
    }

    pub(super) fn get(&mut self, layer: u16) -> &SpriteMask {
        if let Some(mask) = self.pack.get(&layer) {
            return mask;
        }
        self.own.entry(layer).or_insert_with(|| {
            let mut mask = SpriteMask::new(16);
            mask.add(|x, y| super::textures::texel(layer, x as usize, y as usize)[3] >= 128);
            mask
        })
    }

    /// v1.8 Track 4: the resource packs' sprites from now on.
    pub(super) fn set_pack(&mut self, pack: FxHashMap<u16, SpriteMask>) {
        self.pack = pack;
    }
}

fn deg(d: f32) -> f32 {
    d * PI / 180.0
}

fn rot_x(d: f32) -> Mat4 {
    Mat4::from_rotation_x(deg(d))
}

fn rot_y(d: f32) -> Mat4 {
    Mat4::from_rotation_y(deg(d))
}

fn rot_z(d: f32) -> Mat4 {
    Mat4::from_rotation_z(deg(d))
}

fn translate(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

/// v1.0 second gap round R7c: Java's `calculateMapTilt` for pitch `x_rot`
/// (degrees, down positive): 1 looking level or up (the map lowered and
/// laid back), easing to 0 at 49.5 degrees down (raised upright into
/// view).
fn map_tilt(x_rot: f32) -> f32 {
    let tilt = (1.0 - x_rot / 45.0 + 0.1).clamp(0.0, 1.0);
    -(tilt * PI).cos() * 0.5 + 0.5
}

/// v1.0 second gap round R7c: Java's `renderPlayerArm` up to the arm part
/// (`invert` 1 for the right arm, -1 for the left), swung by `attack`
/// and lowered by `equip`.
fn player_arm(attack: f32, equip: f32, invert: f32) -> Mat4 {
    let root = attack.sqrt();
    translate(
        invert * (-0.3 * (root * PI).sin() + 0.64),
        0.4 * (root * 2.0 * PI).sin() - 0.6 - equip * 0.6,
        -0.4 * (attack * PI).sin() - 0.72,
    ) * rot_y(invert * 45.0)
        * rot_y(invert * (root * PI).sin() * 70.0)
        * rot_z(invert * (attack * attack * PI).sin() * -20.0)
        * translate(-invert, 3.6, 3.5)
        * rot_z(invert * 120.0)
        * rot_x(200.0)
        * rot_y(invert * -135.0)
        * translate(invert * 5.6, 0.0, 0.0)
}

/// The player model's right or left arm: its pivot (`PlayerModel`'s
/// `right_arm` at (-5, 2, 0), `left_arm` at (5, 2, 0)) and its box, in
/// blocks. v1.5 Track 6 (DEF-04): a `slim` arm (`PlayerModel.createMesh`
/// with `slim`) is 3 pixels wide (the right one from x -2, the left one to
/// x 2) on the same pivot (Java 26.3's `PartPose.offset(∓5, 2, 0)`).
fn arm_box(left: bool, slim: bool) -> (Mat4, Vec3, Vec3) {
    let (min, pivot) = if slim { (Vec3::new(-2.0, ARM_MIN.y, ARM_MIN.z), ARM_PIVOT) } else { (ARM_MIN, ARM_PIVOT) };
    if left {
        let pivot = Vec3::new(-pivot.x, pivot.y, pivot.z);
        let (lo, hi) = (Vec3::new(-ARM_MAX.x, min.y, min.z), Vec3::new(-min.x, ARM_MAX.y, ARM_MAX.z));
        (translate(pivot.x / 16.0, pivot.y / 16.0, pivot.z / 16.0), lo / 16.0, hi / 16.0)
    } else {
        (translate(pivot.x / 16.0, pivot.y / 16.0, pivot.z / 16.0), min / 16.0, ARM_MAX / 16.0)
    }
}

/// Shading for a face whose normal points along `n` in the view frame:
/// lit from above like terrain faces.
fn shade(n: Vec3) -> f32 {
    let n = n.normalize_or_zero();
    0.8 * n.x * n.x + 0.68 * n.z * n.z + if n.y > 0.0 { 1.0 } else { 0.55 } * n.y * n.y
}

struct Builder<'a> {
    out: &'a mut Vec<BlockVertex>,
    /// View frame -> camera-relative world.
    to_world: Mat4,
    light: (f32, f32),
    tint: [u8; 4],
    /// The off-hand's pass: the view frame mirrored across x (Java's
    /// `side = -1`). The item's display transform is mirrored too
    /// (`ItemTransform.apply` with `leftHand`), so the item itself isn't
    /// and the winding stands.
    mirror: bool,
    /// v1.5 Track 6 (DEF-04): the arms are slim.
    slim: bool,
}

impl Builder<'_> {
    /// One quad; `corners` in the view frame, counter-clockwise from outside.
    fn quad(&mut self, corners: [Vec3; 4], uv: [[f32; 2]; 4], layer: u16) {
        let corners = if self.mirror { corners.map(|c| Vec3::new(-c.x, c.y, c.z)) } else { corners };
        let n = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
        let s = shade(n);
        for i in [0, 1, 2, 2, 3, 0] {
            self.out.push(BlockVertex {
                pos: self.to_world.transform_point3(corners[i]).to_array(),
                uv: uv[i],
                layer: layer as u32,
                light: [self.light.0, s, self.light.1],
                tint: self.tint,
            });
        }
    }

    /// v1.2 Track 7 (GEN-06): a box of the skin, as Java's `ModelPart.Cube`
    /// builds it: from `lo` to `hi` (blocks, in the model's frame) grown by
    /// `grow` pixels each way, its UV net from (`u`, `v`) on the 64 × 64
    /// skin (the box's own size in pixels), each face through its tile of
    /// [`voxelcraft::entity::player_model::SKIN_TILES`]. Faces turn
    /// outward whichever way Java winds them.
    fn skin_box(&mut self, m: Mat4, lo: Vec3, hi: Vec3, (u, v): (f32, f32), grow: f32) {
        let [w, h, d] = ((hi - lo) * 16.0).to_array();
        let (lo, hi) = (lo - Vec3::splat(grow / 16.0), hi + Vec3::splat(grow / 16.0));
        let corner = |x: bool, y: bool, z: bool| {
            Vec3::new(if x { hi.x } else { lo.x }, if y { hi.y } else { lo.y }, if z { hi.z } else { lo.z })
        };
        // `t*` at min z, `l*` at max z; 0 (min x, min y), 1 (max x, min y),
        // 2 (max x, max y), 3 (min x, max y).
        let t = [
            corner(false, false, false),
            corner(true, false, false),
            corner(true, true, false),
            corner(false, true, false),
        ];
        let l = [
            corner(false, false, true),
            corner(true, false, true),
            corner(true, true, true),
            corner(false, true, true),
        ];
        let (u0, u1, u2, u22, u3, u4) = (u, u + d, u + d + w, u + d + w + w, u + d + w + d, u + d + w + d + w);
        let (v0, v1, v2) = (v, v + d, v + d + h);
        // Java's polygons (vertices; u0, v0, u1, v1; outward normal).
        let faces = [
            ([l[1], l[0], t[0], t[1]], [u1, v0, u2, v1], Vec3::NEG_Y),
            ([t[2], t[3], l[3], l[2]], [u2, v1, u22, v0], Vec3::Y),
            ([t[0], l[0], l[3], t[3]], [u0, v1, u1, v2], Vec3::NEG_X),
            ([t[1], t[0], t[3], t[2]], [u1, v1, u2, v2], Vec3::NEG_Z),
            ([l[1], t[1], t[2], l[2]], [u2, v1, u3, v2], Vec3::X),
            ([l[0], l[1], l[2], l[3]], [u3, v1, u4, v2], Vec3::Z),
        ];
        for (corners, [a0, b0, a1, b1], out) in faces {
            // v1.5 Track 6 (DEF-04): a slim arm's 14-pixel net puts two
            // faces across a tile's edge (u 48): each is drawn as two
            // quads, cut there, one in each tile.
            let cut = ((a0.min(a1) / 16.0).floor() + 1.0) * 16.0;
            let at = |p: Vec3, q: Vec3| p + (q - p) * ((cut - a1) / (a0 - a1));
            let (p01, p32) = (at(corners[0], corners[1]), at(corners[3], corners[2]));
            let pieces = if cut < a0.max(a1) {
                [
                    Some(([corners[0], p01, p32, corners[3]], [cut, b0, a1, b1])),
                    Some(([p01, corners[1], corners[2], p32], [a0, b0, cut, b1])),
                ]
            } else {
                [Some((corners, [a0, b0, a1, b1])), None]
            };
            for (corners, [a0, b0, a1, b1]) in pieces.into_iter().flatten() {
                self.skin_face(m, corners, [a0, b0, a1, b1], out);
            }
        }
    }

    /// One face of [`Self::skin_box`] lying in one tile.
    fn skin_face(&mut self, m: Mat4, corners: [Vec3; 4], [a0, b0, a1, b1]: [f32; 4], out: Vec3) {
        {
            // `Polygon`: (u1, v0), (u0, v0), (u0, v1), (u1, v1).
            let uv = [[a1, b0], [a0, b0], [a0, b1], [a1, b1]];
            let (tx, ty) = ((a0.min(a1) / 16.0).floor(), (b0.min(b1) / 16.0).floor());
            let layer = voxelcraft::entity::player_model::SKIN_TILES + (ty as u16).min(3) * 4 + (tx as u16).min(3);
            let uv = uv.map(|[a, b]| [(a - tx * 16.0) / 16.0, (b - ty * 16.0) / 16.0]);
            let n = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
            let (corners, uv) = if n.dot(out) < 0.0 {
                ([corners[3], corners[2], corners[1], corners[0]], [uv[3], uv[2], uv[1], uv[0]])
            } else {
                (corners, uv)
            };
            self.quad(corners.map(|p| m.transform_point3(p)), uv, layer);
        }
    }

    /// v1.2 Track 7 (GEN-06): an arm as `AvatarRenderer.renderHand` draws
    /// it: the arm's box and, unless Skin Customization hides it, its
    /// sleeve (the skin's outer layer, grown a quarter pixel), each with the
    /// player's skin (`PlayerModel`: the right arm's net at (40, 16) and
    /// its sleeve's at (40, 32), the left's at (32, 48) and (48, 48)).
    fn arm(&mut self, m: Mat4, left: bool, sleeve: bool) {
        let (pivot, lo, hi) = arm_box(left, self.slim);
        let (arm, sleeve_uv) = if left { ((32.0, 48.0), (48.0, 48.0)) } else { ((40.0, 16.0), (40.0, 32.0)) };
        self.skin_box(m * pivot, lo, hi, arm, 0.0);
        if sleeve {
            self.skin_box(m * pivot, lo, hi, sleeve_uv, 0.25);
        }
    }

    /// A flat icon extruded 1/16 deep (see [`extrude`]).
    fn sprite(&mut self, m: Mat4, layer: u16, mask: &SpriteMask) {
        extrude(mask, |c, uv| self.quad(c.map(|p| m.transform_point3(p)), uv, layer));
    }
}

/// A flat icon extruded as Java's `ItemModelGenerator` extrudes it: front
/// and back faces over the whole sprite, plus a strip along every texel
/// edge between solid and clear. Corners are in the model's unit square
/// (x right, y up) and 1/16 deep (z from 0 to 1/16), counter-clockwise from
/// outside, with their UVs.
pub(super) fn extrude(mask: &SpriteMask, mut quad: impl FnMut([Vec3; 4], [[f32; 2]; 4])) {
    let n = mask.n;
    let s = n as f32;
    let p = |x: f32, y: f32, z: f32| Vec3::new(x / s, 1.0 - y / s, z / 16.0);
    let full = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    quad([p(0., s, 1.), p(s, s, 1.), p(s, 0., 1.), p(0., 0., 1.)], full);
    let back = [[1.0, 1.0], [0.0, 1.0], [0.0, 0.0], [1.0, 0.0]];
    quad([p(s, s, 0.), p(0., s, 0.), p(0., 0., 0.), p(s, 0., 0.)], back);
    for y in 0..n {
        let rows = mask.faces.map(|f| f[y]);
        if rows == [0; 4] {
            continue;
        }
        for x in 0..n {
            let face = |side: usize| rows[side] >> x & 1 == 1;
            let uv = [[(x as f32 + 0.5) / s, (y as f32 + 0.5) / s]; 4];
            let (fx, fy) = (x as f32, y as f32);
            if face(0) {
                quad([p(fx, fy, 0.), p(fx, fy + 1., 0.), p(fx, fy + 1., 1.), p(fx, fy, 1.)], uv);
            }
            if face(1) {
                let x1 = fx + 1.0;
                quad([p(x1, fy, 1.), p(x1, fy + 1., 1.), p(x1, fy + 1., 0.), p(x1, fy, 0.)], uv);
            }
            if face(2) {
                quad([p(fx, fy, 1.), p(fx + 1., fy, 1.), p(fx + 1., fy, 0.), p(fx, fy, 0.)], uv);
            }
            if face(3) {
                let y1 = fy + 1.0;
                quad([p(fx, y1, 0.), p(fx + 1., y1, 0.), p(fx + 1., y1, 1.), p(fx, y1, 1.)], uv);
            }
        }
    }
}

/// Camera-relative triangles with their own stack's blend policy. Keep the
/// map exception here so the caller cannot accidentally draw a third hand.
pub(super) fn hands(
    hand: &Hand,
    forward: Vec3,
    fov_y: f32,
    aspect: f32,
    view_effect: Mat4,
    masks: &mut SpriteMasks,
) -> [(Vec<BlockVertex>, bool); 2] {
    let left = hand.left_handed;
    let main = build(hand, forward, fov_y, aspect, view_effect, masks, left, true);
    let mut other = (Vec::new(), false);
    // v1.0 final track F1: the off-hand item, unless a two-handed or
    // off-hand map already took that side.
    if let Some(off) = hand.off.as_deref().filter(|o| o.item.is_some() && hand.off_map.is_none()) {
        let off = Hand { invisible: true, map: None, off_map: None, off: None, ..off.clone() };
        other = (build(&off, forward, fov_y, aspect, view_effect, masks, !left, false), off.translucent);
    }
    [(main, hand.translucent), other]
}

#[cfg(test)]
fn vertices(
    hand: &Hand,
    forward: Vec3,
    fov_y: f32,
    aspect: f32,
    view_effect: Mat4,
    masks: &mut SpriteMasks,
) -> Vec<BlockVertex> {
    hands(hand, forward, fov_y, aspect, view_effect, masks).into_iter().flat_map(|(v, _)| v).collect()
}

/// One hand's triangles: `mirror` draws it on the left (Java's `side = -1`),
/// `main` says it is the main hand.
#[allow(clippy::too_many_arguments)]
fn build(
    hand: &Hand,
    forward: Vec3,
    fov_y: f32,
    aspect: f32,
    view_effect: Mat4,
    masks: &mut SpriteMasks,
    mirror: bool,
    main: bool,
) -> Vec<BlockVertex> {
    let mut out = Vec::new();
    // View frame -> camera-relative world, squeezed to the hand's FOV.
    let f = forward.normalize();
    let r = f.cross(Vec3::Y).normalize_or(Vec3::X);
    let u = r.cross(f);
    let k = (fov_y / 2.0).tan() / (HAND_FOV / 2.0).tan();
    let to_world = Mat4::from_cols(r.extend(0.0), u.extend(0.0), (-f).extend(0.0), Vec3::ZERO.extend(1.0))
        // The world projection already applies view_effect. Conjugate it
        // around the FOV correction so the hand sees the identical Java bob
        // in its own fixed 70-degree projection, exactly once.
        * view_effect.inverse()
        * Mat4::from_scale(Vec3::new(k, k, 1.0))
        * view_effect;
    let mut b = Builder {
        out: &mut out,
        to_world,
        light: (hand.sky_light, hand.block_light),
        tint: [255; 4],
        mirror,
        slim: hand.slim,
    };

    let s = hand.swing;
    let root = s.sqrt();
    // Narrow views slide the hand toward the centre without squashing it.
    let inward = 0.56 * (1.0 - (aspect / WIDE_ASPECT).clamp(0.0, 1.0));
    let bob = translate(-inward, 0.0, 0.0);

    // v1.0 second gap round R7c (GEN-06): Java's held maps
    // (`FirstPersonHandsAndItemsRenderer.renderTwoHandedMap` and
    // `renderOneHandedMap`): with the off hand empty, a map in the main hand
    // is held in both hands, tilting from the hands up into view as the
    // player looks down; otherwise each map is held in its own hand beside
    // that arm. `xRot` is the camera's pitch, down positive.
    let x_rot = (-f.y).clamp(-1.0, 1.0).asin().to_degrees();
    // v1.0 R17c: maps are drawn unmirrored, on the side of the hand that
    // holds them (`renderOneHandedMap`'s `flip`).
    b.mirror = false;
    for (map, small, left, main) in [(&hand.map, hand.map_small, mirror, true), (&hand.off_map, true, !mirror, false)] {
        let Some(map) = map else { continue };
        let inv = if left { -1.0 } else { 1.0 };
        // Only the main hand swings here.
        let attack = if main { s } else { 0.0 };
        let root = attack.sqrt();
        let m = if small {
            // Narrow views slide a one-handed map in from its side.
            let base = translate(-inv * inward, 0.0, 0.0) * translate(inv * 0.125, -0.125, 0.0);
            if !hand.invisible {
                // v1.2 Track 7 (GEN-06): with its skin and sleeve.
                let sleeve = !hand.hide_sleeves[usize::from(left)];
                b.arm(base * rot_z(inv * 10.0) * player_arm(attack, hand.equip, inv), left, sleeve);
            }
            let x_swing = (root * PI).sin();
            base * translate(inv * 0.51, -0.08 + hand.equip * -1.2, -0.75)
                * translate(
                    inv * -0.5 * x_swing,
                    0.4 * (root * 2.0 * PI).sin() - 0.3 * x_swing,
                    -0.3 * (attack * PI).sin(),
                )
                * rot_x(x_swing * -45.0)
                * rot_y(inv * x_swing * -30.0)
        } else {
            let tilt = map_tilt(x_rot);
            let base = translate(0.0, 0.1 * (attack * PI).sin(), -0.4 * (root * PI).sin())
                * translate(0.0, 0.04 + hand.equip * -1.2 + tilt * -0.5, -0.72)
                * rot_x(tilt * -85.0);
            if !hand.invisible {
                // `renderMapHand` for the right arm, then the left.
                for left in [false, true] {
                    let side = if left { -1.0 } else { 1.0 };
                    let arm = base
                        * rot_y(90.0)
                        * rot_y(92.0)
                        * rot_x(45.0)
                        * rot_z(side * -41.0)
                        * translate(side * 0.3, -1.1, 0.45);
                    // v1.2 Track 7 (GEN-06): with its skin and sleeve.
                    b.arm(arm, left, !hand.hide_sleeves[usize::from(left)]);
                }
            }
            base * rot_x((root * PI).sin() * 20.0) * Mat4::from_scale(Vec3::splat(2.0))
        };
        // `renderMap`: turned to face the player, 0.38 blocks across over
        // its 142-pixel background (`MAP_BACKGROUND`), the 128 × 128 image
        // on it.
        let m = m * Mat4::from_scale(Vec3::splat(0.38));
        let palette = |color: u8| [[((color % 16) as f32 + 0.5) / 16.0, ((color / 16) as f32 + 0.5) / 16.0]; 4];
        // Depths are given at the old unit scale (the layers stay apart).
        let point = |x: f32, y: f32, z: f32| m.transform_point3(Vec3::new(x / 128.0 - 0.5, 0.5 - y / 128.0, z * 2.6));
        let mut rect = |x: f32, y: f32, w: f32, h: f32, c: u8, depth: f32| {
            b.quad(
                [point(x, y + h, depth), point(x + w, y + h, depth), point(x + w, y, depth), point(x, y, depth)],
                palette(c),
                2955,
            )
        };
        rect(-7.0, -7.0, 142.0, 142.0, 0, 0.0);
        // Coalesce same-colour runs; the map costs one quad per run.
        for y in 0..128 {
            let mut x = 0;
            while x < 128 {
                let c = map.colors[y * 128 + x];
                let begin = x;
                x += 1;
                while x < 128 && map.colors[y * 128 + x] == c {
                    x += 1;
                }
                if c / 4 != 0 {
                    rect(begin as f32, y as f32, (x - begin) as f32, 1.0, c, 0.001);
                }
            }
        }
        for d in &map.decorations {
            let Some((x, y, rotation, outside)) = map.decoration_view(d) else { continue };
            if outside {
                let point = |x: f32, y: f32| point(x, y, 0.005);
                b.quad(
                    [
                        point(x - 1.0, y + 1.0),
                        point(x + 1.0, y + 1.0),
                        point(x + 1.0, y - 1.0),
                        point(x - 1.0, y - 1.0),
                    ],
                    palette(8 * 4 + 2),
                    2955,
                );
                continue;
            }
            if d.kind == "player" {
                // Java's player glyph points south at rotation zero; this original glyph points north.
                let angle = (((rotation + 8) & 15) as f32 * 22.5).to_radians();
                let center = point(x, y, 0.005);
                let p = |dx: f32, dy: f32| {
                    center
                        + m.transform_vector3(Vec3::new(
                            (dx * angle.cos() - dy * angle.sin()) / 128.0,
                            (-dx * angle.sin() - dy * angle.cos()) / 128.0,
                            0.0,
                        ))
                };
                b.quad([p(-2.0, 3.0), p(2.0, 3.0), p(0.0, -4.0), p(0.0, -4.0)], palette(8 * 4 + 2), 2955);
            } else if d.kind == "frame" {
                // Java's frame marker: an original green arrow, pointing the
                // way the frame faces (south at rotation zero).
                let angle = (rotation as f32 * 22.5).to_radians();
                let center = point(x, y, 0.005);
                let p = |dx: f32, dy: f32| {
                    center
                        + m.transform_vector3(Vec3::new(
                            (dx * angle.cos() - dy * angle.sin()) / 128.0,
                            (-dx * angle.sin() - dy * angle.cos()) / 128.0,
                            0.0,
                        ))
                };
                b.quad([p(-3.0, -3.0), p(0.0, -1.5), p(3.0, -3.0), p(0.0, 4.0)], palette(7 * 4 + 2), 2955);
            } else if let Some(colour) = crate::world::maps::banner_decoration_colour(&d.kind) {
                // R15c (AUT-04c): a banner's marker, upright: a dark frame
                // round a cloth in the banner's dye (original glyph).
                let cloth = crate::world::maps::dye_map_color(colour) * 4 + 2;
                for (x0, y0, x1, y1, c, depth) in
                    [(-3.5, -4.5, 3.5, 4.5, 29 * 4 + 2, 0.005), (-2.5, -2.5, 2.5, 3.5, cloth, 0.006)]
                {
                    b.quad(
                        [
                            point(x + x0, y + y1, depth),
                            point(x + x1, y + y1, depth),
                            point(x + x1, y + y0, depth),
                            point(x + x0, y + y0, depth),
                        ],
                        palette(c),
                        2955,
                    );
                }
            } else if d.kind.contains("treasure") || d.kind == "target_x" {
                for offset in -3..=3 {
                    let offset = offset as f32;
                    b.quad(
                        [
                            point(x + offset - 0.7, y + offset + 0.7, 0.005),
                            point(x + offset + 0.7, y + offset + 0.7, 0.005),
                            point(x + offset + 0.7, y + offset - 0.7, 0.005),
                            point(x + offset - 0.7, y + offset - 0.7, 0.005),
                        ],
                        palette(28 * 4 + 2),
                        2955,
                    );
                    b.quad(
                        [
                            point(x + offset - 0.7, y - offset + 0.7, 0.005),
                            point(x + offset + 0.7, y - offset + 0.7, 0.005),
                            point(x + offset + 0.7, y - offset - 0.7, 0.005),
                            point(x + offset - 0.7, y - offset - 0.7, 0.005),
                        ],
                        palette(28 * 4 + 2),
                        2955,
                    );
                }
            } else {
                let layer = if let Some(layer) = crate::world::explorer_maps::decoration_layer(&d.kind) {
                    layer
                } else if d.kind.contains("monument") {
                    2956
                } else if d.kind.contains("jungle") {
                    2957
                } else if d.kind.contains("swamp") {
                    2958
                } else {
                    2959
                };
                b.quad(
                    [
                        point(x - 5.0, y + 5.0, 0.005),
                        point(x + 5.0, y + 5.0, 0.005),
                        point(x + 5.0, y - 5.0, 0.005),
                        point(x - 5.0, y - 5.0, 0.005),
                    ],
                    [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
                    layer,
                );
            }
        }
        // v1.1 Track 1 (AUT-04c): the markers' names over every marker
        // (`MapRenderer.render` submits them in a later order): white, on
        // Java's half-black text background, which is the sheet under it
        // (map pixels, or the background where they're blank) drawn again
        // at half brightness.
        let tint = b.tint;
        for d in &map.decorations {
            let Some(name) = d.name.as_str() else { continue };
            let Some((x, y, _, _)) = map.decoration_view(d) else { continue };
            let Some(layout) = crate::world::maps::NameLayout::new(name, x, y) else { continue };
            let [x0, y0, x1, y1] = layout.background();
            let (x0, y0, x1, y1) = (x0.max(-7.0), y0.max(-7.0), x1.min(135.0), y1.min(135.0));
            b.tint = [128, 128, 128, 255];
            let mut py = y0.floor();
            while py < y1 {
                let mut px = x0.floor();
                while px < x1 {
                    let (ax, ay, bx, by) = (px.max(x0), py.max(y0), (px + 1.0).min(x1), (py + 1.0).min(y1));
                    let (ix, iy) = (px as i32, py as i32);
                    let inside = (0..128).contains(&ix) && (0..128).contains(&iy);
                    let c = if inside { map.colors[iy as usize * 128 + ix as usize] } else { 0 };
                    let c = if c / 4 != 0 { c } else { 0 };
                    b.quad(
                        [point(ax, by, 0.007), point(bx, by, 0.007), point(bx, ay, 0.007), point(ax, ay, 0.007)],
                        palette(c),
                        2955,
                    );
                    px += 1.0;
                }
                py += 1.0;
            }
            b.tint = tint;
            for [gx, gy, gw, gh] in layout.glyphs(name) {
                b.quad(
                    [
                        point(gx, gy + gh, 0.008),
                        point(gx + gw, gy + gh, 0.008),
                        point(gx + gw, gy, 0.008),
                        point(gx, gy, 0.008),
                    ],
                    palette(8 * 4 + 2),
                    2955,
                );
            }
        }
    }
    if hand.map.is_some() {
        return out;
    }
    b.mirror = mirror;

    let Some(item) = hand.item else {
        if hand.invisible {
            return out;
        }
        // The bare arm (Minecraft's `renderPlayerArm`).
        let m =
            bob * translate(
                -0.3 * (root * PI).sin() + 0.64,
                0.4 * (root * 2.0 * PI).sin() - 0.6 - hand.equip * 0.6,
                -0.4 * (s * PI).sin() - 0.72,
            ) * rot_y(45.0)
                * rot_y((root * PI).sin() * 70.0)
                * rot_z((s * s * PI).sin() * -20.0)
                * translate(-1.0, 3.6, 3.5)
                * rot_z(120.0)
                * rot_x(200.0)
                * rot_y(-135.0)
                * translate(5.6, 0.0, 0.0);
        // v1.2 Track 7 (GEN-06): `renderHand`'s arm with its skin and
        // sleeve. v1.6 Track 6 (DEF-04): a left main hand is
        // `renderLeftHand`'s `leftArm`, with the left arm's own skin (its
        // net at (32, 48) and sleeve at (48, 48)): `renderPlayerArm` with
        // `invert` -1 is the right arm's transform mirrored across x, so
        // the left arm's box is mirrored into the right one's frame and the
        // view frame's mirror turns it back.
        let shown = !hand.hide_sleeves[usize::from(mirror)];
        if mirror {
            b.arm(m * Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)), true, shown);
        } else {
            b.arm(m, false, shown);
        }
        return out;
    };

    // Food heads for the mouth and bobs while chewing.
    let e = hand.eating.clamp(0.0, 1.0);
    let chew = if e > 0.0 { (e * 24.0).cos().abs() * 0.08 } else { 0.0 };
    let eat = translate(-0.4 * e.min(0.25) * 4.0 * 0.6, chew + e.min(0.25) * 4.0 * 0.1, 0.0)
        * rot_y(e.min(0.25) * 4.0 * 60.0);

    // Minecraft's `renderArmWithItem`: swing offset, arm placement, swing turn.
    let arm = bob
        * eat
        * translate(-0.4 * (root * PI).sin(), 0.2 * (root * 2.0 * PI).sin(), -0.2 * (s * PI).sin())
        * translate(0.56, -0.52 - hand.equip * 0.6, -0.72)
        * rot_y(45.0 + (s * s * PI).sin() * -20.0)
        * rot_z((root * PI).sin() * -20.0)
        * rot_x((root * PI).sin() * -80.0)
        * rot_y(-45.0);

    // v1.0 gap track 6e: a charging trident (`FirstPersonHandsAndItemsRenderer`'s
    // `TRIDENT` use animation): no swing, the arm's placement, then raised
    // and turned back, shaking once charged past a tenth, drawn back and
    // stretched toward its full charge at 10 ticks.
    let arm = match hand.trident_charge.filter(|_| item == voxelcraft::weapons::TRIDENT) {
        Some(held) => {
            let power = (held / 10.0).min(1.0);
            let shake = if power > 0.1 { ((held - 0.1) * 1.3).sin() * (power - 0.1) } else { 0.0 };
            bob * translate(0.56, -0.52 - hand.equip * 0.6, -0.72)
                * translate(-0.5, 0.7, 0.1)
                * rot_x(-55.0)
                * rot_y(35.3)
                * rot_z(-9.785)
                * translate(0.0, shake * 0.004, 0.0)
                * translate(0.0, 0.0, power * 0.2)
                * Mat4::from_scale(Vec3::new(1.0, 1.0, 1.0 + power * 0.2))
                * rot_y(-45.0)
        }
        None => arm,
    };
    // v1.0 second gap round R5: a bow being drawn (`BOW`) or a crossbow
    // being loaded, in either hand (the off-hand's pass is mirrored):
    // no swing, raised and turned, shaking once past a tenth of its power,
    // pulled back and stretched toward full power.
    let shake = |power: f32, held: f32| {
        if power > 0.1 {
            translate(0.0, ((held - 0.1) * 1.3).sin() * (power - 0.1) * 0.004, 0.0)
        } else {
            Mat4::IDENTITY
        }
    };
    let placed = bob * translate(0.56, -0.52 - hand.equip * 0.6, -0.72);
    let arm = match hand.draw_ticks {
        Some(held) if item == Item::BOW => {
            let p = held / 20.0;
            let power = ((p * p + p * 2.0) / 3.0).min(1.0);
            placed
                * translate(-0.278_568_2, 0.183_443_87, 0.157_315_31)
                * rot_x(-13.935)
                * rot_y(35.3)
                * rot_z(-9.785)
                * shake(power, held)
                * translate(0.0, 0.0, power * 0.04)
                * Mat4::from_scale(Vec3::new(1.0, 1.0, 1.0 + power * 0.2))
                * rot_y(-45.0)
        }
        Some(held) if item == Item::CROSSBOW => {
            let power = (held / hand.charge_ticks.max(1.0)).min(1.0);
            placed
                * translate(-0.478_568_2, -0.094_387, 0.057_315_31)
                * rot_x(-11.935)
                * rot_y(65.3)
                * rot_z(-9.785)
                * shake(power, held)
                * translate(0.0, 0.0, power * 0.04)
                * Mat4::from_scale(Vec3::new(1.0, 1.0, 1.0 + power * 0.2))
                * rot_y(-45.0)
        }
        // A loaded crossbow in the main hand is held across, once still.
        _ if item == Item::CHARGED_CROSSBOW && main && s < 0.001 => arm * translate(-0.641_864, 0.0, 0.0) * rot_y(10.0),
        _ => arm,
    };

    // v1.0 final track F1: the left hand's display transform is the right
    // one's mirror, about the model's centre (`half`), so with the view
    // frame's mirror the item keeps its own handedness.
    let left = |half: Vec3| {
        if mirror {
            Mat4::from_translation(half) * Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)) * Mat4::from_translation(-half)
        } else {
            Mat4::IDENTITY
        }
    };
    let start = b.out.len();
    // v1.8 Track 3: a resource pack's model for the stack in this hand of
    // the local player (`ItemInHandRenderer`).
    let _view = voxelcraft::resource_pack::models::enter(voxelcraft::resource_pack::models::View::new(
        voxelcraft::resource_pack::models::DisplayContext::hand(true, mirror),
        voxelcraft::resource_pack::models::Holder::Player,
    ));
    let packed = hand.stack.filter(|s| s.item == item).and_then(|s| {
        let kind = voxelcraft::resource_pack::models::item_kind(&s);
        (kind != voxelcraft::resource_pack::models::Kind::Own).then_some(kind)
    });
    // v1.0 gap track 6b: a 3D item mesh with Java's first-person transform.
    if let Some(mesh) = hand.mesh.filter(|s| s.item == item).and_then(|s| {
        voxelcraft::content::item_models::mesh(&s).or_else(|| voxelcraft::content::item_models::in_hand_mesh(&s))
    }) {
        // v1.2 Track 7 (PRO-07): the left hand takes the model's own
        // `firstperson_lefthand` (the trident's), else the right hand's.
        let first = voxelcraft::content::item_models::Context::FirstPersonRightHand;
        let display = if mirror {
            voxelcraft::content::item_display::left_hand(&mesh.display, first).matrix()
                * Mat4::from_translation(Vec3::splat(-0.5))
        } else {
            first.matrix(&mesh.display)
        };
        let m = arm * display * left(Vec3::splat(0.5));
        for q in &mesh.quads {
            b.tint = q.tint.unwrap_or([255; 4]);
            b.quad(q.corners.map(|c| m.transform_point3(c)), q.uv, q.layer);
        }
        if hand.glint {
            b.out[start..].iter_mut().for_each(|v| v.layer |= super::block_model::GLINT);
        }
        return out;
    }
    let block = hand.block.or_else(|| item.block()).filter(|b| !b.flat_icon()).filter(|_| packed.is_none());
    match block {
        Some(block) => {
            // v1.0 gap track 6d: the block item's model through its whole
            // `firstperson_righthand` (or v1.3 Track 3 `firstperson_lefthand`)
            // transform (`block/block`: 45 / 225 degrees about y at 0.4).
            let stack =
                hand.stack.filter(|s| s.item == item).unwrap_or_else(|| voxelcraft::inventory::Stack::new(item, 1));
            let display = voxelcraft::content::item_display::drawn(&stack);
            let first = voxelcraft::content::item_display::Context::FirstPersonRightHand;
            let disp = if mirror {
                voxelcraft::content::item_display::left_hand(&display, first).matrix()
                    * Mat4::from_translation(Vec3::splat(-0.5))
            } else {
                first.matrix(&display)
            };
            let m = arm * disp * left(Vec3::splat(0.5));
            for q in super::ui::block_item_quads(block) {
                b.quad(q.corners.map(|c| m.transform_point3(c)), q.uv, q.layer);
            }
        }
        None => {
            // Flat items: Java's first-person display transform (v1.3 Track 3:
            // distinct `firstperson_lefthand` when `mirror` is set).
            let layer = match item.block() {
                // The pack's sprite, not the game's compass or pulling frame.
                _ if packed.is_some() => hand.stack.and_then(|s| crate::item::stack_flat_layer(&s)),
                Some(_) => item.flat_layer(),
                // v1.0 second gap round R3: a rocket-loaded crossbow's own icon.
                None => hand.icon.or_else(|| {
                    hand.stack
                        .filter(|s| s.item == item)
                        .map_or_else(|| item.icon_layer(), |s| crate::item::stack_flat_layer(&s))
                }),
            }
            .unwrap_or(tex::ITEM_BASE);
            let stack =
                hand.stack.filter(|s| s.item == item).unwrap_or_else(|| voxelcraft::inventory::Stack::new(item, 1));
            let disp = voxelcraft::content::item_display::held(&stack);
            let first = voxelcraft::content::item_display::Context::FirstPersonRightHand;
            let t =
                if mirror { voxelcraft::content::item_display::left_hand(&disp, first) } else { disp.transform(first) };
            // Mirrored front to back, so the icon's right (a sword's tip)
            // points away from the eye and the handle sits in the hand.
            let display = translate(t.translation[0] / 16.0, t.translation[1] / 16.0, t.translation[2] / 16.0)
                * Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0))
                * Mat4::from_quat(Quat::from_euler(
                    EulerRot::XYZ,
                    deg(t.rotation[0]),
                    deg(t.rotation[1]),
                    deg(t.rotation[2]),
                ))
                * Mat4::from_scale(Vec3::from_array(t.scale))
                * translate(-0.5, -0.5, -0.5 / 16.0)
                * left(Vec3::new(0.5, 0.5, 0.5 / 16.0));
            b.tint = match packed {
                Some(_) => voxelcraft::inventory::components::dye_tint_bytes(stack),
                None => hand.tint.unwrap_or([255; 4]),
            };
            b.sprite(arm * display, layer, masks.get(layer));
        }
    }
    if hand.glint {
        b.out[start..].iter_mut().for_each(|v| v.layer |= super::block_model::GLINT);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::Block;

    #[test]
    fn held_glass_keeps_its_own_alpha_on_either_side() {
        let glass = Block::stained_glass(crate::color::DyeColor::Red);
        let held = |b: Block| Hand {
            item: Some(Item::from_block(b)),
            block: Some(b),
            translucent: b.item_translucent(),
            ..Default::default()
        };
        for (main, other) in [(glass, Block::STONE), (Block::STONE, glass)] {
            for left_handed in [false, true] {
                let hand = Hand { left_handed, off: Some(Box::new(held(other))), ..held(main) };
                let pair =
                    hands(&hand, Vec3::NEG_Z, HAND_FOV, WIDE_ASPECT, Mat4::IDENTITY, &mut SpriteMasks::default());
                for ((vertices, blended), block) in pair.into_iter().zip([main, other]) {
                    assert!(!vertices.is_empty());
                    assert_eq!(blended, block == glass);
                }
            }
        }
    }
    fn bounds(v: &[BlockVertex]) -> (Vec3, Vec3) {
        v.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), v| {
            let p = Vec3::from_array(v.pos);
            (lo.min(p), hi.max(p))
        })
    }

    #[test]
    fn the_hand_sits_low_right_and_ahead() {
        let mut masks = SpriteMasks::default();
        let forward = Vec3::NEG_Z;
        for item in
            [None, Some(Item::from_block(Block::STONE)), Some(Item::STICK), Some(Item::from_block(Block::TORCH))]
        {
            let hand = Hand { item, sky_light: 1.0, ..Default::default() };
            let v = vertices(&hand, forward, 70f32.to_radians(), WIDE_ASPECT, Mat4::IDENTITY, &mut masks);
            assert!(!v.is_empty() && v.len().is_multiple_of(6), "{item:?}");
            let (lo, hi) = bounds(&v);
            // In front of the eye (looking down -Z), right of and below centre.
            assert!(hi.z < -0.1 && lo.z > -1.5, "{item:?}: {lo} {hi}");
            assert!(hi.x > 0.2 && lo.y < -0.2 && hi.y < 0.4, "{item:?}: {lo} {hi}");
        }
        // Invisibility hides the bare arm and nothing else.
        let unseen = |item| Hand { item, invisible: true, sky_light: 1.0, ..Default::default() };
        let mut draw =
            |hand: &Hand| vertices(hand, forward, 70f32.to_radians(), WIDE_ASPECT, Mat4::IDENTITY, &mut masks);
        assert!(draw(&unseen(None)).is_empty());
        assert!(!draw(&unseen(Some(Item::STICK))).is_empty());
        // Lowered for an item switch, it drops out of view.
        let low = Hand { item: Some(Item::STICK), equip: 1.0, ..Default::default() };
        let (_, hi) = bounds(&vertices(&low, forward, 70f32.to_radians(), WIDE_ASPECT, Mat4::IDENTITY, &mut masks));
        assert!(hi.y < -0.3, "{hi}");
    }

    #[test]
    fn narrow_split_screen_views_keep_the_hand_on_screen() {
        let mut masks = SpriteMasks::default();
        let fov = 70f32.to_radians();
        // Leftmost screen-x of the hand as a fraction of the half-width.
        let left_edge = |aspect: f32, masks: &mut SpriteMasks| {
            let hand = Hand { item: Some(Item::STICK), sky_light: 1.0, ..Default::default() };
            let v = vertices(&hand, Vec3::NEG_Z, fov, aspect, Mat4::IDENTITY, masks);
            v.iter().map(|v| v.pos[0] / -v.pos[2] / ((fov / 2.0).tan() * aspect)).fold(f32::MAX, f32::min)
        };
        let wide = left_edge(WIDE_ASPECT, &mut masks);
        let narrow = left_edge(0.89, &mut masks);
        assert!(wide > 0.0 && wide < 1.0, "{wide}");
        assert!(narrow > 0.0 && narrow < 0.9, "on the right half and on screen: {narrow}");
        // Ultra-wide windows keep Minecraft's placement.
        let mut a = SpriteMasks::default();
        let hand = Hand { item: Some(Item::STICK), ..Default::default() };
        assert_eq!(
            bounds(&vertices(&hand, Vec3::NEG_Z, fov, 2.4, Mat4::IDENTITY, &mut a)),
            bounds(&vertices(&hand, Vec3::NEG_Z, fov, WIDE_ASPECT, Mat4::IDENTITY, &mut a))
        );
    }
    /// v1.0 second gap round R5: a bow drawn in either hand is raised and
    /// pulled back (`ItemUseAnimation.BOW`), the off-hand's mirrored.
    #[test]
    fn a_drawn_bow_is_raised_and_pulled_back_in_either_hand() {
        let mut masks = SpriteMasks::default();
        let fov = 70f32.to_radians();
        let bow = |draw_ticks| Hand { item: Some(Item::BOW), draw_ticks, sky_light: 1.0, ..Default::default() };
        let rest = bounds(&vertices(&bow(None), Vec3::NEG_Z, fov, WIDE_ASPECT, Mat4::IDENTITY, &mut masks));
        let drawn = bounds(&vertices(&bow(Some(20.0)), Vec3::NEG_Z, fov, WIDE_ASPECT, Mat4::IDENTITY, &mut masks));
        assert_ne!(rest, drawn);
        let centre = |b: (Vec3, Vec3)| (b.0 + b.1) / 2.0;
        assert!(centre(drawn).y > centre(rest).y, "raised: {rest:?} {drawn:?}");
        assert!(centre(drawn).x < centre(rest).x, "toward the middle");
        // Off-hand: the mirror image, on the left.
        let off = Hand { off: Some(Box::new(bow(Some(20.0)))), invisible: true, ..Default::default() };
        let left = bounds(&vertices(&off, Vec3::NEG_Z, fov, WIDE_ASPECT, Mat4::IDENTITY, &mut masks));
        assert!((left.0.x + drawn.1.x).abs() < 1e-4 && (left.1.x + drawn.0.x).abs() < 1e-4, "{left:?} {drawn:?}");
        // A crossbow being loaded moves too.
        let crossbow = |draw_ticks| Hand {
            item: Some(Item::CROSSBOW),
            draw_ticks,
            charge_ticks: 25.0,
            sky_light: 1.0,
            ..Default::default()
        };
        assert_ne!(
            bounds(&vertices(&crossbow(None), Vec3::NEG_Z, fov, WIDE_ASPECT, Mat4::IDENTITY, &mut masks)),
            bounds(&vertices(&crossbow(Some(10.0)), Vec3::NEG_Z, fov, WIDE_ASPECT, Mat4::IDENTITY, &mut masks))
        );
    }

    #[test]
    fn camera_bob_is_applied_once_at_the_fixed_hand_fov() {
        let hand = Hand { item: Some(Item::STICK), sky_light: 1.0, ..Default::default() };
        let effect = Mat4::from_translation(Vec3::new(0.04, -0.08, 0.))
            * Mat4::from_rotation_z(0.07)
            * Mat4::from_rotation_x(0.01);
        let mut masks = SpriteMasks::default();
        let reference = vertices(&hand, Vec3::NEG_Z, HAND_FOV, WIDE_ASPECT, Mat4::IDENTITY, &mut masks);
        let projection = |fov| glam::camera::rh::proj::directx::perspective_infinite_reverse(fov, WIDE_ASPECT, 0.05);
        for degrees in [30f32, 70., 110.] {
            let fov = degrees.to_radians();
            let actual = vertices(&hand, Vec3::NEG_Z, fov, WIDE_ASPECT, effect, &mut masks);
            for (a, b) in actual.iter().zip(&reference) {
                let clip_a = projection(fov) * effect * Vec3::from_array(a.pos).extend(1.);
                let clip_b = projection(HAND_FOV) * effect * Vec3::from_array(b.pos).extend(1.);
                assert!((clip_a / clip_a.w).abs_diff_eq(clip_b / clip_b.w, 1e-5));
            }
        }
    }
}

#[cfg(test)]
mod map_tests {
    use super::*;

    /// v1.2 Track 7 (GEN-06): a layer of the skin's tiles (the arms).
    fn skin_layer(layer: u32) -> bool {
        use voxelcraft::entity::player_model::{SKIN_TILES, SKIN_TILES_END};
        (u32::from(SKIN_TILES)..u32::from(SKIN_TILES_END)).contains(&layer)
    }

    /// v1.2 Track 7 (GEN-06): `AvatarRenderer.renderHand` draws each arm
    /// holding a map with its sleeve, a quarter pixel bigger (twelve faces
    /// an arm, in the skin's tiles), and Skin Customization takes a sleeve
    /// away.
    #[test]
    fn held_map_arms_wear_their_sleeves() {
        let data =
            crate::world::maps::MapData::fresh(0, 0, 0, crate::world::terrain::Dimension::Overworld, true, false);
        let arm_quads = |hand: &Hand| {
            let v = vertices(
                hand,
                Vec3::NEG_Z,
                70.0f32.to_radians(),
                16.0 / 9.0,
                Mat4::IDENTITY,
                &mut SpriteMasks::default(),
            );
            v.iter().filter(|v| skin_layer(v.layer)).count() / 6
        };
        let two = Hand { map: Some(Box::new(data.clone())), sky_light: 1.0, ..Default::default() };
        assert_eq!(arm_quads(&two), 24, "two arms, each with its sleeve");
        let bare =
            Hand { map: Some(Box::new(data)), hide_sleeves: [true, false], sky_light: 1.0, ..Default::default() };
        assert_eq!(arm_quads(&bare), 18, "the right sleeve hidden");
        // The sleeve's faces use its own net: the right sleeve's at (40, 32)
        // lies in the skin's third tile column and third row (layer 10).
        let sleeves = |hand: &Hand| {
            let v = vertices(
                hand,
                Vec3::NEG_Z,
                70.0f32.to_radians(),
                16.0 / 9.0,
                Mat4::IDENTITY,
                &mut SpriteMasks::default(),
            );
            v.iter().any(|v| v.layer == u32::from(voxelcraft::entity::player_model::SKIN_TILES) + 10)
        };
        assert!(sleeves(&two) && !sleeves(&bare));
    }

    /// v1.5 Track 6 (DEF-04): slim first-person arms (`PlayerModel`'s
    /// slim `right_arm`, as `AvatarRenderer.renderHand` draws it) are a
    /// pixel narrower than classic ones, and every face samples inside its
    /// own tile: the two faces of the 14-pixel net that cross u 48 are cut
    /// in two, so the arm and its sleeve each take two quads more.
    #[test]
    fn slim_first_person_arms_are_narrower_and_stay_in_their_tiles() {
        let skin = |slim: bool| {
            let hand = Hand { slim, sky_light: 1.0, ..Default::default() };
            let v = vertices(
                &hand,
                Vec3::NEG_Z,
                70.0f32.to_radians(),
                16.0 / 9.0,
                Mat4::IDENTITY,
                &mut SpriteMasks::default(),
            );
            v.into_iter().filter(|v| skin_layer(v.layer)).collect::<Vec<_>>()
        };
        let (classic, slim) = (skin(false), skin(true));
        assert_eq!(classic.len() / 6, 12, "the arm and its sleeve");
        assert_eq!(slim.len() / 6, 16, "two faces of each cut at the tile edge");
        for v in classic.iter().chain(&slim) {
            assert!(v.uv.iter().all(|c| (-1e-5..=1.0 + 1e-5).contains(c)), "{:?} in layer {}", v.uv, v.layer);
        }
        // The slim arm's box: its widest extent is smaller.
        let span = |verts: &[BlockVertex]| {
            let (lo, hi) = verts.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), v| {
                (lo.min(Vec3::from_array(v.pos)), hi.max(Vec3::from_array(v.pos)))
            });
            (hi - lo).length()
        };
        assert!(span(&slim) < span(&classic));
        // The left arm is the right one's mirror: a slim one spans x -1..2.
        let (_, lo, hi) = arm_box(true, true);
        assert_eq!(((lo.x * 16.0).round(), (hi.x * 16.0).round()), (-1.0, 2.0));
        let (pivot, lo, hi) = arm_box(false, true);
        assert_eq!(((lo.x * 16.0).round(), (hi.x * 16.0).round()), (-2.0, 1.0));
        assert!((pivot.w_axis.y * 16.0 - 2.0).abs() < 1e-5, "the classic arm's pivot");
    }

    /// v1.6 Track 6 (DEF-04): a left-handed player's bare arm is the
    /// model's left arm (`AvatarRenderer.renderLeftHand`), wearing the
    /// skin's left arm (tiles in its fourth row, v 48..64) and none of the
    /// right arm's (second and third rows), drawn where the right-handed
    /// arm's mirror image is.
    #[test]
    fn a_left_handed_bare_arm_wears_the_skins_left_arm() {
        use voxelcraft::entity::player_model::SKIN_TILES;
        let skin = |left_handed: bool| {
            let hand = Hand { left_handed, sky_light: 1.0, ..Default::default() };
            let v = vertices(
                &hand,
                Vec3::NEG_Z,
                70.0f32.to_radians(),
                16.0 / 9.0,
                Mat4::IDENTITY,
                &mut SpriteMasks::default(),
            );
            v.into_iter().filter(|v| skin_layer(v.layer)).collect::<Vec<_>>()
        };
        let row = |v: &BlockVertex| (v.layer - u32::from(SKIN_TILES)) / 4;
        let (right, left) = (skin(false), skin(true));
        assert_eq!(left.len(), right.len(), "the arm and its sleeve");
        assert!(right.iter().all(|v| (1..=2).contains(&row(v))), "the right arm's nets at v 16 and 32");
        assert!(left.iter().all(|v| row(v) == 3), "the left arm's nets at v 48");
        // The two arms' boxes are each other's mirror image across x.
        let bounds = |verts: &[BlockVertex]| {
            verts.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), v| {
                (lo.min(Vec3::from_array(v.pos)), hi.max(Vec3::from_array(v.pos)))
            })
        };
        let ((rlo, rhi), (llo, lhi)) = (bounds(&right), bounds(&left));
        assert!((llo.x + rhi.x).abs() < 1e-4 && (lhi.x + rlo.x).abs() < 1e-4, "{llo:?}..{lhi:?} {rlo:?}..{rhi:?}");
        assert!((llo.y - rlo.y).abs() < 1e-4 && (lhi.z - rhi.z).abs() < 1e-4);
    }

    #[test]
    fn maps_build_bounded_geometry_with_valid_reserved_palette_layers() {
        let mut data =
            crate::world::maps::MapData::fresh(0, 0, 0, crate::world::terrain::Dimension::Overworld, true, false);
        data.colors.fill(12 * 4 + 1);
        data.decorations.push(crate::world::maps::Decoration {
            kind: "player".into(),
            x: 0.0,
            z: 0.0,
            rotation: 90.0,
            name: Default::default(),
        });
        let hand =
            Hand { item: Some(Item::FILLED_MAP), map: Some(Box::new(data)), sky_light: 1.0, ..Default::default() };
        let geometry =
            vertices(&hand, Vec3::NEG_Z, 70.0f32.to_radians(), 16.0 / 9.0, Mat4::IDENTITY, &mut SpriteMasks::default());
        assert!(geometry.len() < 1000, "uniform colours coalesce into one run per row");
        // The map's palette quads and, since R7c, Java's two arms holding it.
        assert!(
            geometry.iter().all(|v| (v.layer == 2955 || skin_layer(v.layer)) && v.pos.iter().all(|p| p.is_finite()))
        );
        assert!(geometry.iter().any(|v| skin_layer(v.layer)), "both arms hold a two-handed map");
        let narrow =
            vertices(&hand, Vec3::NEG_Z, 70.0f32.to_radians(), 0.8, Mat4::IDENTITY, &mut SpriteMasks::default());
        let map = narrow.iter().filter(|v| v.layer == 2955);
        let lo = map.clone().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
        let hi = map.map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max);
        assert!((lo + hi).abs() < 1e-5, "two-handed maps stay centred in narrow views");
        let mut small = hand.clone();
        small.map_small = true;
        let small_vertices = vertices(
            &small,
            Vec3::NEG_Z,
            70.0f32.to_radians(),
            16.0 / 9.0,
            Mat4::IDENTITY,
            &mut SpriteMasks::default(),
        );
        assert!(small_vertices.iter().all(|v| v.pos.iter().all(|p| p.is_finite())));
    }

    /// v1.0 second gap round R7c (GEN-06): Java's `renderTwoHandedMap`
    /// raises the map toward the middle of the view as the player looks
    /// down (`calculateMapTilt`), held by both arms; `renderOneHandedMap`
    /// holds an off-hand map left of centre beside its arm; invisibility
    /// hides the arms and leaves the map.
    #[test]
    fn held_maps_follow_javas_one_and_two_handed_poses() {
        let data =
            crate::world::maps::MapData::fresh(0, 0, 0, crate::world::terrain::Dimension::Overworld, true, false);
        let hand = Hand {
            item: Some(Item::FILLED_MAP),
            map: Some(Box::new(data.clone())),
            sky_light: 1.0,
            ..Default::default()
        };
        let fov = 70.0f32.to_radians();
        let draw = |hand: &Hand, forward: Vec3| {
            vertices(hand, forward, fov, WIDE_ASPECT, Mat4::IDENTITY, &mut SpriteMasks::default())
        };
        // In the view frame (looking along -z, the camera turned to `forward`).
        let map_centre = |v: &[BlockVertex], forward: Vec3| {
            let f = forward.normalize();
            let r = f.cross(Vec3::Y).normalize();
            let u = r.cross(f);
            let map: Vec<Vec3> = v.iter().filter(|v| v.layer == 2955).map(|v| Vec3::from_array(v.pos)).collect();
            let c = map.iter().copied().sum::<Vec3>() / map.len() as f32;
            Vec3::new(c.dot(r), c.dot(u), -c.dot(f))
        };
        assert_eq!(map_tilt(-30.0), 1.0);
        assert_eq!(map_tilt(4.5), 1.0);
        assert!(map_tilt(49.5).abs() < 1e-6);
        let level = Vec3::NEG_Z;
        let down = Vec3::new(0.0, -1.0, -1.0).normalize();
        let flat = map_centre(&draw(&hand, level), level);
        let tilted = map_centre(&draw(&hand, down), down);
        assert!(flat.y < -0.4 && tilted.y > flat.y + 0.3, "{flat} {tilted}");
        assert!(flat.x.abs() < 1e-4 && tilted.x.abs() < 1e-4, "two-handed maps are centred");
        let unseen = Hand { invisible: true, ..hand.clone() };
        let v = draw(&unseen, level);
        assert!(!v.is_empty() && v.iter().all(|v| v.layer == 2955));
        // An off-hand map: one-handed, left of centre, with the left arm.
        let off = Hand { off_map: Some(Box::new(data)), sky_light: 1.0, ..Default::default() };
        let v = draw(&off, level);
        assert!(map_centre(&v, level).x < -0.3, "{}", map_centre(&v, level));
        assert!(v.iter().any(|v| skin_layer(v.layer)));
    }
}
