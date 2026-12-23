//! v1.0 gap track 6b: items Java 26.3 draws in 3D from a model the game's
//! block boxes can't express: the sixteen beds (`block/<colour>_bed_head`
//! with the foot model one block behind it, a `composite` item model), the
//! sixteen banners and the shield (`special` renderers, with their banner
//! patterns), the small dripleaf (`item/small_dripleaf` over
//! `block/small_dripleaf_top`) and the spore blossom (`block/spore_blossom`).
//! The game drew them as flat sprites.
//!
//! Each is a [`Mesh`]: quads in the item model's space (a block is 0..1,
//! before Java's `translate(-0.5)`) and the display transforms of its base
//! model, read from the 26.3 client's `models/`. [`Context::matrix`] is
//! Java's `ItemTransform.apply` followed by that `translate(-0.5)`, so a
//! slot, a dropped item, a framed one and the first-person hand place the
//! quads exactly as `ItemRenderer` does. Textures are the game's own (the
//! beds' Java models and textures, v1.0 second gap round R6b; the banner's cloth and pole, planks and iron for the
//! shield) and four original layers for the two plants ([`TEX`]).

use glam::{Quat, Vec3};

use crate::color::DyeColor;
use crate::inventory::Stack;
use crate::item::Item;
use crate::world::block::tex;
use crate::world::colour_blocks::banner::{self, Banner, BannerMount, Quad};

pub use super::item_display::{BANNER, BED, BLOCK, Context, Display, SHIELD, SMALL_DRIPLEAF};

/// An item's 3D model.
#[derive(Clone, Debug)]
pub struct Mesh {
    pub quads: Vec<Quad>,
    pub display: Display,
}

impl Mesh {
    /// The quads placed for `context`, normals turned with them.
    pub fn placed(&self, context: Context) -> impl Iterator<Item = Quad> + '_ {
        let m = context.matrix(&self.display);
        self.quads.iter().map(move |q| Quad {
            corners: q.corners.map(|c| m.transform_point3(c)),
            normal: m.transform_vector3(q.normal).normalize_or_zero(),
            ..*q
        })
    }

    /// The lowest point of the placed model (`ItemStackRenderState.getModelBoundingBox`'s
    /// minimum y), which a dropped item hovers 1/16 above.
    pub fn lowest(&self, context: Context) -> f32 {
        self.placed(context).flat_map(|q| q.corners).map(|c| c.y).fold(f32::MAX, f32::min)
    }
}

/// The 3D model of `stack`, for the items listed in this module.
pub fn mesh(stack: &Stack) -> Option<Mesh> {
    // v1.7 Track 3: a resource pack's model first.
    if let Some(m) = crate::resource_pack::models::item_mesh_for(stack) {
        return Some(m);
    }
    if let Some(colour) = stack.item.bed_color() {
        return Some(Mesh { quads: bed(colour), display: BED });
    }
    if let Some(colour) = crate::content::banner_patterns::banner_color(stack.item) {
        let b = Banner { colour: colour as u8, mount: BannerMount::Ground(0) };
        // `BannerSpecialRenderer`: the standing banner with its flag at
        // angle 0, at the item's `transformation` (the world's 2/3 scale
        // and (0.5, 0, 0.5)), its patterns over the cloth.
        let mut quads = banner::quads(b, 0.0);
        quads.extend(banner::pattern_quads(b, 0.0, &crate::content::banner_patterns::patterns(stack).layers));
        return Some(Mesh { quads, display: BANNER });
    }
    if stack.item == Item::SHIELD {
        return Some(Mesh { quads: shield(stack), display: SHIELD });
    }
    // v1.14 Track 6: a potion in a colour of its own.
    if let Some(m) = super::potion_icons::mesh(stack) {
        return Some(m);
    }
    match stack.item.block() {
        // v1.4 Track 4: `DecoratedPotSpecialRenderer`, the pot with its sides.
        Some(crate::world::utilities::DECORATED_POT) => {
            Some(Mesh { quads: decorated_pot(stack), display: super::item_display::DECORATED_POT })
        }
        Some(b) if b == crate::world::overworld_blocks::SMALL_DRIPLEAF => {
            Some(Mesh { quads: small_dripleaf(), display: SMALL_DRIPLEAF })
        }
        Some(b) if b == crate::world::overworld_blocks::SPORE_BLOSSOM => {
            Some(Mesh { quads: spore_blossom(), display: BLOCK })
        }
        // v1.8 Track 4: the grass block (`block/grass_block`), its top and
        // sides in the grass items' colour (`minecraft:grass`).
        Some(crate::world::block::Block::GRASS) => {
            let mut quads = Vec::with_capacity(6);
            cuboid(&mut quads, Vec3::ZERO, Vec3::ONE, Vec3::ZERO, super::grass_items::faces());
            Some(Mesh { quads, display: BLOCK })
        }
        _ => None,
    }
}

/// v1.0 gap track 6d: a model element (`BlockElement`): from and to in
/// sixteenths and each face's explicit UV rectangle in texels (`None` for a
/// face the model leaves out), faces +X, -X, +Y, -Y, +Z, -Z.
pub type Element = ([f32; 3], [f32; 3], [Option<[f32; 4]>; 6]);

/// v1.0 gap track 6d: `elements`' quads with the face layers `tex`, each
/// face's UV rectangle laid over it as `FaceBakery` lays an explicit one
/// (its first corner where the face's default UV is lowest, so a reversed
/// rectangle mirrors).
pub fn element_quads(elements: &[Element], tex: [u16; 6]) -> Vec<Quad> {
    let mut out = Vec::new();
    for &(from, to, faces) in elements {
        let (lo, hi) = (Vec3::from_array(from) / 16.0, Vec3::from_array(to) / 16.0);
        for (face, rect) in faces.iter().enumerate() {
            let Some([u0, v0, u1, v1]) = *rect else { continue };
            let (c, normal) = banner::box_face(lo, hi, face, true);
            let default = c.map(|p| crate::mesh::face_uv(face, p.to_array()));
            let min = |i: usize| default.iter().map(|q| q[i]).fold(f32::MAX, f32::min);
            let max = |i: usize| default.iter().map(|q| q[i]).fold(f32::MIN, f32::max);
            let (lu, hu, lv, hv) = (min(0), max(0), min(1), max(1));
            let uv = default.map(|q| {
                [(u0 + (q[0] - lu) / (hu - lu) * (u1 - u0)) / 16.0, (v0 + (q[1] - lv) / (hv - lv) * (v1 - v0)) / 16.0]
            });
            out.push(Quad { corners: c, uv, layer: tex[face], normal, tint: None });
        }
    }
    out
}

/// v1.0 gap track 6d: Java's `item/spyglass_in_hand` model: the narrow
/// tube over the wide one, sampling [`SPYGLASS_MODEL`] as Java's samples
/// `spyglass_model`.
const SPYGLASS_IN_HAND: [Element; 2] = {
    const S: Option<[f32; 4]> = Some([0., 2., 2., 7.]);
    const W: Option<[f32; 4]> = Some([0., 7., 2., 13.]);
    [
        ([7., 8.5, 7.], [9., 13.5, 9.], [S, S, Some([0., 0., 2., 2.]), None, S, S]),
        ([6.9, 2.4, 6.9], [9.1, 8.6, 9.1], [W, W, Some([0., 5., 2., 7.]), Some([0., 13., 2., 15.]), W, W]),
    ]
};

/// v1.0 gap track 6d: Java's `TridentModel` in item model space: its parts
/// (pixels) through the `minecraft:trident` special model's
/// `transformation`, a scale of (1, -1, -1), so the spikes point up and the
/// shaft hangs 27/16 below: the pole, the base, the left, middle and right
/// spikes, sampling [`TRIDENT_MODEL`].
const TRIDENT_IN_HAND: [Element; 5] = {
    const fn all(side: [f32; 4], end: [f32; 4]) -> [Option<[f32; 4]>; 6] {
        [Some(side), Some(side), Some(end), Some(end), Some(side), Some(side)]
    }
    const SPIKE: [Option<[f32; 4]>; 6] = all([6., 0., 7., 4.], [6., 0., 7., 1.]);
    /// `faces` without the one that lies against the base, which Java culls.
    const fn against_base(mut faces: [Option<[f32; 4]>; 6], face: usize) -> [Option<[f32; 4]>; 6] {
        faces[face] = None;
        faces
    }
    [
        ([-0.5, -27., -0.5], [0.5, -2., 0.5], against_base(all([0., 0., 1., 16.], [0., 0., 1., 1.]), 2)),
        ([-1.5, -2., -0.5], [1.5, 0., 0.5], all([2., 0., 5., 2.], [2., 0., 5., 1.])),
        ([-2.5, -1., -0.5], [-1.5, 3., 0.5], SPIKE),
        ([-0.5, 0., -0.5], [0.5, 4., 0.5], against_base(SPIKE, 3)),
        ([1.5, -1., -0.5], [2.5, 3., 0.5], SPIKE),
    ]
};

/// v1.0 gap track 6d: the model Java switches `stack` to in a hand (its
/// item definition's `display_context` select falls back to it outside
/// slots, the ground, frames and shelves): the trident's `TridentModel`
/// (`item/trident_in_hand`) and the spyglass's `item/spyglass_in_hand`.
pub fn in_hand_mesh(stack: &Stack) -> Option<Mesh> {
    // v1.8 Track 3: a resource pack's definition picks its own in-hand model.
    if crate::resource_pack::models::item_kind(stack) != crate::resource_pack::models::Kind::Own {
        return None;
    }
    if stack.item == crate::weapons::TRIDENT {
        Some(Mesh {
            quads: element_quads(&TRIDENT_IN_HAND, [TRIDENT_MODEL; 6]),
            display: super::item_display::TRIDENT_IN_HAND,
        })
    } else if stack.item == Item::SPYGLASS {
        Some(Mesh {
            quads: element_quads(&SPYGLASS_IN_HAND, [SPYGLASS_MODEL; 6]),
            display: super::item_display::SPYGLASS_IN_HAND,
        })
    } else {
        None
    }
}

/// Whether `item` has an [`in_hand_mesh`].
pub fn has_in_hand_mesh(item: Item) -> bool {
    item == crate::weapons::TRIDENT || item == Item::SPYGLASS
}

/// v1.8 Track 3: whether `stack` is drawn with a [`mesh`] in the place it
/// is being drawn ([`crate::resource_pack::models::view`]): a resource
/// pack's 3D model, or nothing at all (a mesh without quads), or one of
/// the game's own ([`has_mesh`]). A stack a pack draws as a flat sprite
/// has none.
pub fn has_mesh_for(stack: &Stack) -> bool {
    use crate::resource_pack::models::Kind;
    match crate::resource_pack::models::item_kind(stack) {
        Kind::Mesh | Kind::Nothing => true,
        Kind::Flat => false,
        Kind::Own => has_mesh(stack.item) || super::potion_icons::colour(stack).is_some(),
    }
}

/// v1.8 Track 3: [`has_in_hand_mesh`] for a stack: none when a resource
/// pack draws it.
pub fn has_in_hand_mesh_for(stack: &Stack) -> bool {
    has_in_hand_mesh(stack.item)
        && crate::resource_pack::models::item_kind(stack) == crate::resource_pack::models::Kind::Own
}

/// Whether the game's own model of `item` is a [`mesh`] (without building it).
pub fn has_mesh(item: Item) -> bool {
    item.bed_color().is_some()
        || crate::content::banner_patterns::banner_color(item).is_some()
        || item == Item::SHIELD
        || matches!(
            item.block(),
            Some(b) if b == crate::world::utilities::DECORATED_POT
                || b == crate::world::overworld_blocks::SMALL_DRIPLEAF
                || b == crate::world::overworld_blocks::SPORE_BLOSSOM
                || b == crate::world::block::Block::GRASS
        )
}

/// The six faces of the box `lo`..`hi` (model units), each with `layers`
/// (+X, -X, +Y, -Y, +Z, -Z) and UVs from the face's position within the
/// box's own block (`origin` is that block's corner), as block faces map.
fn cuboid(out: &mut Vec<Quad>, lo: Vec3, hi: Vec3, origin: Vec3, layers: [u16; 6]) {
    for (face, &layer) in layers.iter().enumerate() {
        let (c, normal) = banner::box_face(lo, hi, face, true);
        let uv = c.map(|p| crate::mesh::face_uv(face, (p - origin).to_array()));
        out.push(Quad { corners: c, uv, layer, normal, tint: None });
    }
}

/// A decorated pot facing north, its sherd sides over the block's boxes.
fn decorated_pot(stack: &Stack) -> Vec<Quad> {
    use crate::world::utilities;
    let mut quads = Vec::new();
    for b in utilities::boxes(utilities::DECORATED_POT).as_slice() {
        let [lo, hi] = [b.min, b.max].map(|c| Vec3::from_array(c.map(f32::from)) / 16.0);
        cuboid(&mut quads, lo, hi, Vec3::ZERO, utilities::DECORATED_POT.info().tex);
    }
    let sides = crate::inventory::components::PotDecorations::of(stack);
    quads.extend(utilities::pots::sherd_quads(crate::world::block::Facing::North, &sides));
    quads
}

/// A bed: Java's `<colour>_bed_head` with `<colour>_bed_foot` one block
/// behind it (+Z), as the item model composes them, from the baked faces
/// the placed bed draws (v1.0 second gap round R6b).
fn bed(colour: DyeColor) -> Vec<Quad> {
    crate::mesh::java_bed_item_faces(colour)
        .into_iter()
        .map(|f| Quad {
            corners: f.corners.map(Vec3::from_array),
            uv: f.uv,
            layer: f.layer,
            normal: Vec3::from_array(f.normal),
            tint: None,
        })
        .collect()
}

/// The shield (`ShieldModel` with the item's `(1, -1, -1)` scale): a
/// 12 × 22 × 1 plate of planks with an iron rim, and a 2 × 6 × 6 grip
/// behind it (the game's oak planks: Java's own shield texture is a
/// mid-brown wood, lighter than the dark oak its particle names). A patterned shield shows its base colour's cloth inside
/// the rim with the pattern layers over it, as `ShieldSpecialRenderer`
/// draws `BannerRenderer.submitPatterns` on the plate.
fn shield(stack: &Stack) -> Vec<Quad> {
    let px = |x: f32, y: f32, z: f32| Vec3::new(x, -y, -z) / 16.0;
    let planks = tex::PLANKS;
    let iron = tex::IRON_BLOCK;
    let mut out = Vec::new();
    // Java's boxes, flipped: the plate (-6, -11, -2)..(6, 11, -1) and the
    // grip (-1, -3, -1)..(1, 3, 5).
    let plate = (px(-6.0, 11.0, -1.0), px(6.0, -11.0, -2.0));
    cuboid(&mut out, plate.0, plate.1, Vec3::ZERO, [planks; 6]);
    let grip = (px(-1.0, 3.0, 5.0), px(1.0, -3.0, -1.0));
    cuboid(&mut out, grip.0, grip.1, Vec3::ZERO, [planks; 6]);
    // The front is the face at Java z = -2, model z = +2/16.
    let front = 2.0 / 16.0 + 0.0008;
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32, z: f32| {
        [px(x0, y1, -z * 16.0), px(x1, y1, -z * 16.0), px(x1, y0, -z * 16.0), px(x0, y0, -z * 16.0)]
    };
    let flat = |corners: [Vec3; 4], layer: u16, uv: [[f32; 2]; 4], tint: Option<[u8; 4]>| Quad {
        corners,
        uv,
        layer,
        normal: Vec3::Z,
        tint,
    };
    let spread = |x0: f32, y0: f32, x1: f32, y1: f32| -> [[f32; 2]; 4] {
        // Texel UVs of a block layer, 16 per unit.
        [[x0 / 16.0, y1 / 16.0], [x1 / 16.0, y1 / 16.0], [x1 / 16.0, y0 / 16.0], [x0 / 16.0, y0 / 16.0]]
    };
    // The rim: a pixel of iron round the front's edge.
    for (x0, y0, x1, y1) in
        [(-6.0, -11.0, 6.0, -10.0), (-6.0, 10.0, 6.0, 11.0), (-6.0, -10.0, -5.0, 10.0), (5.0, -10.0, 6.0, 10.0)]
    {
        // The foot is the picture's last row: the plate is taller than it.
        let down = if y0 == 10.0 { 5.0 } else { 11.0 };
        out.push(flat(
            rect(x0, y0, x1, y1, front),
            iron,
            spread(x0 + 8.0, y0 + down, x1 + 8.0, y1 + down).map(|[u, v]| [u, v.min(1.0)]),
            None,
        ));
    }
    let p = crate::content::banner_patterns::patterns(stack);
    if p.base.is_some() || !p.layers.is_empty() {
        let face = 0.0016;
        let base = p.base.unwrap_or(DyeColor::White);
        let cloth = crate::world::colour_blocks::tex::CLOTH + base as u16;
        out.push(flat(rect(-5.0, -10.0, 5.0, 10.0, front + face), cloth, spread(3.0, 0.0, 13.0, 16.0), None));
        for (k, l) in p.layers.iter().enumerate() {
            let z = front + face * (k + 2) as f32;
            let [r, g, b] = l.color.rgb();
            for half in 0..2u8 {
                let (y0, y1) = if half == 0 { (-10.0, 0.0) } else { (0.0, 10.0) };
                out.push(flat(
                    rect(-5.0, y0, 5.0, y1, z),
                    crate::world::workstations::pattern_layer(l.pattern, half),
                    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                    Some([r, g, b, 255]),
                ));
            }
        }
    }
    out
}

/// One face of `block/small_dripleaf_top` or `block/spore_blossom`: the
/// element `lo`..`hi` (sixteenths; flat along one axis) turned `angle`
/// degrees about `axis` (0 x, 1 y, 2 z) through `origin`, both sides.
fn plane(out: &mut Vec<Quad>, lo: [f32; 3], hi: [f32; 3], rotation: Option<([f32; 3], usize, f32)>, layer: u16) {
    let (lo, hi) = (Vec3::from_array(lo) / 16.0, Vec3::from_array(hi) / 16.0);
    let flat = (0..3).find(|&d| lo[d] == hi[d]).unwrap_or(1);
    let (u, v) = ((flat + 1) % 3, (flat + 2) % 3);
    let corner = |a: bool, b: bool| {
        let mut p = lo;
        p[u] = if a { hi[u] } else { lo[u] };
        p[v] = if b { hi[v] } else { lo[v] };
        p
    };
    let corners = [corner(false, false), corner(true, false), corner(true, true), corner(false, true)];
    let turn = |p: Vec3, vector: bool| match rotation {
        Some((origin, axis, angle)) => {
            let q = Quat::from_axis_angle(Vec3::AXES[axis], angle.to_radians());
            if vector { q * p } else { q * (p - Vec3::from_array(origin) / 16.0) + Vec3::from_array(origin) / 16.0 }
        }
        None => p,
    };
    let mut normal = Vec3::ZERO;
    normal[flat] = 1.0;
    let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let corners = corners.map(|c| turn(c, false));
    let normal = turn(normal, true);
    out.push(Quad { corners, uv, layer, normal, tint: None });
    let back = [corners[3], corners[2], corners[1], corners[0]];
    out.push(Quad { corners: back, uv: [uv[3], uv[2], uv[1], uv[0]], layer, normal: -normal, tint: None });
}

/// A thin box's four sides (no top or bottom), `layer` on each.
fn rim(out: &mut Vec<Quad>, lo: [f32; 3], hi: [f32; 3], layer: u16) {
    let mut faces = Vec::new();
    cuboid(&mut faces, Vec3::from_array(lo) / 16.0, Vec3::from_array(hi) / 16.0, Vec3::ZERO, [layer; 6]);
    // Faces 2 and 3 are the top and bottom.
    out.extend(faces.into_iter().enumerate().filter(|&(i, _)| i / 2 != 1).map(|(_, q)| Quad {
        // A 1/16-high side shows a strip of the leaf's edge.
        uv: [[0.0, 0.5], [1.0, 0.5], [1.0, 0.5625], [0.0, 0.5625]],
        ..q
    }));
}

/// `block/small_dripleaf_top`: three leaves at heights 3, 8 and 12 on two
/// crossed stems.
fn small_dripleaf() -> Vec<Quad> {
    let mut out = Vec::new();
    for (lo, hi) in [
        ([8.0, 3.0, 8.0], [15.0, 3.0, 15.0]),
        ([1.0, 8.02, 1.0], [8.0, 8.02, 8.0]),
        ([1.0, 12.02, 8.0], [8.0, 12.02, 15.0]),
    ] {
        plane(&mut out, lo, hi, None, DRIPLEAF_LEAF);
        rim(&mut out, [lo[0], lo[1] - 1.0, lo[2]], hi, DRIPLEAF_LEAF);
    }
    for angle in [45.0, -45.0] {
        plane(&mut out, [4.5, 0.0, 8.0], [11.5, 14.0, 8.0], Some(([8.0, 8.0, 8.0], 1, angle)), DRIPLEAF_STEM);
    }
    out
}

/// A spore blossom petal element: from, to, its rotation's origin, axis and angle.
type Petal = ([f32; 3], [f32; 3], [f32; 3], usize, f32);

/// `block/spore_blossom`: the base under the ceiling and four petals
/// hanging from it at 22.5 degrees.
fn spore_blossom() -> Vec<Quad> {
    let mut out = Vec::new();
    plane(&mut out, [1.0, 15.9, 1.0], [15.0, 15.9, 15.0], None, BLOSSOM_BASE);
    let petals: [Petal; 4] = [
        ([8.0, 15.7, 0.0], [24.0, 15.7, 16.0], [8.0, 16.0, 0.0], 2, -22.5),
        ([-8.0, 15.7, 0.0], [8.0, 15.7, 16.0], [8.0, 16.0, 0.0], 2, 22.5),
        ([0.0, 15.7, 8.0], [16.0, 15.7, 24.0], [0.0, 16.0, 8.0], 0, 22.5),
        ([0.0, 15.7, -8.0], [16.0, 15.7, 8.0], [0.0, 16.0, 8.0], 0, -22.5),
    ];
    for (lo, hi, origin, axis, angle) in petals {
        plane(&mut out, lo, hi, Some((origin, axis, angle)), BLOSSOM_PETAL);
    }
    out
}

/// v1.0 gap track 6b's block texture layers (Track 6's reservation,
/// 4080–4087): the spore blossom's petal and base and the small dripleaf's
/// leaf and stems, for the item models only (the placed plants keep their
/// crossed sprites).
pub const TEX: u16 = 4080;
pub const BLOSSOM_PETAL: u16 = TEX;
pub const BLOSSOM_BASE: u16 = TEX + 1;
pub const DRIPLEAF_LEAF: u16 = TEX + 2;
pub const DRIPLEAF_STEM: u16 = TEX + 3;
/// v1.0 gap track 6d: the spyglass's in-hand model's texture (Java's
/// `item/spyglass_model` layout: the eyepiece, narrow tube, wide tube and
/// lens down columns 0-1) and the trident's in-hand model's (the shaft
/// down column 0, the base at (2, 0), the spikes at (6, 0)).
pub const SPYGLASS_MODEL: u16 = TEX + 4;
pub const TRIDENT_MODEL: u16 = TEX + 5;
/// v1.0 gap track 6f: the hopper's `#top` (the rim's top, a ring two
/// texels wide) and `#inside` (the plate inside the rim and the funnel's
/// and spout's undersides) textures, which Java's `hopper` model gives
/// faces the game drew with the outside texture. Not item art, but Track
/// 6's last two layers live here with the rest.
pub const HOPPER_TOP: u16 = TEX + 6;
pub const HOPPER_INSIDE: u16 = TEX + 7;
pub const TEX_END: u16 = TEX + 8;

/// v1.0 final F10: the tops of Java's repeater and comparator models
/// (`repeater`, `repeater_on`, `comparator`, `comparator_on`), original
/// art in Java's layout: the up face maps the whole texture with the
/// output end at row 0. The integrator's spare layers 4092-4095.
pub const DIODE_TEX: u16 = 4092;
pub const REPEATER_TOP: u16 = DIODE_TEX;
pub const REPEATER_TOP_ON: u16 = DIODE_TEX + 1;
pub const COMPARATOR_TOP: u16 = DIODE_TEX + 2;
pub const COMPARATOR_TOP_ON: u16 = DIODE_TEX + 3;
pub const DIODE_TEX_END: u16 = DIODE_TEX + 4;

/// Original 16 x 16 art for [`DIODE_TEX`]'s layers: a smooth stone plate
/// with a bevelled rim, the redstone dust's grooves (dark, or bright when
/// powered) joining the torches' sockets: a repeater's line down the
/// middle with the output's arrow at the top, a comparator's front torch
/// joined to its two back ones.
pub fn diode_pixel(layer: u16, x: usize, y: usize) -> [u8; 4] {
    let on = matches!(layer, REPEATER_TOP_ON | COMPARATOR_TOP_ON);
    let grain = crate::world::noise::hash_f(x as i32, y as i32, layer as i32, 0x6C) * 0.1 + 0.95;
    let rim = x == 0 || y == 0 || x == 15 || y == 15;
    let mid = (7..=8).contains(&x);
    let dust = if matches!(layer, REPEATER_TOP | REPEATER_TOP_ON) {
        // The line, and an arrow head pointing out at rows 1-3.
        (mid && (2..=14).contains(&y)) || ((1..=3).contains(&y) && x + y >= 8 && x <= 7 + y && (6..=9).contains(&x))
    } else {
        // The front torch's socket down to a bar at row 8 joining the back
        // torches' columns (4-5 and 10-11) down to their sockets at 11-12.
        (mid && (2..=8).contains(&y))
            || ((4..=11).contains(&x) && (7..=8).contains(&y))
            || ((x == 4 || x == 5 || x == 10 || x == 11) && (7..=13).contains(&y))
    };
    let c = if dust {
        if on { [235, 40, 20] } else { [96, 22, 14] }
    } else if rim {
        [128, 128, 128]
    } else {
        [168, 168, 168]
    };
    let c = c.map(|v: u8| (f32::from(v) * grain).clamp(0.0, 255.0) as u8);
    [c[0], c[1], c[2], 255]
}

/// Original 16 × 16 art for [`TEX`]'s layers: light from the top left as
/// the game's plants are.
pub fn pixel(layer: u16, x: usize, y: usize) -> [u8; 4] {
    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
    let shade = |c: [u8; 3], f: f32| c.map(|v| (v as f32 * f).clamp(0.0, 255.0) as u8);
    let rgba = |c: [u8; 3]| [c[0], c[1], c[2], 255];
    let grain = crate::world::noise::hash_f(x as i32, y as i32, layer as i32, 0x6B) * 0.12 + 0.94;
    match layer {
        BLOSSOM_PETAL => {
            // A broad petal from the hinge (the top edge, where the plane
            // meets the base) out to a rounded tip, pink with a deeper vein.
            let (dx, t) = ((fx - 8.0).abs(), fy / 16.0);
            let half = 2.0 + 5.0 * (std::f32::consts::PI * t).sin().max(0.0).powf(0.7);
            if dx > half || t > 0.97 {
                return [0; 4];
            }
            let vein = dx < 0.8;
            let c = if vein {
                [196, 70, 132]
            } else if dx > half - 1.0 {
                [214, 96, 158]
            } else {
                [236, 132, 186]
            };
            rgba(shade(c, grain * (1.08 - t * 0.2)))
        }
        BLOSSOM_BASE => {
            // A round green pad with a pink heart.
            let r = ((fx - 8.0).powi(2) + (fy - 8.0).powi(2)).sqrt();
            if r > 7.2 {
                return [0; 4];
            }
            let c = if r < 2.5 {
                [226, 116, 172]
            } else if r > 6.2 {
                [62, 104, 44]
            } else {
                [86, 136, 58]
            };
            rgba(shade(c, grain))
        }
        DRIPLEAF_LEAF => {
            // A rounded leaf, veins fanning from its stem corner.
            let r = ((fx - 8.0).powi(2) + (fy - 8.0).powi(2)).sqrt();
            if r > 7.8 {
                return [0; 4];
            }
            let vein = (x == y && x < 12) || (x == 7 && y > 4) || (y == 7 && x > 4);
            let edge = r > 6.8;
            let c = if vein {
                [74, 124, 40]
            } else if edge {
                [86, 140, 48]
            } else {
                [112, 170, 62]
            };
            rgba(shade(c, grain * (1.06 - (fx + fy) / 64.0)))
        }
        DRIPLEAF_STEM => {
            // Two thin stems rising up the middle of the plane.
            let stem = (x == 7 || x == 8) && y >= 1;
            if !stem {
                return [0; 4];
            }
            rgba(shade([84, 138, 52], grain * if x == 7 { 1.08 } else { 0.86 }))
        }
        SPYGLASS_MODEL => {
            // Down columns 0-1: dark eyepiece glass, the narrow copper tube
            // with a seam, the wide tube with darker rims and a lit band,
            // and the pale blue objective lens. Lit on the left column.
            if x > 1 || y > 14 {
                return [0; 4];
            }
            let side = if x == 0 { 1.08 } else { 0.84 };
            let copper = [186, 110, 66];
            let c = match y {
                0..=1 => [44, 56, 74],
                4 => [150, 86, 52],
                2..=6 => copper,
                7 | 12 => [142, 80, 46],
                9 => [214, 140, 92],
                8..=11 => [196, 120, 74],
                _ => [118, 176, 206],
            };
            let glint = (y == 0 || y == 13) && x == 0;
            rgba(shade(c, if glint { 1.3 } else { grain * side }))
        }
        TRIDENT_MODEL => {
            // The shaft down column 0, the base at (2..5, 0..2), the spikes
            // at (6, 0..4) with a bright tip, in the thrown trident's teals.
            let c = match (x, y) {
                (0, _) => [58, 116, 108],
                (2..=4, 0..=1) => [96, 182, 168],
                (6, 0) => [168, 236, 222],
                (6, 1..=3) => [110, 200, 186],
                _ => return [0; 4],
            };
            rgba(shade(c, grain))
        }
        HOPPER_TOP => {
            // The rim's top: a ring two texels wide in the hopper's
            // outside grey, lit on its outer edge and darker on the inner
            // one; the middle (no face of the model shows it) the inside's
            // dark grey.
            let ring = !(2..=13).contains(&x) || !(2..=13).contains(&y);
            let c = if !ring {
                [36, 38, 39]
            } else if x == 0 || y == 0 || x == 15 || y == 15 {
                [88, 92, 93]
            } else {
                [66, 69, 70]
            };
            rgba(shade(c, grain))
        }
        HOPPER_INSIDE => {
            // The plate inside the rim and the funnel's underside: dark
            // iron in four panels with lighter seams and a rivet in each.
            let seam = x.is_multiple_of(8) || y.is_multiple_of(8);
            let rivet = x % 8 == 3 && y % 8 == 3;
            let c = if rivet {
                [70, 73, 74]
            } else if seam {
                [52, 55, 56]
            } else {
                [40, 42, 43]
            };
            rgba(shade(c, grain))
        }
        _ => [0; 4],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn javas_display_transforms_place_a_block_where_block_block_does() {
        // `block/block`'s GUI transform turns a unit cube into the slot's
        // isometric cube: 0.625 across, its centre at the slot's centre.
        let m = Context::Gui.matrix(&BLOCK);
        assert!(m.transform_point3(Vec3::splat(0.5)).abs_diff_eq(Vec3::ZERO, 1e-6));
        let top = m.transform_vector3(Vec3::Y);
        assert!((top.length() - 0.625).abs() < 1e-5);
    }

    /// v1.4 Track 4: a pot item draws a quad for each sherd side, none for
    /// bricks.
    #[test]
    fn a_pot_item_shows_its_sherd_sides() {
        use crate::inventory::components::PotDecorations;
        use crate::world::{archaeology::pattern_layer, utilities::pots::pot_item};
        let mut d = PotDecorations::all_brick();
        let plain = mesh(&pot_item(d)).unwrap().quads.len();
        let skull = Item::from_name("skull pottery sherd").unwrap();
        d.sides[PotDecorations::FRONT] = Some(Stack::new(skull, 1));
        let quads = mesh(&pot_item(d)).unwrap().quads;
        assert_eq!(quads.len(), plain + 1);
        assert_eq!(quads[plain].layer, pattern_layer(skull).unwrap());
    }

    #[test]
    fn every_listed_item_has_a_mesh_that_fits_its_slot() {
        let items = [
            DyeColor::White.bed(),
            DyeColor::Red.bed(),
            Item::SHIELD,
            Item::from_block(crate::world::overworld_blocks::SMALL_DRIPLEAF),
            Item::from_block(crate::world::overworld_blocks::SPORE_BLOSSOM),
        ]
        .into_iter()
        .chain(DyeColor::ALL.map(crate::content::banner_patterns::banner_item));
        for item in items {
            let mesh = mesh(&Stack::new(item, 1)).unwrap_or_else(|| panic!("{item:?} has no mesh"));
            assert!(!mesh.quads.is_empty());
            for q in mesh.placed(Context::Gui) {
                for c in q.corners {
                    // About the slot (Java's GUI space is -0.5..0.5; the
                    // spore blossom's petals reach past it, as in Java).
                    assert!(c.x.abs() <= 0.7 && c.y.abs() <= 0.7, "{item:?} {c}");
                }
            }
            // A dropped one sits on its lowest point, within its ground model.
            assert!(mesh.lowest(Context::Ground).abs() < 0.5, "{item:?}");
        }
        assert!(mesh(&Stack::new(Item::STICK, 1)).is_none());
    }

    /// Nothing is culled in a hand, so where the near plane cuts a raised
    /// trident's shaft open, its end would show through the head it meets.
    #[test]
    fn no_face_of_a_trident_in_hand_lies_against_another() {
        let quads = in_hand_mesh(&Stack::new(crate::weapons::TRIDENT, 1)).unwrap().quads;
        let bounds = |q: &Quad| {
            let from = q.corners.into_iter().reduce(Vec3::min).unwrap();
            (from, q.corners.into_iter().reduce(Vec3::max).unwrap())
        };
        for (i, a) in quads.iter().enumerate() {
            for b in quads.iter().filter(|b| b.normal == -a.normal) {
                let ((a0, a1), (b0, b1)) = (bounds(a), bounds(b));
                assert!(!(a0.cmpge(b0).all() && a1.cmple(b1).all()), "face {i}: {a0} to {a1}");
            }
        }
    }

    /// A face whose corners share one line of its picture shows noise: which
    /// pixel each point takes is down to rounding.
    #[test]
    fn a_shields_faces_each_cover_some_of_their_picture() {
        let banner = Stack::new(crate::content::banner_patterns::banner_item(DyeColor::Red), 1);
        let decorated =
            crate::content::banner_patterns::shield_decoration(&[Stack::new(Item::SHIELD, 1), banner]).unwrap();
        for stack in [Stack::new(Item::SHIELD, 1), decorated] {
            for (i, q) in mesh(&stack).unwrap().quads.iter().enumerate() {
                for axis in 0..2 {
                    let at = q.uv.map(|uv| uv[axis]);
                    let [low, high] = [at.iter().copied().fold(1.0, f32::min), at.iter().copied().fold(0.0, f32::max)];
                    assert!(high - low > 0.05, "face {i} of {:?}: {:?}", stack.item, q.uv);
                }
            }
        }
    }

    #[test]
    fn diode_tops_are_drawn() {
        for layer in DIODE_TEX..DIODE_TEX_END {
            let dust = (0..256).filter(|&i| diode_pixel(layer, i % 16, i / 16)[0] > 200).count();
            assert!(dust > 0 || !matches!(layer, REPEATER_TOP_ON | COMPARATOR_TOP_ON), "{layer}");
            assert!((0..256).all(|i| diode_pixel(layer, i % 16, i / 16)[3] == 255), "{layer}");
        }
    }

    #[test]
    fn plant_layers_are_drawn() {
        for layer in TEX..TEX_END {
            let solid = (0..256).filter(|&i| pixel(layer, i % 16, i / 16)[3] > 0).count();
            assert!(solid > 16, "{layer}");
        }
    }
}
