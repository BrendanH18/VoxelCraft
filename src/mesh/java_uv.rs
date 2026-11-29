//! v1.0 gap track 6e: the explicit face UVs of Java 26.3's door, trapdoor
//! and glass pane models, as the world mesh draws them.
//!
//! Java maps a face without explicit UVs by `FaceBakery.defaultFaceUV`,
//! which the shader's planar `face_uv` already is (track 6d). These models
//! give faces explicit `uv` rectangles and `rotation`s, and their
//! blockstates turn them without `uvlock`, so a face's texture follows the
//! model: a door's edges show the strip at the texture's left columns, a
//! trapdoor's rims its bottom rows upside down, a pane's top and bottom its
//! edge texture's middle columns, and an orientable trapdoor's broad faces
//! turn with its facing.
//!
//! Every such face's Java UVs are the planar ones under one of the eight
//! symmetries of the square (`M`) plus an offset in texels, so a face's
//! *op* is a byte: bits 0-2 the symmetry (identity, mirror u, mirror v,
//! half turn, transpose, quarter turns and anti-transpose; the shader's
//! `JAVA_UV_M`), bits 3-5 the offset (`JAVA_UV_OFFSET`), bit 6 set when the
//! face lies on the cell's edge. The tables come from the jar's models by
//! `tools/extract_java_model_uvs.py`, keyed by Java's blockstate and the
//! face's world-space rectangle (sixteenths), so a face the game draws but
//! Java's model lacks keeps the default.
//!
//! In a detail quad (see the module docs of [`crate::mesh`]) a face on the
//! cell's edge stores its symmetry in the plane code (17 + `M`; the depth
//! is the edge the face points to) and its offset in the three spare bound
//! bits; any other face stores its symmetry there with no offset (the
//! tables hold no inner face with one).

use crate::world::block::{Block, Facing, Shaped};

#[derive(Clone, Copy, Debug)]
pub(super) struct Op {
    face: u8,
    lo: [u8; 3],
    hi: [u8; 3],
    op: u8,
}

const fn op(face: u8, lo: [u8; 3], hi: [u8; 3], op: u8) -> Op {
    Op { face, lo, hi, op }
}

/// v1.0 gap track 6f: one face of a Java model drawn whole from the jar's
/// element layout (bars, hoppers, end rods, lanterns): the face, its flat rect in
/// sixteenths, the symmetry (`JAVA_UV_M`'s index) and whole-texel offset
/// taking the planar UVs to Java's, its texture slot (the model's texture
/// variables in the order [`model_layer`] reads them), its cullface turned
/// with the model (a face index, 6 for none) and whether it is one of
/// Java's planes just inside the cell's edge (0.001 or 15.999) facing into
/// the cell. Such faces are detail quads with plane code 29, lit flat (see
/// [`crate::mesh`]): every one of these models is drawn without ambient
/// occlusion in Java, by its `ambientocclusion` or its light emission.
#[derive(Clone, Copy, Debug)]
pub(super) struct ModelFace {
    pub(super) face: u8,
    pub(super) lo: [u8; 3],
    pub(super) hi: [u8; 3],
    pub(super) sym: u8,
    pub(super) offset: [u8; 2],
    pub(super) tex: u8,
    pub(super) cull: u8,
    pub(super) inset: bool,
}

#[allow(clippy::too_many_arguments)]
const fn mf(face: u8, lo: [u8; 3], hi: [u8; 3], sym: u8, offset: [u8; 2], tex: u8, cull: u8, inset: bool) -> ModelFace {
    ModelFace { face, lo, hi, sym, offset, tex, cull, inset }
}

/// v1.0 second gap round R6: one face of a Java block model baked as
/// `FaceBakery.bakeQuad` bakes it (`tools/extract_java_model_uvs.py`), for
/// the models the 12-byte detail quad can't describe: faces turned by
/// their element's `rotation` (22.5 or 45 degrees, rescaled or not),
/// coordinates off the sixteenth grid, and texel offsets on faces Java
/// draws with ambient occlusion. Vertices in `FaceInfo` order (rewound to
/// the quad's direction as Java rewinds them), counter-clockwise seen from
/// the front, in 1/4096 block; UVs in 1/4096 of the texture; `dir` the
/// game face of Java's quad direction (`calculateFacing`), `shade` the
/// face its brightness comes from (`shade_direction_override`, unturned,
/// as Java keeps it), `cull` the turned cullface (6 for none), `tex` the
/// family's texture slot and `flags` bit 0 for a face turned by its
/// element (drawn in the double-sided pass, culled by the shader) and bit 1
/// for a model with `ambientocclusion: false`. The renderer uploads every
/// face once ([`gpu_words`]); a quad names its face by index (detail plane
/// code 30, see [`crate::mesh`]).
#[derive(Clone, Copy, Debug)]
pub(crate) struct JFace {
    pub(crate) pos: [[i16; 3]; 4],
    pub(crate) uv: [[u16; 2]; 4],
    pub(crate) dir: u8,
    pub(crate) shade: u8,
    pub(crate) cull: u8,
    pub(crate) tex: u8,
    pub(crate) flags: u8,
}

const fn jf(pos: [[i16; 3]; 4], uv: [[u16; 2]; 4], dir: u8, shade: u8, cull: u8, tex: u8, flags: u8) -> JFace {
    JFace { pos, uv, dir, shade, cull, tex, flags }
}

/// The scale of [`JFace`]'s positions and UVs.
pub(crate) const J_UNIT: f32 = 4096.0;

impl JFace {
    /// Whether the face is turned by its element's rotation.
    pub(crate) fn turned(&self) -> bool {
        self.flags & 1 != 0
    }
    /// Whether Java draws the face without ambient occlusion
    /// (`ambientocclusion: false`).
    pub(crate) fn no_ao(&self) -> bool {
        self.flags & 2 != 0
    }
    /// A vertex in blocks.
    pub(crate) fn vertex(&self, k: usize) -> [f32; 3] {
        self.pos[k].map(|c| f32::from(c) / J_UNIT)
    }
    /// A vertex's UV in texture units.
    pub(crate) fn tex_uv(&self, k: usize) -> [f32; 2] {
        self.uv[k].map(|c| f32::from(c) / J_UNIT)
    }
    /// Whether the face lies flat on the cell's edge its direction points
    /// to (its light then comes from the neighbour there).
    pub(crate) fn on_edge(&self) -> bool {
        let d = usize::from(self.dir / 2);
        let edge = if self.dir.is_multiple_of(2) { 4096 } else { 0 };
        !self.turned() && self.pos.iter().all(|p| p[d] == edge)
    }
}

include!("java_uv_tables.rs");

/// v1.0 second gap round R6: the u32 words the terrain shader reads a
/// [`JFace`] from (`chunk.wgsl`'s `model_faces`), 12 a face: per vertex
/// x and y (i16 pair), z and u, v and (on the first vertex) the shade face.
pub fn gpu_words() -> Vec<u32> {
    let mut out = Vec::with_capacity(JAVA_FACES.len() * 12);
    for f in &JAVA_FACES {
        for k in 0..4 {
            let [x, y, z] = f.pos[k].map(|c| u32::from(c as u16));
            let [u, v] = f.uv[k].map(u32::from);
            out.push(x | y << 16);
            out.push(z | u << 16);
            out.push(v | if k == 0 { u32::from(f.shade) << 16 } else { 0 });
        }
    }
    out
}

/// v1.0 second gap round R6: a block drawn (in whole or in part) from
/// Java's baked faces: the face indices of its row and how to find each
/// slot's texture layer.
#[derive(Clone, Copy)]
pub(super) struct JModel {
    pub(super) faces: &'static [u16],
    pub(super) kind: JKind,
}

/// Which family a [`JModel`] is, for [`JModel::layer`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum JKind {
    Glow,
    LanternHandle,
}

/// v1.0 second gap round R6: the baked faces of `b` (canonical), if the
/// game draws any of its model from them. `neighbour` gives the
/// (canonical) block beside it each way.
pub(super) fn java_model(b: Block, neighbour: impl Fn(Facing) -> Block) -> Option<JModel> {
    use crate::world::redstone_blocks::{Component, component};
    let _ = &neighbour;
    match component(b) {
        Some(Component::Repeater { facing, delay, on: true }) => {
            let java = facing.clockwise().clockwise();
            return Some(JModel {
                faces: J_REPEATER_GLOWS[facing_index(java) * 4 + usize::from(delay - 1)],
                kind: JKind::Glow,
            });
        }
        Some(Component::Comparator { facing, subtract, on }) if on || subtract => {
            let java = facing.clockwise().clockwise();
            let faces = if on {
                J_COMPARATOR_GLOWS[facing_index(java) * 2 + usize::from(subtract)]
            } else {
                J_COMPARATOR_SUBTRACT_GLOWS[facing_index(java)]
            };
            return Some(JModel { faces, kind: JKind::Glow });
        }
        _ => {}
    }
    if let Some(hanging) = lantern_hanging(b) {
        return Some(JModel { faces: J_LANTERN_HANDLES[usize::from(hanging)], kind: JKind::LanternHandle });
    }
    None
}

impl JModel {
    /// Whether the baked faces are the block's whole model (its boxes not
    /// drawn), rather than the parts other tables leave out.
    pub(super) fn replaces(&self) -> bool {
        !matches!(self.kind, JKind::Glow | JKind::LanternHandle)
    }
    /// Whether the faces need the alpha test even when the block's are
    /// drawn opaque.
    pub(super) fn cutout(&self) -> bool {
        matches!(self.kind, JKind::Glow | JKind::LanternHandle)
    }
    /// Whether the faces are lit flat whatever the model says (Java draws
    /// the lit diode's and lantern's planes without ambient occlusion:
    /// the diodes' models by `ambientocclusion: false`, the lantern by its
    /// light).
    pub(super) fn flat(&self) -> bool {
        matches!(self.kind, JKind::Glow | JKind::LanternHandle)
    }
    /// The texture layer of slot `tex` on `b`, given the layer its face
    /// would use (`layer`).
    pub(super) fn layer(&self, b: Block, tex: u8, layer: u32) -> u32 {
        match self.kind {
            // The diode's glow planes: the lit torch's layer.
            JKind::Glow => model_layer(b, tex, layer),
            JKind::LanternHandle => layer,
        }
    }
}

/// v1.0 second gap round R6: a baked face by its index.
pub(super) fn jface(id: u16) -> &'static JFace {
    &JAVA_FACES[usize::from(id)]
}

/// v1.0 gap track 6f: whether `b` (canonical) is iron or copper bars, whose
/// mesh is Java's `template_bars_*` layout ([`BARS`]) rather than boxes.
pub(super) fn is_bars(b: Block) -> bool {
    matches!(b.shaped(), Some(Shaped::Pane)) && !b.is_glass_pane()
}

/// v1.0 gap track 6f: the faces of Java's model for `b` (canonical), with
/// a bars block's sides joined as `joined` says, when the game draws its
/// whole layout from the jar ([`ModelFace`]): iron and copper bars
/// (`template_bars_*`), hoppers (`hopper`, `hopper_side`), end rods
/// (`end_rod`) and lanterns (`template_lantern`, `template_hanging_lantern`,
/// without the handle's turned planes, which the game's quads can't draw).
///
/// v1.0 final F10: also repeaters (`repeater_*tick*`, locked when a powered
/// repeater or comparator points into either side, as Java's `locked`
/// state is kept), comparators (`comparator*`) and cocoa
/// (`cocoa_stage*`) and cauldrons' bodies (`cauldron`, the game drawing
/// the contents' plane itself), all `ambientocclusion: false` in the jar; the glow
/// planes round a lit diode's torches sit on half sixteenths and are left
/// out. `neighbour` gives the (canonical) block beside `b` each way.
pub(super) fn model_faces(b: Block, neighbour: impl Fn(Facing) -> Block) -> Option<&'static [ModelFace]> {
    use crate::world::redstone_blocks::{Component, component};
    if is_bars(b) {
        let bits = [Facing::North, Facing::East, Facing::South, Facing::West]
            .into_iter()
            .enumerate()
            .fold(0, |acc, (i, f)| acc | usize::from(crate::world::shape::pane_connects_on(neighbour(f), f)) << i);
        return Some(BARS[bits]);
    }
    match component(b) {
        // The game's facing is the output side; Java's the input, opposite.
        Some(Component::Repeater { facing, delay, on }) => {
            let java = facing.clockwise().clockwise();
            let locked = [facing.clockwise(), facing.counter_clockwise()].into_iter().any(|side| {
                // `RepeaterBlock.isLocked`: a powered diode beside it whose
                // output points into it (its facing away from that side).
                matches!(component(neighbour(side)),
                    Some(Component::Repeater { facing: f, on: true, .. } | Component::Comparator { facing: f, on: true, .. })
                        if f == side.clockwise().clockwise())
            });
            let row = facing_index(java) * 16 + usize::from(delay - 1) * 4 + usize::from(locked) * 2 + usize::from(on);
            return Some(REPEATERS[row]);
        }
        Some(Component::Comparator { facing, subtract, on }) => {
            let java = facing.clockwise().clockwise();
            return Some(COMPARATORS[facing_index(java) * 4 + usize::from(subtract) * 2 + usize::from(on)]);
        }
        _ => {}
    }
    if crate::world::utilities::cauldron_of(b).is_some() {
        return Some(CAULDRONS[0]);
    }
    if let Some((age, log)) = crate::world::overworld_blocks::cocoa_of(b) {
        // Java's facing is the log's side, as the game's.
        return Some(COCOA[facing_index(log) * 3 + usize::from(age.min(2))]);
    }
    if let Some(crate::world::redstone_blocks::Component::Hopper { facing, .. }) =
        crate::world::redstone_blocks::component(b)
    {
        // Rows: down, north, south, east, west; the game's facing 4 is down.
        let row = match facing {
            4 => 0,
            f => match Facing::ALL[usize::from(f)] {
                Facing::North => 1,
                Facing::South => 2,
                Facing::East => 3,
                Facing::West => 4,
            },
        };
        return Some(HOPPERS[row]);
    }
    if let Some(dir) = crate::world::end_blocks::rod_facing(b) {
        return Some(END_RODS[dir as usize]);
    }
    if let Some(hanging) = lantern_hanging(b) {
        return Some(LANTERNS[usize::from(hanging)]);
    }
    None
}

/// v1.0 gap track 6f: whether a lantern (iron, soul or copper) hangs;
/// `None` for anything else.
pub(super) fn lantern_hanging(b: Block) -> Option<bool> {
    if let Some(l) = crate::world::mount_states::lantern_of(b) {
        return Some(l.hanging);
    }
    match crate::world::copper::state(b) {
        Some(c) if c.family == crate::world::copper::Family::Lantern => Some(c.local >= 2),
        _ => None,
    }
}

/// v1.0 gap track 6f: the texture layer of a [`ModelFace`]'s slot on `b`,
/// given the layer the block's face would use (`layer`): the bars' `#bars`
/// and `#edge` are both the bars texture; a hopper's `#side`, `#top` and
/// `#inside` are its outside, rim and inside textures; an end rod's one
/// texture is the rod's layer, drawn in Java's `end_rod` layout; a
/// lantern's its own layer, drawn in Java's lantern layout.
///
/// v1.0 final F10: a repeater's or comparator's `#slab` is smooth stone,
/// `#top` its own top (Java's `repeater`, `repeater_on`, `comparator` and
/// `comparator_on`, redrawn in Java's layout), `#unlit` and `#lit` the
/// redstone torch's off and on layers and `#lock` bedrock; cocoa's one
/// texture is its age's layer.
pub(super) fn model_layer(b: Block, tex: u8, layer: u32) -> u32 {
    use crate::content::item_models as im;
    use crate::world::block::tex as t;
    use crate::world::redstone_blocks::{Component, component};
    if is_bars(b) {
        return layer;
    }
    let diode = match component(b) {
        Some(Component::Repeater { on, .. }) => Some(if on { im::REPEATER_TOP_ON } else { im::REPEATER_TOP }),
        Some(Component::Comparator { on, .. }) => Some(if on { im::COMPARATOR_TOP_ON } else { im::COMPARATOR_TOP }),
        _ => None,
    };
    if let Some(top) = diode {
        return u32::from(match tex {
            0 => t::SMOOTH_STONE,
            1 => top,
            2 => REDSTONE_TORCH_OFF,
            3 => REDSTONE_TORCH_ON,
            _ => t::BEDROCK,
        });
    }
    if crate::world::overworld_blocks::cocoa_of(b).is_some() {
        return layer;
    }
    if crate::world::utilities::cauldron_of(b).is_some() {
        // `#side`, `#top` (the rim), `#bottom`; `#inside` (Java's
        // `cauldron_inner`, which the game has no layer for) the top's
        // middle, as the game drew the floor before.
        use crate::world::utilities::t as u;
        return u32::from(
            [u::CAULDRON_SIDE, u::CAULDRON_TOP, u::CAULDRON_BOTTOM, u::CAULDRON_TOP][usize::from(tex.min(3))],
        );
    }
    if crate::world::end_blocks::is_end_rod(b) {
        return u32::from(crate::world::end_blocks::ROD_LAYER);
    }
    match tex {
        1 => u32::from(crate::content::item_models::HOPPER_TOP),
        2 => u32::from(crate::content::item_models::HOPPER_INSIDE),
        _ => layer,
    }
}

/// The redstone torch's lit and unlit layers (`redstone_blocks::registry`).
const REDSTONE_TORCH_ON: u16 = 1116;
const REDSTONE_TORCH_OFF: u16 = 1117;

/// The op's symmetry, `JAVA_UV_M`'s index.
pub(super) const fn symmetry(op: u8) -> u32 {
    (op & 7) as u32
}
/// The op's offset, `JAVA_UV_OFFSET`'s index.
pub(super) const fn offset(op: u8) -> u32 {
    (op >> 3 & 7) as u32
}
/// Whether the op's face lies on the cell's edge.
pub(super) const fn on_edge(op: u8) -> bool {
    op & 64 != 0
}

/// Java's facing index in the tables (south, north, east, west).
pub(super) fn facing_index(f: Facing) -> usize {
    match f {
        Facing::South => 0,
        Facing::North => 1,
        Facing::East => 2,
        Facing::West => 3,
    }
}

/// The door's row of [`DOORS`]: Java's facing (the game's facing is its
/// opposite, see `shape::open_door_side`), half, hinge and open. An upper
/// half reads its facing, open state and hinge from the lower half below.
fn door_row(b: Block, below: Block) -> Option<usize> {
    let Some(Shaped::Door { facing, open, upper }) = b.shaped() else { return None };
    let (facing, open, hinge_right) = if upper {
        let (facing, open) = match below.shaped() {
            Some(Shaped::Door { facing, open, upper: false }) => (facing, open),
            _ => (facing, open),
        };
        (facing, open, crate::world::mount_states::is_right_hinge(below))
    } else {
        (facing, open, crate::world::mount_states::is_right_hinge(b))
    };
    let java = facing.clockwise().clockwise();
    Some(facing_index(java) * 8 + usize::from(upper) * 4 + usize::from(hinge_right) * 2 + usize::from(open))
}

/// Java's wood trapdoors whose models turn with their facing
/// (`template_orientable_trapdoor_*`); oak, dark oak, iron and copper
/// trapdoors use `template_trapdoor_*`, whose closed models don't turn.
pub(super) fn orientable_trapdoor(b: Block) -> bool {
    const ORIENTABLE: [&str; 11] = [
        "acacia", "bamboo", "birch", "cherry", "crimson", "jungle", "mangrove", "pale oak", "poplar", "spruce",
        "warped",
    ];
    let name = b.canonical().name();
    ORIENTABLE.iter().any(|w| name.strip_prefix(w).is_some_and(|rest| rest.starts_with(' ')))
}

/// The trapdoor's table and row: Java's facing (the game's), half, open.
fn trapdoor_row(b: Block) -> Option<(&'static [&'static [Op]; 16], usize)> {
    let Some(crate::world::redstone_blocks::Component::Trapdoor { facing, open, top, .. }) =
        crate::world::redstone_blocks::component(b)
    else {
        return None;
    };
    let table = if orientable_trapdoor(b) { &ORIENTABLE_TRAPDOORS } else { &TRAPDOORS };
    Some((table, facing_index(facing) * 4 + usize::from(top) * 2 + usize::from(open)))
}

/// The Java UV op of the face `face` (0 +X .. 5 -Z) of `b` covering the
/// box rectangle `lo`..`hi` (sixteenths, flat on the face's axis); 0 (the
/// default UVs) for any face Java's model maps by default. `below` is the
/// block under `b` (a door's upper half reads it).
pub(super) fn face_op(b: Block, below: Block, face: usize, lo: [u8; 3], hi: [u8; 3]) -> u8 {
    let ops: &[Op] = if let Some(row) = door_row(b, below) {
        DOORS[row]
    } else if let Some((table, row)) = trapdoor_row(b) {
        table[row]
    } else if b.canonical().is_glass_pane() {
        &PANES
    } else {
        return 0;
    };
    ops.iter().find(|o| usize::from(o.face) == face && o.lo == lo && o.hi == hi).map_or(0, |o| o.op)
}

/// v1.0 gap track 6f: the Java UV transform (symmetry and texel offset)
/// of a face of `b`'s item model, `None` for the default UVs. A trapdoor's
/// item is the unturned `*_trapdoor_bottom` block model (the blockstate's
/// north-facing, bottom, closed row, whatever the item's state); an end
/// rod's the unturned `end_rod` (facing up). Door and pane items are flat
/// sprites.
pub(super) fn item_face_transform(b: Block, face: usize, lo: [u8; 3], hi: [u8; 3]) -> Option<(u32, [f32; 2])> {
    if let Some((table, _)) = trapdoor_row(b) {
        let row = facing_index(Facing::North) * 4;
        let op = table[row].iter().find(|o| usize::from(o.face) == face && o.lo == lo && o.hi == hi)?.op;
        let o = OFFSET[offset(op) as usize];
        return Some((symmetry(op), o));
    }
    if crate::world::end_blocks::is_end_rod(b) {
        let up = crate::world::end_blocks::Dir::Up as usize;
        let f = END_RODS[up].iter().find(|m| usize::from(m.face) == face && m.lo == lo && m.hi == hi)?;
        return Some((u32::from(f.sym), f.offset.map(f32::from)));
    }
    None
}

/// The shader's `JAVA_UV_M` rows (identity, mirror u, mirror v, half turn,
/// transpose, the quarter turns, anti-transpose).
const M: [[f32; 4]; 8] = [
    [1., 0., 0., 1.],
    [-1., 0., 0., 1.],
    [1., 0., 0., -1.],
    [-1., 0., 0., -1.],
    [0., 1., 1., 0.],
    [0., -1., 1., 0.],
    [0., 1., -1., 0.],
    [0., -1., -1., 0.],
];
/// The shader's `JAVA_UV_OFFSET` texels.
const OFFSET: [[f32; 2]; 8] = [[0., 0.], [3., 0.], [13., 0.], [0., 3.], [0., 13.], [0., 7.], [0., 9.], [1., 0.]];

/// v1.0 gap track 6f: a symmetry and texel offset applied to a planar UV
/// (block units), as the shader's `java_uv` does.
pub(super) fn apply(sym: u32, offset: [f32; 2], uv: [f32; 2]) -> [f32; 2] {
    let [a, b, c, d] = M[sym as usize];
    [a * uv[0] + b * uv[1] + offset[0] / 16.0, c * uv[0] + d * uv[1] + offset[1] / 16.0]
}

/// Whether `b` is one of the families [`face_op`] maps.
pub(super) fn has_ops(b: Block) -> bool {
    b.is_door()
        || matches!(
            crate::world::redstone_blocks::component(b),
            Some(crate::world::redstone_blocks::Component::Trapdoor { .. })
        )
        || b.canonical().is_glass_pane()
}
