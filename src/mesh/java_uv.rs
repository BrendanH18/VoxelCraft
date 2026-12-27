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
    /// v1.12 Track 7: an inset face a tenth of a pixel in (Java's 0.1 and
    /// 15.9, depth codes 19 and 20) rather than a thousandth of a block.
    pub(super) tenth: bool,
    /// v1.12 Track 7: drawn in the opaque pass, its texture being solid
    /// (`ChunkSectionLayer.byTransparency` of the quad's sprite region).
    pub(super) solid: bool,
}

#[allow(clippy::too_many_arguments)]
const fn mf(face: u8, lo: [u8; 3], hi: [u8; 3], sym: u8, offset: [u8; 2], tex: u8, cull: u8, inset: bool) -> ModelFace {
    ModelFace { face, lo, hi, sym, offset, tex, cull, inset, tenth: false, solid: false }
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
    Anvil,
    Grindstone,
    Lectern,
    Stonecutter,
    /// The bell's frame (`bell_floor`); its body stays the game's boxes.
    Bell,
    /// v1.2 Track 6: a hung bell's frame (`bell_ceiling`, `bell_wall`,
    /// `bell_between_walls`), standing in for its one bar box.
    BellHung,
    LightningRod {
        stage: u8,
        on: bool,
    },
    Chain {
        layer: u16,
    },
    Campfire {
        soul: bool,
    },
    Candle {
        colour: u8,
        lit: bool,
    },
    CandleCake {
        colour: u8,
        lit: bool,
    },
    BrewingStand,
    Stem {
        age: u8,
    },
    AttachedStem,
    Crop,
    FlowerPot,
    PottedCross {
        plant: u16,
    },
    Piston {
        sticky: bool,
    },
    PistonHead {
        sticky: bool,
    },
    Observer {
        on: bool,
    },
    /// The cauldron's body; its contents stay the game's last box.
    Cauldron,
    /// One texture, the block's own (fence gates, buttons).
    Plain,
    Lever,
    /// v1.0 second gap round R6b: a bed's half (`template_bed_head`,
    /// `template_bed_foot`), with its colour's textures.
    Bed {
        colour: u8,
        head: bool,
    },
    /// UX-01's explicit-UV families (R6b).
    Scaffolding,
    EndPortalFrame,
    Daylight,
    DragonEgg,
    HeavyCore,
    Composter,
    SeaPickle,
    TurtleEgg,
    TripwireHook,
    Tripwire,
    BigDripleaf,
    DripleafStem,
    SmallDripleaf,
    Propagule,
    SnifferEgg,
    /// The vine's plane, in the cell's (foliage-tinted) layer.
    Vine,
    Crafter {
        triggered: bool,
        crafting: bool,
    },
    Vault,
    /// v1.2 Track 6: a wall torch (`template_torch_wall`, the redstone
    /// one's `template_redstone_torch_wall` and `template_torch_wall_unlit`),
    /// tilted 22.5 degrees; its one texture is the block's own.
    WallTorch,
    /// v1.14 Track 1: a torch, soul torch or copper torch on the floor
    /// (`template_torch`), in the block's own texture.
    Torch,
    /// v1.14 Track 1: pink petals and wildflowers (`flowerbed_1` to
    /// `flowerbed_4`): the full bed's texture, of which the model draws a
    /// quadrant for each segment, over green stems.
    FlowerBed {
        bed: u16,
        stem: u16,
    },
    /// v1.14 Track 1: leaf litter (`template_leaf_litter_1` to `_4`), the
    /// full bed's texture likewise.
    LeafLitter,
    /// v1.14, after its tracks: a cactus of any age, its sides a pixel in.
    Cactus,
    /// And a monster or trial spawner, whose far bars show from inside.
    Cage,
}

/// v1.0 second gap round R6: the cross-shaped blocks drawn from baked
/// faces instead (stems and crops), meshed with the shaped blocks.
pub(super) fn cross_model(b: Block) -> bool {
    // Id ranges only: the mesher asks this of every plant cell.
    // `Block::crop`'s wheat, carrots and potatoes; stems and beetroots.
    matches!(b.0, 59..=66 | 522..=537) || crate::world::crops::owns(b.0) || cross_family(b) || standing_torch(b)
}

/// v1.14 Track 1: the torches that stand on the floor and draw Java's
/// `template_torch` (the redstone torch has models of its own).
fn standing_torch(b: Block) -> bool {
    b == Block::TORCH
        || b == crate::world::nether_biome_blocks::SOUL_TORCH
        || crate::world::copper::is_standing_torch(b)
}

/// v1.0 second gap round R6b: the cross-kind blocks of UX-01's families
/// (dripleaf stems, small dripleaves, sea pickles, mangrove propagules),
/// by id range; R6c: the turned stems and small dripleaves.
pub(super) fn cross_family(b: Block) -> bool {
    matches!(b.0, 1951..=1953 | 1965..=1968 | 2015 | 2160..=2164 | 14211..=14213 | 14302..=14316)
}

/// v1.0 second gap round R6b: [`java_model`] for the cell's stored block
/// `raw` at world position `pos`: the families whose model depends on the
/// block's water (sea pickles: `dead_sea_pickle` out of water) or on Java's
/// random variant for the position (sea pickles' and turtle eggs' turns,
/// [`super::variants::pick`]) first.
pub(super) fn java_model_at(raw: Block, pos: [i32; 3], neighbour: impl Fn(Facing) -> Block) -> Option<JModel> {
    use crate::world::overworld_blocks as ob;
    let b = raw.canonical();
    let turn = || super::variants::pick(pos[0], pos[1], pos[2], 4) as usize;
    if let Some(n) = ob::pickle_count(b) {
        let alive = raw.is_waterlogged();
        let row = (usize::from(n - 1) * 2 + usize::from(alive)) * 4 + turn();
        return Some(JModel { faces: J_SEA_PICKLES[row], kind: JKind::SeaPickle });
    }
    if let (Some(n), Some(stage)) = (ob::egg_count(b), ob::egg_stage(b)) {
        let row = (usize::from(n - 1) * 3 + usize::from(stage.min(2))) * 4 + turn();
        return Some(JModel { faces: J_TURTLE_EGGS[row], kind: JKind::TurtleEgg });
    }
    java_model(b, neighbour, false)
}

/// v1.0 second gap round R6: the full cubes drawn from baked faces instead
/// (pistons and observers, whose side faces turn with their facing in
/// Java's models), meshed with the shaped blocks.
pub(super) fn cube_model(b: Block) -> bool {
    // Id ranges only (`redstone_blocks::component`'s retracted pistons and
    // sticky pistons, and observers): the mesher asks this of every
    // opaque cell it draws.
    matches!(b.0, 1329..=1334 | 1341..=1346 | 1365..=1376) || crate::world::crafter::owns(b.0)
}

/// v1.0 second gap round R6b: the cutout blocks drawn from baked faces
/// (beds, vaults, v1.14 Track 1's petals and leaf litter, cacti and
/// spawners), meshed with the shaped blocks (by id range: the mesher asks
/// this of every cutout cell).
pub(super) fn cutout_model(b: Block) -> bool {
    bed_model(b)
        || (crate::world::trial::VAULT_FIRST..=crate::world::trial::VAULT_LAST).contains(&b.0)
        || crate::world::petals::state(b).is_some()
        || crate::world::growth_states::cactus_age(b).is_some()
        || b == Block::SPAWNER
        || trial_spawner(b)
}

fn trial_spawner(b: Block) -> bool {
    (crate::world::trial::SPAWNER_FIRST..=crate::world::trial::SPAWNER_LAST).contains(&b.0)
}

/// v1.0 second gap round R6b: beds, drawn from Java's baked models instead
/// of the low box (by id range: the mesher asks this of every cutout cell).
pub(super) fn bed_model(b: Block) -> bool {
    matches!(b.0, 98 | 99 | 592..=619 | 622..=623) || crate::world::bed_facing::owns(b.0)
}

/// Java's six-way rows (down, up, north, south, west, east) of the game's
/// redstone facing (`redstone_blocks::direction`: the four horizontal
/// facings, then up and down).
fn six_way(facing: u8) -> usize {
    match facing {
        4 => 1,
        5 => 0,
        f => match Facing::ALL[usize::from(f)] {
            Facing::North => 2,
            Facing::South => 3,
            Facing::West => 4,
            Facing::East => 5,
        },
    }
}

/// v1.0 second gap round R6: the baked faces of `b` (canonical), if the
/// game draws any of its model from them. `neighbour` gives the
/// (canonical) block beside it each way. Only the moving block renderer
/// can request a short piston head.
pub(super) fn java_model(b: Block, neighbour: impl Fn(Facing) -> Block, short_head: bool) -> Option<JModel> {
    use crate::world::redstone_blocks::{Component, component};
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
    // v1.0 second gap round R6b: beds. The game keeps no facing in a bed's
    // state; Java's facing points from the foot to the head, so it is the
    // way to the other half (a lone half faces north).
    if bed_model(b)
        && let Some(colour) = b.bed_color()
    {
        let head = b.is_bed_head();
        // v1.2 Track 8: a bed with its facing stored draws it; the
        // original states face their other half.
        let partner = |n: Block| n.bed_color() == Some(colour) && n.is_bed_head() != head;
        let facing = crate::world::bed_facing::facing(b).unwrap_or_else(|| {
            Facing::ALL
                .into_iter()
                .find(|&f| partner(neighbour(if head { f.opposite() } else { f })))
                .unwrap_or(Facing::North)
        });
        return Some(JModel {
            faces: J_BEDS[usize::from(head) * 4 + facing_index(facing)],
            kind: JKind::Bed { colour: colour as u8, head },
        });
    }
    if let Some(jm) = ux01_family(b, &neighbour) {
        return Some(jm);
    }
    if let Some(hanging) = lantern_hanging(b) {
        return Some(JModel { faces: J_LANTERN_HANDLES[usize::from(hanging)], kind: JKind::LanternHandle });
    }
    let m = |faces: &'static [u16], kind| Some(JModel { faces, kind });
    // Fence gates: Java's facing is the side the gate opens away from, the
    // game's the side it opens toward; `in_wall` when walls stand on both
    // of its sides (`FenceGateBlock.isWall`, either side here).
    if let Some(Shaped::Gate { facing, open }) = b.shaped() {
        let java = facing.opposite();
        let wall = |f: Facing| matches!(neighbour(f).shaped(), Some(Shaped::Wall));
        let in_wall = wall(java.clockwise()) || wall(java.counter_clockwise());
        return m(J_FENCE_GATES[facing_index(java) * 4 + usize::from(in_wall) * 2 + usize::from(open)], JKind::Plain);
    }
    let attach = |mount: u8| {
        use crate::world::mount_states::{AttachFace, mount_attach};
        let (face, facing) = mount_attach(mount);
        let f = match face {
            AttachFace::Floor => 0,
            AttachFace::Wall => 1,
            AttachFace::Ceiling => 2,
        };
        f * 8 + facing_index(facing) * 2
    };
    // v1.2 Track 6 (BLD-01c): wall torches lean 22.5 degrees off the wall.
    // The game's facing is Java's (away from the wall).
    // v1.14 Track 1: torches and soul torches too.
    if let Some(facing) = crate::world::copper::wall_torch_facing(b)
        .or_else(|| crate::world::wall_torches::state(b).map(|(_, facing)| facing))
    {
        return m(J_WALL_TORCHES[facing_index(facing)], JKind::WallTorch);
    }
    if let Some(Component::Torch { mount: mount @ 1..=4, lit }) = component(b) {
        let facing = Facing::ALL[usize::from(mount - 1)];
        return m(J_REDSTONE_WALL_TORCHES[facing_index(facing) * 2 + usize::from(lit)], JKind::WallTorch);
    }
    if standing_torch(b) {
        return m(J_TORCHES[0], JKind::Torch);
    }
    if crate::world::growth_states::cactus_age(b).is_some() {
        return m(J_CACTI[0], JKind::Cactus);
    }
    if b == Block::SPAWNER {
        return m(J_SPAWNERS[0], JKind::Cage);
    }
    if trial_spawner(b) {
        return m(J_TRIAL_SPAWNERS[0], JKind::Cage);
    }
    if let Some(p) = crate::world::petals::state(b) {
        use crate::world::{biome_plants as bp, overworld_blocks as ob, turned_blocks::t};
        let row = facing_index(p.facing) * 4 + usize::from(p.amount) - 1;
        return match p.family {
            bp::LEAF_LITTER => m(J_LEAF_LITTER[row], JKind::LeafLitter),
            bp::WILDFLOWERS => {
                m(J_FLOWERBEDS[row], JKind::FlowerBed { bed: bp::t::WILDFLOWERS + 3, stem: t::WILDFLOWERS_STEM })
            }
            _ => m(J_FLOWERBEDS[row], JKind::FlowerBed { bed: ob::t::PINK_PETALS, stem: t::PINK_PETALS_STEM }),
        };
    }
    match component(b) {
        Some(Component::Button { mount, on, .. }) => {
            return m(J_BUTTONS[attach(mount) + usize::from(on)], JKind::Plain);
        }
        Some(Component::Lever { mount, on }) => return m(J_LEVERS[attach(mount) + usize::from(on)], JKind::Lever),
        _ => {}
    }
    match component(b) {
        // The game's facing is the platform's (Java's).
        Some(Component::Piston { facing, sticky, extended }) => {
            return m(J_PISTONS[usize::from(extended) * 6 + six_way(facing)], JKind::Piston { sticky });
        }
        Some(Component::PistonHead { facing, sticky }) => {
            let row = six_way(facing) * 2 + usize::from(short_head);
            return m(J_PISTON_HEADS[row], JKind::PistonHead { sticky });
        }
        // The game's facing is the front's (Java's).
        Some(Component::Observer { facing, on }) => return m(J_OBSERVERS[six_way(facing)], JKind::Observer { on }),
        _ => {}
    }
    // Anvils: Java's four facings (v1.0 second gap round R6b's states;
    // the older states are the south and east ones).
    if let Some((_, facing)) = crate::world::model_states::anvil(b) {
        return m(J_ANVILS[facing_index(facing)], JKind::Anvil);
    }
    if let Some((face, facing)) = crate::world::mount_states::grindstone_state(b.0) {
        use crate::world::mount_states::AttachFace;
        let f = match face {
            AttachFace::Floor => 0,
            AttachFace::Wall => 1,
            AttachFace::Ceiling => 2,
        };
        return m(J_GRINDSTONES[f * 4 + facing_index(facing)], JKind::Grindstone);
    }
    if let Some((facing, _, _)) = crate::world::workstations::lectern(b.0) {
        return m(J_LECTERNS[facing_index(facing)], JKind::Lectern);
    }
    // v1.2 Track 6 (BLD-05c): hung bells; rows attachment (floor, ceiling,
    // single wall, double wall) * 4 + facing.
    if let Some((attach, facing)) = crate::world::bell_states::decode(b)
        && attach != crate::world::bell_states::Attach::Floor
    {
        return m(J_BELLS[attach as usize * 4 + facing_index(facing)], JKind::BellHung);
    }
    if let Some((base, facing)) = crate::world::village_blocks::oriented(b.0) {
        if base == Block::STONECUTTER {
            return m(J_STONECUTTERS[facing_index(facing)], JKind::Stonecutter);
        }
        // The game's bells stand on the floor (`attachment=floor`).
        if base == Block::BELL {
            return m(J_BELLS[facing_index(facing)], JKind::Bell);
        }
    }
    if let Some(c) = crate::world::copper::state(b) {
        use crate::world::copper::Family;
        match c.family {
            Family::Rod => {
                // Local: up, down, then the four facings; powered from 12.
                let row = match c.local % 6 {
                    0 => 1,
                    1 => 0,
                    i => match Facing::ALL[usize::from(i - 2)] {
                        Facing::North => 2,
                        Facing::South => 3,
                        Facing::West => 4,
                        Facing::East => 5,
                    },
                };
                return m(J_LIGHTNING_RODS[row], JKind::LightningRod { stage: c.stage as u8, on: c.local >= 12 });
            }
            Family::Chain => {
                let layer = crate::content::model_art::COPPER_CHAIN + c.stage as u16;
                return m(J_CHAINS[chain_row(c.local % 3)], JKind::Chain { layer });
            }
            _ => {}
        }
    }
    if let Some(crate::world::block::Shaped::Chain(axis)) = b.shaped() {
        return m(J_CHAINS[chain_row(u16::from(axis))], JKind::Chain { layer: crate::content::model_art::CHAIN });
    }
    if let Some(c) = crate::world::utilities::campfire_of(b) {
        return m(J_CAMPFIRES[facing_index(c.facing) * 2 + usize::from(c.lit)], JKind::Campfire { soul: c.soul });
    }
    if let Some(c) = crate::world::colour_blocks::candle::decode(b.0) {
        return m(J_CANDLES[usize::from(c.candles - 1)], JKind::Candle { colour: c.colour, lit: c.lit });
    }
    if let Some((colour, lit)) = crate::world::colour_blocks::candle::decode_cake(b.0) {
        return m(J_CANDLE_CAKES[0], JKind::CandleCake { colour, lit });
    }
    if crate::world::utilities::cauldron_of(b).is_some() {
        return m(J_CAULDRONS[0], JKind::Cauldron);
    }
    // Row = `has_bottle_0` | `has_bottle_1` << 1 | `has_bottle_2` << 2
    // (v1.0 second gap round R6b's states).
    if let Some(bits) = crate::world::model_states::bottles(b) {
        return m(J_BREWING_STANDS[usize::from(bits)], JKind::BrewingStand);
    }
    if let Some((_, age, attached)) = crate::world::crops::stem(b) {
        return match attached {
            Some(facing) => m(J_ATTACHED_STEMS[facing_index(facing)], JKind::AttachedStem),
            None => m(J_STEMS[usize::from(age.min(7))], JKind::Stem { age }),
        };
    }
    if b.as_crop().is_some() {
        return m(J_CROPS[0], JKind::Crop);
    }
    if crate::world::utilities::is_pot(b) {
        return match crate::world::utilities::potted_plant(b) {
            None => m(J_FLOWER_POTS[0], JKind::FlowerPot),
            Some(plant) if plant.kind() == crate::world::block::RenderKind::Cross => {
                m(J_POTTED_CROSSES[0], JKind::PottedCross { plant: plant.0 })
            }
            Some(_) => None,
        };
    }
    None
}

/// v1.0 second gap round R6b: UX-01's explicit-UV families (whose models
/// don't depend on the cell's position or water; see [`java_model_at`]).
fn ux01_family(b: Block, neighbour: &impl Fn(Facing) -> Block) -> Option<JModel> {
    use crate::world::{gadgets, overworld_blocks as ob, utilities};
    let m = |faces: &'static [u16], kind| Some(JModel { faces, kind });
    if let Some((_, bottom, _)) = crate::world::scaffolding::properties(b) {
        return m(J_SCAFFOLDING[usize::from(bottom)], JKind::Scaffolding);
    }
    match b.shaped() {
        // The game's facing is the side toward the placer, as Java's.
        Some(Shaped::Frame { facing, eye }) => {
            return m(J_END_PORTAL_FRAMES[usize::from(eye) * 4 + facing_index(facing)], JKind::EndPortalFrame);
        }
        Some(Shaped::DragonEgg) => return m(J_DRAGON_EGGS[0], JKind::DragonEgg),
        _ => {}
    }
    if let Some(crate::world::redstone_blocks::Component::Daylight { inverted, .. }) =
        crate::world::redstone_blocks::component(b)
    {
        return m(J_DAYLIGHT_DETECTORS[usize::from(inverted)], JKind::Daylight);
    }
    if crate::world::heavy_core::owns(b.0) {
        return m(J_HEAVY_CORES[0], JKind::HeavyCore);
    }
    if let Some(level) = crate::world::composter::level(b) {
        return m(J_COMPOSTERS[usize::from(level.min(8))], JKind::Composter);
    }
    // Hooks: the game's facing points away from the wall, as Java's.
    if let Some((facing, attached, powered)) = gadgets::hook_state(b) {
        let row = facing_index(facing) * 4 + usize::from(attached) * 2 + usize::from(powered);
        return m(J_TRIPWIRE_HOOKS[row], JKind::TripwireHook);
    }
    // String: `TripWireBlock.shouldConnectTo` each way.
    if let Some((_, attached, _)) = gadgets::wire_state(b) {
        let connects = |f: Facing| {
            let n = neighbour(f);
            gadgets::is_tripwire(n) || gadgets::hook_state(n).is_some_and(|(facing, _, _)| facing == f.opposite())
        };
        let bits = usize::from(connects(Facing::North))
            | usize::from(connects(Facing::East)) << 1
            | usize::from(connects(Facing::South)) << 2
            | usize::from(connects(Facing::West)) << 3;
        return m(J_TRIPWIRES[usize::from(attached) * 16 + bits], JKind::Tripwire);
    }
    if let Some((facing, tilt, _)) = utilities::dripleaf_of(b) {
        return m(J_BIG_DRIPLEAVES[facing_index(facing) * 4 + tilt as usize], JKind::BigDripleaf);
    }
    // Stems and small dripleaves keep Java's facing (v1.0 second gap round
    // R6c's states; the older states are the north ones).
    if let Some((facing, _)) = crate::world::model_states::stem_of(b) {
        return m(J_DRIPLEAF_STEMS[facing_index(facing)], JKind::DripleafStem);
    }
    if let Some((facing, upper, _)) = crate::world::model_states::small_dripleaf_of(b) {
        return m(J_SMALL_DRIPLEAVES[facing_index(facing) * 2 + usize::from(upper)], JKind::SmallDripleaf);
    }
    if b == ob::MANGROVE_PROPAGULE {
        return m(J_PROPAGULES[0], JKind::Propagule);
    }
    if let Some(age) = ob::propagule_age(b) {
        return m(J_PROPAGULES[1 + usize::from(age.min(4))], JKind::Propagule);
    }
    if crate::world::sniffer_egg::owns(b.0) {
        let stage = usize::from(b.0 - crate::world::sniffer_egg::EGG.0).min(2);
        return m(J_SNIFFER_EGGS[stage], JKind::SnifferEgg);
    }
    // A vine on one wall: Java's multipart with that side alone; on any
    // other faces (v1.2 Track 8; R7c's ceiling vine included), with those
    // faces (the same rows for one wall).
    if let Some(wall) = ob::vine_wall(b) {
        return m(J_VINES[facing_index(wall)], JKind::Vine);
    }
    if let Some(mask) = crate::world::vines::faces(b) {
        return m(J_VINE_STATES[usize::from(mask)], JKind::Vine);
    }
    if let Some(c) = crate::world::crafter::decode(b) {
        let row = usize::from(c.orientation) * 4 + usize::from(c.triggered) * 2 + usize::from(c.crafting);
        return m(J_CRAFTERS[row], JKind::Crafter { triggered: c.triggered, crafting: c.crafting });
    }
    // Vaults: the game's index is Java's row (facing, state, ominous).
    if let Some(i) = b.0.checked_sub(crate::world::trial::VAULT_FIRST).filter(|&i| i < 32) {
        return m(J_VAULTS[usize::from(i)], JKind::Vault);
    }
    None
}

/// v1.0 second gap round R6: the baked faces of `b`'s item model, for the
/// families whose item is the unturned block model (`items/*.json` naming
/// `block/<name>`): anvils (facing south), grindstones (floor, north),
/// lecterns and stonecutters (north), lightning rods (up), pistons and
/// observers (north), cacti and spawners.
pub(super) fn java_item_model(b: Block) -> Option<JModel> {
    use crate::world::redstone_blocks::{Component, component};
    let jm = java_model(b, |_| Block::AIR, false)?;
    let faces = match jm.kind {
        JKind::Anvil => J_ANVILS[0],
        JKind::Grindstone => J_GRINDSTONES[facing_index(Facing::North)],
        JKind::Lectern => J_LECTERNS[facing_index(Facing::North)],
        JKind::Stonecutter => J_STONECUTTERS[facing_index(Facing::North)],
        JKind::LightningRod { .. } => J_LIGHTNING_RODS[1],
        JKind::Piston { .. } if matches!(component(b), Some(Component::Piston { extended: false, .. })) => J_PISTONS[2],
        JKind::Observer { .. } => J_OBSERVERS[2],
        JKind::Cactus | JKind::Cage => jm.faces,
        JKind::Plain if matches!(b.shaped(), Some(Shaped::Gate { .. })) => J_FENCE_GATES[0],
        _ => return None,
    };
    Some(JModel { faces, ..jm })
}

/// Java's chain rows (x, y, z) of the game's chain axis (0 y, 1 x, 2 z).
fn chain_row(axis: u16) -> usize {
    match axis {
        1 => 0,
        2 => 2,
        _ => 1,
    }
}

impl JModel {
    /// Whether the baked faces are the block's whole model (its boxes not
    /// drawn), rather than the parts other tables leave out.
    pub(super) fn replaces(&self) -> bool {
        !matches!(self.kind, JKind::Glow | JKind::LanternHandle | JKind::Bell | JKind::BellHung | JKind::Cauldron)
    }
    /// Whether the faces need the alpha test even when the block's are
    /// drawn opaque.
    pub(super) fn cutout(&self) -> bool {
        !matches!(
            self.kind,
            JKind::Anvil
                | JKind::Plain
                | JKind::Cauldron
                | JKind::Grindstone
                | JKind::Lectern
                | JKind::Bell
                | JKind::BellHung
                | JKind::Piston { .. }
                | JKind::PistonHead { .. }
                | JKind::Observer { .. }
        )
    }
    /// Whether the faces are lit flat whatever the model says (Java draws
    /// the lit diode's and lantern's planes without ambient occlusion:
    /// the diodes' models by `ambientocclusion: false`, the lantern by its
    /// light).
    pub(super) fn flat(&self) -> bool {
        matches!(self.kind, JKind::Glow | JKind::LanternHandle)
    }
    /// v1.14 Track 1: whether the block's biome colour stays off `face`: a
    /// flower bed's blooms have no `tintindex`, only their stems do.
    pub(super) fn untinted(&self, face: &JFace) -> bool {
        matches!(self.kind, JKind::FlowerBed { .. }) && face.tex == 0
    }
    /// `BlockModelLighter.faceCubic` of a face that isn't on the cell's edge:
    /// a cage's collision box fills its cell, so its inner bars are lit from
    /// the cell they face, as its outer ones are.
    pub(super) fn cubic(&self) -> bool {
        matches!(self.kind, JKind::Cage)
    }
    /// The number of the block's own boxes the baked faces stand in for
    /// when they don't replace them all (the bell's frame: its posts and
    /// bar come first, the body after).
    pub(super) fn boxes_replaced(&self) -> usize {
        match self.kind {
            JKind::Bell => 3,
            // `bell_states::model_boxes`: the bar first.
            JKind::BellHung => 1,
            // `utilities::boxes`: the body's nine boxes, then the contents.
            JKind::Cauldron => 9,
            _ => 0,
        }
    }

    /// The texture layer of `face`'s slot on `b`, given the layer its
    /// direction's face would use (`layer`).
    pub(super) fn layer(&self, b: Block, face: &JFace, layer: u32) -> u32 {
        use crate::content::model_art as a;
        use crate::world::block::tex as t;
        let tex = face.tex;
        let l: u16 = match self.kind {
            // The diode's glow planes: the lit torch's layer.
            JKind::Glow => return model_layer(b, tex, layer),
            JKind::LanternHandle
            | JKind::Crop
            | JKind::Plain
            | JKind::WallTorch
            | JKind::Torch
            // `#bottom`, `#side`, `#top`: its own faces' layers.
            | JKind::Cactus => return layer,
            // `#bottom`, `#side`, `#top` (`#all` is every one of them).
            JKind::Cage => {
                let t = b.info().tex;
                [t[3], t[0], t[2]][usize::from(tex.min(2))]
            }
            // `#flowerbed`, `#stem`.
            JKind::FlowerBed { bed, stem } => [bed, stem][usize::from(tex.min(1))],
            JKind::LeafLitter => crate::world::biome_plants::t::LEAF_LITTER + 3,
            // `#down`, `#up`, `#north` (the head's end), `#south` (the
            // foot's end), `#west`, `#east`.
            JKind::Bed { colour, head } => {
                use crate::content::model_art::{BED_DOWN, BED_HEAD_NORTH, BedFace, bed_layer};
                match tex {
                    0 => BED_DOWN,
                    2 => BED_HEAD_NORTH,
                    1 => bed_layer(colour, head, BedFace::Up),
                    3 => bed_layer(colour, head, BedFace::South),
                    4 => bed_layer(colour, head, BedFace::West),
                    _ => bed_layer(colour, head, BedFace::East),
                }
            }
            // R6b's UX-01 families, slots in the extractor's order.
            JKind::Scaffolding => [t::SCAFFOLD_TOP, a::SCAFFOLD_SIDE, a::SCAFFOLD_BOTTOM][usize::from(tex.min(2))],
            JKind::EndPortalFrame => [t::END_STONE, t::FRAME_TOP, t::FRAME_SIDE, a::FRAME_EYE][usize::from(tex.min(3))],
            JKind::Daylight => [b.info().tex[2], b.info().tex[0]][usize::from(tex.min(1))],
            JKind::DragonEgg => t::DRAGON_EGG,
            JKind::HeavyCore => a::HEAVY_CORE,
            JKind::Composter => {
                let c = Block::COMPOSTER.info().tex;
                [c[3], c[2], c[0], t::COMPOST, t::COMPOST_READY][usize::from(tex.min(4))]
            }
            JKind::SeaPickle => a::SEA_PICKLE,
            JKind::TurtleEgg => a::TURTLE_EGG + u16::from(tex.min(2)),
            JKind::TripwireHook => [a::TRIPWIRE_HOOK, t::PLANKS, a::TRIPWIRE][usize::from(tex.min(2))],
            JKind::Tripwire => a::TRIPWIRE,
            JKind::BigDripleaf => {
                use crate::world::overworld_blocks::t as o;
                [o::BIG_DRIPLEAF_TOP, a::DRIPLEAF_SIDE, a::DRIPLEAF_TIP, o::BIG_DRIPLEAF_STEM][usize::from(tex.min(3))]
            }
            JKind::DripleafStem => crate::world::overworld_blocks::t::BIG_DRIPLEAF_STEM,
            JKind::SmallDripleaf => [
                a::SMALL_DRIPLEAF_STEM_BOTTOM,
                a::SMALL_DRIPLEAF_STEM_TOP,
                a::SMALL_DRIPLEAF_SIDE,
                a::SMALL_DRIPLEAF_LEAF,
            ][usize::from(tex.min(3))],
            JKind::Propagule => {
                [crate::world::overworld_blocks::t::MANGROVE_PROPAGULE, a::PROPAGULE_HANGING][usize::from(tex.min(1))]
            }
            JKind::SnifferEgg => b.info().tex[0],
            JKind::Vine => return layer,
            // `#bottom`, `#top`, `#north` (the front), `#south` (the back),
            // `#west`, `#east`: the model's own textures by state, as
            // `crafter.json` names them (the game's one side texture for
            // both sides).
            JKind::Crafter { triggered, crafting } => crate::world::crafter::java_layer(tex, triggered, crafting),
            // `#front`, `#side`, `#top`, `#bottom`: the state's own layers.
            JKind::Vault => {
                let t = b.info().tex;
                let front = crate::world::trial::vault(b).map_or(t[5], |(facing, _, _)| t[facing.face()]);
                let side = crate::world::trial::vault(b).map_or(t[0], |(facing, _, _)| t[facing.clockwise().face()]);
                // `vault_top_ejecting` (and its ominous form) while it ejects.
                let top = match crate::world::trial::vault(b) {
                    Some((_, crate::world::trial::VaultState::Ejecting, ominous)) => {
                        a::VAULT_TOP_EJECTING + u16::from(ominous)
                    }
                    _ => t[2],
                };
                [front, side, top, t[3]][usize::from(tex.min(3))]
            }
            // `#base` (cobblestone), `#lever`.
            JKind::Lever => [t::COBBLESTONE, a::LEVER][usize::from(tex.min(1))],
            // `#side`, `#top`, `#bottom`, `#inside` (Java's `cauldron_inner`).
            JKind::Cauldron => {
                use crate::world::utilities::t as u;
                [u::CAULDRON_SIDE, u::CAULDRON_TOP, u::CAULDRON_BOTTOM, a::CAULDRON_INNER][usize::from(tex.min(3))]
            }
            // `#body`, `#top` (the top's wear is the block's up face).
            JKind::Anvil => [t::ANVIL, b.info().tex[2]][usize::from(tex.min(1))],
            // `#pivot`, `#round`, `#side`, `#leg` (dark oak log).
            JKind::Grindstone => [a::GRINDSTONE_PIVOT, a::GRINDSTONE_ROUND, a::GRINDSTONE_SIDE, t::DARK_OAK_LOG_SIDE]
                [usize::from(tex.min(3))],
            // `#bottom` (oak planks), `#base`, `#front`, `#sides`, `#top`.
            JKind::Lectern => [t::PLANKS, a::LECTERN_BASE, a::LECTERN_FRONT, a::LECTERN_SIDES, a::LECTERN_TOP]
                [usize::from(tex.min(4))],
            // `#bottom`, `#top`, `#side`, `#saw`.
            JKind::Stonecutter => {
                let village = t::VILLAGE + 13 * 3;
                [village + 2, village + 1, village, a::STONECUTTER_SAW][usize::from(tex.min(3))]
            }
            // `#bar` (dark oak planks), `#post` (stone).
            JKind::Bell | JKind::BellHung => [t::DARK_OAK_PLANKS, t::STONE][usize::from(tex.min(1))],
            JKind::LightningRod { on: true, .. } => a::LIGHTNING_ROD_ON,
            JKind::LightningRod { stage, .. } => a::LIGHTNING_ROD + u16::from(stage),
            JKind::Chain { layer } => layer,
            // `#log`, `#lit_log`, `#fire` (the game's animated fire).
            JKind::Campfire { soul } => match tex {
                0 => a::CAMPFIRE_LOG,
                1 if soul => a::SOUL_CAMPFIRE_LOG_LIT,
                1 => a::CAMPFIRE_LOG_LIT,
                _ if soul => 1300,
                _ => 89,
            },
            // `#all`: the wax, the wick on its turned planes.
            JKind::Candle { colour, lit } => candle_layer(colour, lit, face.turned()),
            // `#bottom`, `#side`, `#top`, `#candle`.
            JKind::CandleCake { colour, lit } => match tex {
                0 => t::CAKE_BOTTOM,
                1 => t::CAKE_SIDE,
                2 => t::CAKE_TOP,
                _ => candle_layer(colour, lit, face.turned()),
            },
            // `#base`, `#stand`.
            JKind::BrewingStand => [a::BREWING_STAND_BASE, a::BREWING_STAND][usize::from(tex.min(1))],
            JKind::Stem { age } => a::STEM + u16::from(age.min(7)),
            JKind::AttachedStem => [a::ATTACHED_STEM_LOWER, a::ATTACHED_STEM][usize::from(tex.min(1))],
            // `#flowerpot`, `#dirt` (and the plant).
            JKind::FlowerPot => [a::FLOWER_POT, t::DIRT][usize::from(tex.min(1))],
            JKind::PottedCross { plant } => match tex {
                0 => a::FLOWER_POT,
                1 => t::DIRT,
                _ => Block(plant).info().tex[0],
            },
            // `#bottom`, `#platform`, `#side`, `#inside`.
            JKind::Piston { sticky } => match tex {
                0 => a::PISTON_BOTTOM,
                1 if sticky => 1132,
                1 => 1131,
                2 => a::PISTON_SIDE,
                _ => a::PISTON_INNER,
            },
            // `#platform`, `#side`, `#unsticky`.
            JKind::PistonHead { sticky } => match tex {
                0 if sticky => 1132,
                0 => 1131,
                1 => a::PISTON_SIDE,
                _ => 1131,
            },
            // `#bottom` (the back), `#side`, `#top`, `#front`.
            JKind::Observer { on } => match tex {
                0 if on => 1135,
                0 => 1134,
                1 => a::OBSERVER_SIDE,
                2 => a::OBSERVER_TOP,
                _ => 1133,
            },
        };
        u32::from(l)
    }
}

/// A candle's layer: its colour's wax, or the wick (lit or not) on the
/// wick's turned planes.
fn candle_layer(colour: u8, lit: bool, wick: bool) -> u16 {
    use crate::content::model_art as a;
    if wick {
        if lit { a::CANDLE_WICK_LIT } else { a::CANDLE_WICK }
    } else {
        crate::world::colour_blocks::tex::WAX + u16::from(colour)
    }
}

/// v1.0 second gap round R6b: a sign model's baked faces.
pub(super) fn sign_row(row: super::SignRow) -> &'static [u16] {
    use super::SignRow;
    match row {
        SignRow::Standing(r) => J_SIGNS[usize::from(r & 15)],
        SignRow::Wall(f) => J_WALL_SIGNS[facing_index(f)],
        SignRow::Hanging { rotation, attached } => {
            J_HANGING_SIGNS[usize::from(attached) * 16 + usize::from(rotation & 15)]
        }
        SignRow::WallHanging(f) => J_WALL_HANGING_SIGNS[facing_index(f)],
    }
}

/// v1.7 Track 3: the number of baked faces, where a resource pack's faces
/// start in the shader's table.
pub(super) fn face_count() -> u32 {
    JAVA_FACES.len() as u32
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
    // v1.0 second gap round R6: cauldrons are drawn from the baked faces
    // ([`java_model`]) for the inside's own layer.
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
    icicle_shell(b)
}

/// v1.10 Track 5 (ENV-04b): an attached icicle's frost shell, Java 26.4's
/// `template_icicle_base` less its two cross planes (drawn as the plain
/// icicle's): a plate a tenth of a pixel thick under the top and inside
/// each side, `#top` (slot 1) up and down, `#side` (slot 0) out and, its
/// UVs mirrored (`uv: [16, 0, 0, 16]`), in. v1.12 Track 7: the plates'
/// inner faces at Java's 0.1 and 15.9 ([`ModelFace::tenth`]), and the
/// `#top` plate's faces in the opaque pass ([`ModelFace::solid`]): Java
/// puts each quad in the layer its sprite's transparency picks, and
/// `icicle_top` is solid where `icicle_side` cuts out. Hanging
/// (`vertical_direction=down`, `uvlock` with no turn) and, standing, the
/// blockstate's `x: 180` without `uvlock`: the plate at the bottom, the
/// side faces' texture turned half round (the inner ones' mirror becoming
/// a flip of v).
const ICICLE_SHELL: [[ModelFace; 10]; 2] = {
    const fn plate(face: ModelFace) -> ModelFace {
        ModelFace { tenth: face.inset, ..face }
    }
    const fn top(face: ModelFace) -> ModelFace {
        ModelFace { solid: true, ..plate(face) }
    }
    const fn shell(down: bool) -> [ModelFace; 10] {
        let (out, inner) = if down { (0, 1) } else { (3, 2) };
        let (cap, cap_in, y) = if down { (2, 3, 16) } else { (3, 2, 0) };
        [
            top(mf(cap, [0, y, 0], [16, y, 16], 0, [0, 0], 1, cap, false)),
            top(mf(cap_in, [0, y, 0], [16, y, 16], 0, [0, 0], 1, 6, true)),
            // North (-Z) and south (+Z).
            plate(mf(5, [0, 0, 0], [16, 16, 0], out, [0, 0], 0, 5, false)),
            plate(mf(4, [0, 0, 0], [16, 16, 0], inner, [0, 0], 0, 6, true)),
            plate(mf(4, [0, 0, 16], [16, 16, 16], out, [0, 0], 0, 4, false)),
            plate(mf(5, [0, 0, 16], [16, 16, 16], inner, [0, 0], 0, 6, true)),
            // West (-X) and east (+X).
            plate(mf(1, [0, 0, 0], [0, 16, 16], out, [0, 0], 0, 1, false)),
            plate(mf(0, [0, 0, 0], [0, 16, 16], inner, [0, 0], 0, 6, true)),
            plate(mf(0, [16, 0, 0], [16, 16, 16], out, [0, 0], 0, 0, false)),
            plate(mf(1, [16, 0, 0], [16, 16, 16], inner, [0, 0], 0, 6, true)),
        ]
    }
    [shell(true), shell(false)]
};

/// v1.10 Track 5 (ENV-04b): the frost shell of an attached icicle
/// ([`ICICLE_SHELL`]), `None` for anything else.
pub(super) fn icicle_shell(b: Block) -> Option<&'static [ModelFace]> {
    let s = crate::world::ice_blocks::icicle_of(b).filter(|s| s.attached)?;
    Some(&ICICLE_SHELL[usize::from(!s.down)])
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
    // v1.10 Track 5 (ENV-04b): the icicle shell's `#side` and `#top`.
    if crate::world::ice_blocks::icicle_of(b).is_some() {
        use crate::world::ice_blocks::t;
        return u32::from(if tex == 0 { t::ICICLE_SIDE } else { t::ICICLE_TOP });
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

/// v1.14 Track 1: [`item_face_transform`] for the placed state `b`: what the
/// world mesh gives the same face ([`face_op`], [`model_faces`]).
pub(super) fn placed_face_transform(b: Block, face: usize, lo: [u8; 3], hi: [u8; 3]) -> Option<(u32, [f32; 2])> {
    if let Some(dir) = crate::world::end_blocks::rod_facing(b) {
        let f = END_RODS[dir as usize].iter().find(|m| usize::from(m.face) == face && m.lo == lo && m.hi == hi)?;
        return Some((u32::from(f.sym), f.offset.map(f32::from)));
    }
    match face_op(b, Block::AIR, face, lo, hi) {
        0 => None,
        op => Some((symmetry(op), OFFSET[offset(op) as usize])),
    }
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
