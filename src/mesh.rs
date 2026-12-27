//! Chunk lighting and greedy meshing.
//!
//! Mesh workers consume snapshots of the authoritative gameplay light arrays.
//! A two-cell neighbour margin supplies corner light/AO and connected shapes;
//! workers never flood or invent a second set of light levels.
//!
//! Each quad is one 16-byte record (four `u32`s; three before v1.2 Track 9)
//! that the vertex shader expands into its four corners (vertex pulling):
//!
//! | word | bits  | field                                              |
//! |------|-------|----------------------------------------------------|
//! | 0    | 0-5   | x of corner 0 (0..=32, chunk-local)                |
//! | 0    | 6-11  | y                                                  |
//! | 0    | 12-17 | z                                                  |
//! | 0    | 18-20 | face (0 +X, 1 -X, 2 +Y, 3 -Y, 4 +Z, 5 -Z, 6-7 X)   |
//! | 0    | 21-25 | width - 1 (along the face's u axis)                |
//! | 0    | 26-30 | height - 1 (along v)                               |
//! | 0    | 31    | flip: triangulate along the other diagonal         |
//! | 1    | 0-7   | texture layer, low 8 bits                          |
//! | 1    | 8-15  | ambient occlusion per corner, 2 bits (0 dark .. 3) |
//! |      |       | (a fluid's: its flow and falls, inverted; [`fluid_data`]) |
//! | 1    | 16-20 | water surface drop of the upper edge, 1/16 block   |
//! | 1    | 21-24 | texture layer, high 4 bits (normal and cross quads) |
//! | 1    | 25-26 | random variant group (v1.0 final track F3)         |
//! | 1    | 29    | texture layer bit 12 (normal and cross quads, R7c) |
//! | 2    | 0-31  | per corner: sky light (low 4 bits), block light    |
//! | 3    | 0-15  | per corner: quarter levels of sky (bits 0-1) and block light (2-3) |
//! | 3    | 16-27 | biome tint: palette entry + 1 (0 untinted)         |
//! | 3    | 28-31 | per corner: Java's darkest ambient occlusion (0.2) |
//!
//! v1.2 Track 9 (owner decisions 8 and 12): word 3 is the same for every
//! kind of quad, and a quad whose word 3 is 0 means exactly what its three
//! words meant before. Smooth lighting is Java 26.3's
//! (`BlockModelLighter.prepareQuadAmbientOcclusion`,
//! `LightCoordsUtil.smoothBlend`): each corner's light is the sum of four
//! cells' levels over four, so word 2 holds its whole levels and word 3 the
//! quarters; its shade counts the cells whose `getShadeBrightness` is 0.2
//! (none to four: word 1's two AO bits hold 1.0 to 0.4 as 3 to 0, and a
//! word 3 bit 0.2). The biome tint names an entry of the chunk's colour
//! palette ([`MeshData::tints`], stored after its quads), each entry
//! `kind << 24 | 0xRRGGBB` ([`crate::world::biome_tint`]).
//!
//! For a face on axis `d` the u and v axes are `(d + 1) % 3` and
//! `(d + 2) % 3`; corners 0-3 are (0,0), (w,0), (w,h), (0,h) in (u,v).
//! UVs are derived in the shader from the local position, so merged quads
//! tile their texture. All quads share one global index buffer.
//!
//! Shaped blocks (stairs, fences, doors) are drawn with *detail* quads,
//! flagged by bit 31 of word 1, that cover part of one cell in 1/16 steps.
//! Word 0 then holds the cell (not a corner) and, in place of the size,
//! the face's lower u and v bounds (bits 21-25 and 26-30); word 1 holds the
//! upper u and v bounds (bits 16-20 and 21-25) and the plane's offset along
//! the face axis (bits 26-30), all in 0..=16. Detail cells are 0..31,
//! so their three unused coordinate bits in word 0 (5, 11, 17) store
//! layer bits 8-10 instead. A face with area has a lower v bound of at most
//! 15, so the top bit of that bound (word 0 bit 30) stores layer bit 11.
//! The extra bit for layers from 4096 is described below for each format.
//! Detail plane code 31 represents 1.5/16 (frogspawn). Ordinary shape
//! coordinates remain integer sixteenths. The code is decoded only in the
//! detail vertex path.
//!
//! v1.0 gap track 6e: an upper bound is 1 to 16 and is stored as its low
//! four bits (16 as 0), and a lower u bound is at most 15, so three bits are
//! spare: word 0 bit 25 and word 1 bits 20 and 25. Plane codes 17-24 are a
//! face on the cell's edge (the side its face points to) whose texture takes
//! Java's explicit UVs under symmetry `code - 17`, the spare bits then naming
//! its offset; on any other face the spare bits are the symmetry itself
//! (`java_uv`: doors, trapdoors and glass panes as Java's models map them).
//! Plane codes 25-28 are a rail's plane at 1/16 sloping east, west, north or
//! south.
//!
//! v1.9 Track 1: a plain detail quad (every detail quad but a fine quad, a
//! model face, plane code 29, and a baked Java face, code 30) keeps layer
//! bit 12 in word 0 bit 31, so stairs and walls draw layers from 4096; the
//! shader works its diagonal out from its light words ([`flip_corners`]).
//!
//! v1.0 gap track 6f: plane code 29 is a face of a Java model the game draws
//! whole from the jar's element layout (iron and copper bars, hoppers and
//! end rods, which Java draws without ambient occlusion and so lit flat):
//! word 1 bits 8-12 hold its depth code (0-16 sixteenths, 17 for Java's
//! 0.001 and 18 for 15.999, its planes just inside the cell, and from
//! v1.12 Track 7 19 for 0.1 and 20 for 15.9 sixteenths). Bit 13 holds
//! layer bit 12 (the icicle's frost plates). The spare bits hold its UV
//! symmetry, and word 2 its one light (bits 0-7) and UV offset in texels
//! (bits 8-11 u, 12-15 v). The shader draws it unoccluded.
//!
//! v1.0 final track F3: a normal quad's variant group (word 1 bits 25-26,
//! [`variants`]) names Java's random model variants of a full cube (stone
//! mirrored, grass turned, netherrack turned every way); the fragment
//! shader picks each cell's variant by Java's position seed and turns or
//! mirrors that cell's texture, so a merged quad still covers many cells.
//!
//! UVs follow Java's default face UVs ([`face_uv`], v1.0 gap track 6d):
//! every face's texture upright and unmirrored seen from outside, except
//! where a model gives explicit UVs (above).
//!
//! v1.0 gap track 6c: a detail quad whose face is 6 or 7 is a *fine* quad
//! (bamboo, whose stalk and leaf planes sit off the sixteenth grid). Word 0
//! holds the cell, layer bits 8-10 in bits 5, 11 and 17 and bit 11 in bit
//! 18, its real face in bits 21-23, the plane's coordinate code in bits
//! 24-27, bit 28 for a leaf plane (lit flat, shaded as a face up, its whole
//! texture stretched over its bounds) and the diagonal flip in bit 31;
//! word 1 the layer, ambient occlusion and the lower and upper u and v
//! codes in bits 16-27 (3 bits each). The codes are sixteenths 0, 0.8,
//! 6.5, 7, 9, 9.5, 15.2 and 16 (and 8 for a plane). The shader moves a fine
//! quad by Java's bamboo offset for its column. v1.0 gap track 6d: a stalk
//! quad's word 0 bits 29-30 name Java's stalk model for the cell
//! ([`crate::world::offset::bamboo_model`]); the shader maps its sides to
//! that model's texture column (3 texels apart from 0, as wide as the
//! stalk) and its ends to the texture's corner squares, as `bamboo1_age0`
//! to `bamboo4_age1` do.
//!
//! Faces 6 and 7 are the two diagonal planes of a cross-shaped block
//! (plants, torches) at the cell `(x, y, z)`: face 6 runs from (0, 0) to
//! (1, 1) in (x, z), face 7 from (1, 0) to (0, 1). They are always unit
//! sized, lit by the cell itself, and live in their own double-sided pass.
//! Word 0 bits 21-22 turn a cross onto its side (0 upright, 1 along x, 2
//! along z) and bit 23 points it the negative way: Java's amethyst buds on
//! walls are its cross model turned 90 degrees about x, then about y.
//! Bits 24-26 of an upright cross name its Java model offset kind
//! (`world::offset::Kind`, 0 for none): the shader moves the plant by
//! Java's offset for its world column, which each draw's chunk origin gives
//! it, so the quads stay the same size.

use std::sync::Arc;

use crate::world::biome_tint::{self, BlockTint, TintKind};
use crate::world::block::{Block, Facing, RenderKind, tex};
use crate::world::chunk::{CHUNK_SIZE, CHUNK_SIZE_I, ChunkData, WORLD_MAX_Y, WORLD_MIN_Y};
use crate::world::shape::{self, Boxes};

mod java_uv;
pub mod material;
pub mod variants;

/// v1.0 second gap round R6: the terrain shader's table of baked Java
/// model faces (plane code 30).
pub use java_uv::gpu_words as java_face_words;

/// A cross drawn on its side: Java's amethyst buds and clusters on walls
/// (`facing` north, south, east, west: the cross model turned x 90 and y
/// 0/180/90/270). Bits: axis (1 x, 2 z) and, in bit 2, pointing the
/// negative way.
pub fn side_cross(b: Block) -> Option<u32> {
    // v1.9 Track 2: an ice crystal on a wall is the same turned cross.
    if let Some(turn) = crate::world::ice_blocks::crystal_side_cross(b.canonical()) {
        return Some(turn);
    }
    let (_, facing) = crate::world::overworld_blocks::bud_facing(b.canonical())?;
    match (facing.x, facing.z) {
        (1, _) => Some(1),
        (-1, _) => Some(1 | 4),
        (_, 1) => Some(2),
        (_, -1) => Some(2 | 4),
        _ => None,
    }
}

/// v1.0 gap track 6d: Java's default UV of the point `p` (block units) on
/// a face (0 +X, 1 -X, 2 +Y, 3 -Y, 4 +Z, 5 -Z), as `FaceBakery` maps an
/// element's face without explicit UVs: each texture upright and
/// unmirrored seen from outside. The terrain shader's `face_uv` is the same
/// mapping in planar form (`1 - c` as `-c`, which tiles identically).
pub fn face_uv(face: usize, p: [f32; 3]) -> [f32; 2] {
    let [x, y, z] = p;
    match face {
        0 => [1.0 - z, 1.0 - y],
        1 => [z, 1.0 - y],
        2 => [x, z],
        3 => [x, 1.0 - z],
        4 => [x, 1.0 - y],
        _ => [1.0 - x, 1.0 - y],
    }
}

/// v1.0 gap track 6f: the UVs of a block item's face (0 +X .. 5 -Z) on the
/// box `min`..`max` (sixteenths), from its corners' default [`face_uv`]s:
/// Java's explicit UVs where the item model has them (trapdoors' rims, as
/// the jar's `*_trapdoor_bottom` maps them; end rods, as `end_rod` does),
/// shifted into one texture repeat (0..=1).
pub fn item_face_uvs(block: Block, face: usize, min: [u8; 3], max: [u8; 3], uv: [[f32; 2]; 4]) -> [[f32; 2]; 4] {
    let (lo, hi) = face_rect(face, min, max);
    turned_uvs(java_uv::item_face_transform(block.canonical(), face, lo, hi), uv)
}

/// v1.14 Track 1: [`item_face_uvs`] for the placed state `block`, which a
/// falling or pushed block keeps: a trapdoor's rims by its own facing, half
/// and whether it is open, an end rod's sides by the way it points.
pub fn placed_face_uvs(block: Block, face: usize, min: [u8; 3], max: [u8; 3], uv: [[f32; 2]; 4]) -> [[f32; 2]; 4] {
    let (lo, hi) = face_rect(face, min, max);
    turned_uvs(java_uv::placed_face_transform(block.canonical(), face, lo, hi), uv)
}

/// The flat rectangle (sixteenths) of the face `face` of the box
/// `min`..`max`.
fn face_rect(face: usize, min: [u8; 3], max: [u8; 3]) -> ([u8; 3], [u8; 3]) {
    let d = face / 2;
    let (mut lo, mut hi) = (min, max);
    let depth = if face.is_multiple_of(2) { max[d] } else { min[d] };
    lo[d] = depth;
    hi[d] = depth;
    (lo, hi)
}

/// `uv` under one of Java's transforms, shifted into one texture repeat.
fn turned_uvs(transform: Option<(u32, [f32; 2])>, uv: [[f32; 2]; 4]) -> [[f32; 2]; 4] {
    let Some((sym, offset)) = transform else { return uv };
    let mut out = uv.map(|t| java_uv::apply(sym, offset, t));
    for a in 0..2 {
        let shift = out.iter().map(|t| t[a]).fold(f32::MAX, f32::min);
        let shift = (shift + 1e-4).floor();
        out.iter_mut().for_each(|t| t[a] -= shift);
    }
    out
}

/// v1.0 second gap round R6: one face of a block item's model baked from
/// Java's: corners (block units, counter-clockwise seen from the front),
/// UVs (texture units), texture layer and outward normal.
#[derive(Clone, Copy, Debug)]
pub struct JavaItemFace {
    pub corners: [[f32; 3]; 4],
    pub uv: [[f32; 2]; 4],
    pub layer: u16,
    pub normal: [f32; 3],
    /// The face (0 +X .. 5 -Z) its brightness comes from.
    pub shade: usize,
}

fn java_faces_of(b: Block, jm: java_uv::JModel) -> Vec<JavaItemFace> {
    jm.faces
        .iter()
        .map(|&id| {
            let f = java_uv::jface(id);
            let corners: [[f32; 3]; 4] = std::array::from_fn(|k| f.vertex(k));
            let uv = std::array::from_fn(|k| f.tex_uv(k));
            let base = b.info().tex[usize::from(f.dir)] as u32;
            let layer = jm.layer(b, f, base) as u16;
            let (a, c) = (glam::Vec3::from(corners[0]), glam::Vec3::from(corners[1]));
            let normal = (c - a).cross(glam::Vec3::from(corners[2]) - a).normalize_or_zero().to_array();
            JavaItemFace { corners, uv, layer, normal, shade: usize::from(f.shade) }
        })
        .collect()
}

/// v1.0 second gap round R6: the baked Java faces of the placed state
/// `block`, for blocks drawn outside the terrain (falling and moving
/// blocks), where the game draws its whole model from them; `None`
/// otherwise. A sliding piston head can use the shorter arm.
pub fn java_block_faces(block: Block, short_head: bool) -> Option<Vec<JavaItemFace>> {
    let b = block.canonical();
    let jm = java_uv::java_model(b, |_| Block::AIR, short_head).filter(|jm| jm.replaces())?;
    Some(java_faces_of(b, jm))
}

/// v1.14: [`java_block_faces`] for the models the terrain draws from the
/// jar's element layout instead (hoppers, end rods, lanterns, bars, diodes),
/// as they stand alone: a minecart's hopper has its own rim and inside.
pub fn java_layout_faces(block: Block) -> Option<Vec<JavaItemFace>> {
    let b = block.canonical();
    let layout = java_uv::model_faces(b, |_| Block::AIR)?.iter().map(|f| {
        let (face, d) = (usize::from(f.face), usize::from(f.face) / 2);
        let (u, v) = ((d + 1) % 3, (d + 2) % 3);
        let inset = if !f.inset {
            0.0
        } else if f.tenth {
            0.1 / 16.0
        } else {
            0.001
        };
        let corner = |high_u: bool, high_v: bool| {
            let mut p = f.lo.map(|c| f32::from(c) / 16.0);
            p[d] += if f.lo[d] == 0 { inset } else { -inset };
            for (axis, high) in [(u, high_u), (v, high_v)] {
                p[axis] = f32::from(if high { f.hi[axis] } else { f.lo[axis] }) / 16.0;
            }
            p
        };
        let corners = [(false, false), (true, false), (true, true), (false, true)];
        let corners = corners.map(|(a, c)| if face % 2 == 0 { corner(a, c) } else { corner(c, a) });
        let mut normal = [0.0; 3];
        normal[d] = if face % 2 == 0 { 1.0 } else { -1.0 };
        JavaItemFace {
            corners,
            uv: turned_uvs(Some((u32::from(f.sym), f.offset.map(f32::from))), corners.map(|c| face_uv(face, c))),
            layer: java_uv::model_layer(b, f.tex, u32::from(b.info().tex[face])) as u16,
            normal,
            shade: face,
        }
    });
    // The planes baked apart from it: a lantern's handle, a lit diode's glow.
    let apart = java_uv::java_model(b, |_| Block::AIR, false).map_or_else(Vec::new, |jm| java_faces_of(b, jm));
    Some(layout.chain(apart).collect())
}

/// v1.0 second gap round R6: the faces of `block`'s item model where it is
/// Java's unturned block model drawn from baked faces (anvils, grindstones,
/// lecterns, stonecutters, lightning rods, pistons, observers); `None` for
/// any other block.
pub fn java_item_faces(block: Block) -> Option<Vec<JavaItemFace>> {
    let b = block.canonical();
    let jm = java_uv::java_item_model(b)?;
    Some(java_faces_of(b, jm))
}

/// v1.0 second gap round R6b: the bed item's faces. Java's item model
/// composes `<colour>_bed_head` and `<colour>_bed_foot` translated by
/// (0, 0, 1), both unturned (facing north), from the same baked faces the
/// placed bed draws.
pub fn java_bed_item_faces(colour: crate::color::DyeColor) -> Vec<JavaItemFace> {
    let mut out = Vec::new();
    for (head, z) in [(true, 0.0), (false, 1.0)] {
        let b = Block::colored_bed(colour, head);
        // A half with no other half beside it faces north.
        let Some(jm) = java_uv::java_model(b, |_| Block::AIR, false) else { continue };
        out.extend(java_faces_of(b, jm).into_iter().map(|mut f| {
            for c in &mut f.corners {
                c[2] += z;
            }
            f
        }));
    }
    out
}

/// v1.0 second gap round R6b: which of 26.3's sign block models a sign
/// draws, for [`java_sign_faces`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignRow {
    /// `rotation` 0-15 (`template_sign_rot_*` turned by the blockstate).
    Standing(u8),
    /// `facing` (`template_wall_sign`).
    Wall(Facing),
    /// `rotation` 0-15, `attached` (`template_hanging_sign_*`).
    Hanging { rotation: u8, attached: bool },
    /// `facing` (the wall hanging sign).
    WallHanging(Facing),
}

/// v1.0 second gap round R6b: the baked faces of a sign's block model,
/// every face in `layer` (the wood's sign texture, `content::big_art`'s
/// [`sign_layer`](crate::content::big_art::sign_layer), on the 32 × 32
/// page since v1.1 Track 7).
pub fn java_sign_faces(row: SignRow, layer: u16) -> Vec<JavaItemFace> {
    java_uv::sign_row(row)
        .iter()
        .map(|&id| {
            let f = java_uv::jface(id);
            let corners: [[f32; 3]; 4] = std::array::from_fn(|k| f.vertex(k));
            let uv = std::array::from_fn(|k| f.tex_uv(k));
            let (a, c) = (glam::Vec3::from(corners[0]), glam::Vec3::from(corners[1]));
            let normal = (c - a).cross(glam::Vec3::from(corners[2]) - a).normalize_or_zero().to_array();
            JavaItemFace { corners, uv, layer, normal, shade: usize::from(f.shade) }
        })
        .collect()
}

/// Margin for adjacent face/corner light, AO and connected shape samples:
/// two cells since v1.2 Track 9, as Java's smooth lighting reads whether
/// the cell beyond each side cell lets light through.
pub const MARGIN: usize = 2;
/// Region edge length.
pub const D: usize = CHUNK_SIZE + 2 * MARGIN;
pub const REGION_VOLUME: usize = D * D * D;
/// Height value for a column with no light-blocking blocks.
pub const NO_HEIGHT: i16 = i16::MIN;
const _: () = assert!(WORLD_MAX_Y < i16::MAX as i32 && WORLD_MIN_Y > NO_HEIGHT as i32);

/// Chunk plus its 26 neighbours. Index = (dx+1) + (dz+1)*3 + (dy+1)*9.
pub type Neighborhood = [Option<Arc<ChunkData>>; 27];

/// Everything a worker needs to light and mesh one chunk.
pub struct MeshInput {
    pub neighbors: Neighborhood,
    /// Region light copied from World, sky in the low nibble, block in the high.
    pub light: Box<[u8; REGION_VOLUME]>,
    /// Where `light` is still to be read from, for a job queued on the main
    /// thread; [`MeshInput::resolve_light`] fills it on the worker.
    pub light_sources: Option<Box<crate::world::LightSources>>,
    /// v1.2 Track 9: the biome colour ids
    /// ([`crate::world::biome_tint`]) of the 3 × 3 chunk columns around the
    /// chunk, index `(dx + 1) + (dz + 1) * 3`, each indexed
    /// `x + z * CHUNK_SIZE`; Biome Blend reads up to 7 columns into the
    /// neighbours.
    pub tints: [Option<biome_tint::ColumnIds>; 9],
    /// The Biome Blend radius (`biomeBlendRadius`, 0 to 7).
    pub blend: u8,
    /// v0.18 Track 9: local cells drawn as block-entity models instead (a
    /// chest whose lid is open or moving, a barrel in use); usually empty.
    pub models: Vec<glam::IVec3>,
    /// Stationary parts of retracting pistons for neighbour shapes. Each
    /// axis is local to the chunk, in `-MARGIN..CHUNK_SIZE + MARGIN`.
    /// Leave this empty if no base is retracting in the padded region.
    pub piston_bases: Vec<(glam::IVec3, Block)>,
    /// v1.0 gap track 6d: the world position of the chunk's first block,
    /// for model choices seeded by position (bamboo's stalk models).
    pub origin: glam::IVec3,
    /// v1.7 Track 3: the selected resource packs' baked block models, for
    /// the states they take over ([`crate::resource_pack::models`]); `None`
    /// without packs.
    pub pack: Option<Arc<crate::resource_pack::models::Baked>>,
    /// Round 2 of Enhanced graphics: water and lava faces keep their flow
    /// and falls ([`fluid_data`]) for Water Detail. Off, as for Classic,
    /// they mesh as they always did, quad for quad.
    pub fluid_detail: bool,
}

impl MeshInput {
    /// Fills `light` from `light_sources`, if they are still pending.
    pub fn resolve_light(&mut self) {
        if let Some(sources) = self.light_sources.take() {
            sources.fill(&mut self.light);
        }
    }
}

/// Render passes, in the order their quads are stored.
pub const PASSES: usize = 4;
pub const OPAQUE: usize = 0;
pub const CUTOUT: usize = 1;
pub const TRANSLUCENT: usize = 2;
/// Cross-shaped blocks: all quads in face group 0, drawn without culling.
pub const CROSS: usize = 3;

/// Per pass, the face directions (0 +X, 1 -X, 2 +Y, 3 -Y, 4 +Z, 5 -Z) in
/// the order their quad groups are stored. A camera sees at most one face
/// of each axis per chunk (both when it's level with the chunk on that
/// axis); +X +Y +Z -X -Y -Z puts every pair of faces from different axes
/// next to each other, so the visible groups form fewer contiguous draws
/// (1.75 per pass on average instead of 2.5). Translucent quads keep the
/// plain order for storage. Each view sorts the visible ones independently.
/// Cross quads face no particular direction and sit entirely in group 0.
pub const FACE_ORDER: [[usize; 6]; PASSES] =
    [[0, 2, 4, 1, 3, 5], [0, 2, 4, 1, 3, 5], [0, 1, 2, 3, 4, 5], [0, 1, 2, 3, 4, 5]];

#[derive(Default, Debug)]
pub struct MeshData {
    /// Opaque quads, then cutout, then translucent; within each pass,
    /// grouped by face direction in [`FACE_ORDER`] so the renderer can skip
    /// directions that face away from the camera.
    pub quads: Vec<[u32; 4]>,
    /// Quad count per pass and face group (in [`FACE_ORDER`]).
    pub face_quads: [[u32; 6]; PASSES],
    /// Passes containing rotated pack faces. These occupy group zero but
    /// can face any direction. The vertex shader tests the actual normal.
    pub turned_passes: u8,
    /// v1.2 Track 9: the biome colour palette the quads' word 3 names
    /// (entry `kind << 24 | 0xRRGGBB`), uploaded after the quads.
    pub tints: Vec<u32>,
    /// Packed reference light for checking simulation/mesh agreement.
    #[cfg(test)]
    pub(crate) block_light: Option<crate::world::lighting::ReferenceLight>,
    /// Snapshot skylight, packed the same way as gameplay storage.
    #[cfg(test)]
    pub(crate) sky_light: Option<crate::world::lighting::ReferenceLight>,
}

impl MeshData {
    pub fn is_empty(&self) -> bool {
        self.quads.is_empty()
    }

    #[cfg(test)]
    pub fn pass_quads(&self, pass: usize) -> u32 {
        self.face_quads[pass].iter().sum()
    }
}

#[inline(always)]
fn ridx(x: usize, y: usize, z: usize) -> usize {
    x + z * D + y * D * D
}

/// Reusable per-worker scratch space (≈228 KiB).
pub struct Region {
    blocks: Vec<Block>,
    sky: Vec<u8>,
    block_light: Vec<u8>,
}

impl Default for Region {
    fn default() -> Self {
        Self {
            blocks: vec![Block::AIR; REGION_VOLUME],
            sky: vec![0; REGION_VOLUME],
            block_light: vec![0; REGION_VOLUME],
        }
    }
}

impl Region {
    /// Copies blocks from the neighbourhood. Missing neighbours are air:
    /// the cells above the world, and (v1.14 Track 3) the void below it, so
    /// the bottom row shows its underside from down there.
    fn fill(&mut self, n: &Neighborhood) {
        // Per axis: (neighbour offset index, first local coord, first region coord, len).
        let spans = [
            (0usize, CHUNK_SIZE - MARGIN, 0usize, MARGIN),
            (1, 0, MARGIN, CHUNK_SIZE),
            (2, 0, MARGIN + CHUNK_SIZE, MARGIN),
        ];
        for &(oy, ly0, ry0, hy) in &spans {
            for &(oz, lz0, rz0, hz) in &spans {
                for &(ox, lx0, rx0, hx) in &spans {
                    let chunk = &n[ox + oz * 3 + oy * 9];
                    for y in 0..hy {
                        for z in 0..hz {
                            let row = ridx(rx0, ry0 + y, rz0 + z);
                            let dst = &mut self.blocks[row..row + hx];
                            match chunk.as_deref() {
                                Some(data) => {
                                    let src = crate::world::chunk::index(lx0, ly0 + y, lz0 + z);
                                    data.copy_row(src, dst);
                                }
                                None => dst.fill(Block::AIR),
                            }
                        }
                    }
                }
            }
        }
    }

    /// The centre chunk's levels of one light layer, if any of it is lit.
    #[cfg(test)]
    fn centre_light(light: &[u8]) -> Option<crate::world::lighting::ReferenceLight> {
        let mut out = Box::new([0u8; CHUNK_SIZE * CHUNK_SIZE * CHUNK_SIZE / 2]);
        let mut any = 0;
        for y in 0..CHUNK_SIZE {
            for z in 0..CHUNK_SIZE {
                let row = ridx(MARGIN, y + MARGIN, z + MARGIN);
                let src = &light[row..row + CHUNK_SIZE];
                let dst = (z * CHUNK_SIZE + y * CHUNK_SIZE * CHUNK_SIZE) / 2;
                for (o, pair) in out[dst..dst + CHUNK_SIZE / 2].iter_mut().zip(src.as_chunks::<2>().0) {
                    *o = pair[0] | pair[1] << 4;
                    any |= *o;
                }
            }
        }
        (any != 0).then_some(crate::world::lighting::ReferenceLight(out))
    }

    fn copy_light(&mut self, light: &[u8; REGION_VOLUME]) {
        for ((sky, block), &packed) in self.sky.iter_mut().zip(&mut self.block_light).zip(light) {
            *sky = packed & 15;
            *block = packed >> 4;
        }
    }
}

#[inline(always)]
fn face_visible(b: Block, n: Block) -> bool {
    match n.kind() {
        RenderKind::Opaque => false,
        RenderKind::Invisible => true,
        // v1.9 Track 2: `IceBlock.skipRendering` (Java 26.4): ice, frosted
        // ice and brittle ice hide their faces against
        // `#face_occluding_ice_blocks`.
        _ => !(b == n && b.info().self_cull) && !crate::world::ice_blocks::ice_face_hidden(b, n),
    }
}

/// One cactus on another: the top of the lower fills the bottom of the upper,
/// so neither is drawn (`Block.shouldRenderFace` compares the faces of their
/// shapes). `cull` is the side `n` is on.
fn cactus_join(b: Block, n: Block, cull: u8) -> bool {
    cull / 2 == 1 && b.canonical() == Block::CACTUS && n.canonical() == Block::CACTUS
}

/// Identical panes attach to one another horizontally. Their end caps and
/// the shared planes of vertically stacked panes lie inside the glass.
/// The water state does not change the glass material.
fn pane_join(b: Block, n: Block) -> bool {
    b.is_glass_pane() && b == n.canonical()
}

/// v1.2 Track 9: per block state, what Java's smooth lighting reads of a
/// cell. [`SHADE_DARK`]: `getShadeBrightness` is 0.2 (a full collision
/// cube, with `TransparentBlock`'s glass, copper grates, barriers, light
/// blocks and structure voids at 1.0, and mud, soul sand and eight snow
/// layers at 0.2); [`PERMEABLE`]: `isLightPermeable` (not solid-render, or
/// no light dampening); [`SOLID_RENDER`]: `isSolidRender`.
const SHADE_DARK: u8 = 1;
const PERMEABLE: u8 = 2;
const SOLID_RENDER: u8 = 4;
/// v1.10 Track 5 (ENV-05): `BlockBehaviour.Properties.emissiveRendering`:
/// Java 26.4 sets it on the magma block and on sculk sensors and
/// calibrated sculk sensors in their active phase. `LightCoordsUtil
/// .getLightCoords` gives such a state full brightness (15 sky, 15 block)
/// wherever it is read: the block's own faces, and every neighbour's
/// smooth lighting that samples its cell.
const EMISSIVE: u8 = 8;
const EMISSION_SHIFT: u32 = 4;

/// v1.10 Track 5 (ENV-05): every corner at 15 sky and 15 block light
/// (`LightCoordsUtil.FULL_BRIGHT`), in word 2's layout.
const FULL_BRIGHT: u32 = 0xFFFF_FFFF;

/// Whether `b` draws full bright ([`EMISSIVE`]).
#[inline(always)]
pub fn emissive(b: Block) -> bool {
    light_classes()[usize::from(b.0)] & EMISSIVE != 0
}

/// Every state's [`light_class`], with its light emission in the upper four
/// bits ([`EMISSION_SHIFT`]): shading reads all of it for every cell.
fn light_classes() -> &'static [u8] {
    static CLASSES: std::sync::OnceLock<Box<[u8]>> = std::sync::OnceLock::new();
    CLASSES.get_or_init(|| {
        crate::mods::content::seal();
        (0..crate::world::block::STATE_CAPACITY)
            .map(|id| {
                let b = Block(id as u16);
                assert!(b.emission() <= 15);
                light_class(b) | b.emission() << EMISSION_SHIFT
            })
            .collect()
    })
}

/// [`light_classes`]' entry for one state.
pub(crate) fn light_class(b: Block) -> u8 {
    let c = b.canonical();
    let name = c.name();
    let full = {
        let boxes = shape::collision_or_cube(c, |_| Block::AIR, Block::AIR, shape::Above::NONE);
        matches!(boxes.as_slice(), [only] if *only == shape::Box16::FULL)
    };
    let bright = name == "glass"
        || name.ends_with("stained glass")
        || name == "tinted glass"
        || name.ends_with("copper grate")
        || matches!(name, "barrier" | "light" | "structure void");
    let dark = matches!(name, "mud" | "soul sand") || crate::world::overworld_blocks::snow_layers(c) == Some(8);
    let solid = b.is_opaque();
    let mut class = 0;
    if dark || (full && !bright) {
        class |= SHADE_DARK;
    }
    if !solid || b.light_opacity() == 0 {
        class |= PERMEABLE;
    }
    if solid {
        class |= SOLID_RENDER;
    }
    let active_sensor =
        matches!(crate::world::cave_blocks::any_sensor(c), Some((crate::world::cave_blocks::Phase::Active, _, _)));
    if c == Block::MAGMA || active_sensor {
        class |= EMISSIVE;
    }
    class
}

/// For each face (+X, -X, +Y, -Y, +Z, -Z), Java's first side cell
/// (`AdjacencyInfo.corners[0]`) in the face's (u, v) plane: whether it lies
/// along v rather than u, and whether it is on the positive side. Java
/// takes its light and shade for every corner whose diagonal it skips.
const SIDE0: [(bool, bool); 6] =
    [(false, false), (false, true), (true, true), (true, false), (false, false), (true, true)];

/// A cell's light as `LightCoordsUtil.getLightCoords` reads it: (sky,
/// block), the block level at least the state's own emission; v1.10
/// Track 5: full bright for an [`EMISSIVE`] state.
#[inline(always)]
fn cell_light(blocks: &[Block], sky: &[u8], blk: &[u8], i: usize) -> (u32, u32) {
    let light = class_light(light_classes()[usize::from(blocks[i].0)], sky[i], blk[i]);
    (light & 0xFFFF, light >> 16)
}

/// [`cell_light`] for a cell of a state with the [`light_classes`] entry
/// `class`, as one number: the sky level, and the block level above bit 16.
#[inline(always)]
fn class_light(class: u8, sky: u8, blk: u8) -> u32 {
    if class & EMISSIVE != 0 {
        return 15 | 15 << 16;
    }
    u32::from(sky) | u32::from(blk.max(class >> EMISSION_SHIFT)) << 16
}

/// `LightCoordsUtil.smoothBlend`'s substitution for one neighbour `n` of the
/// centre `c` (both as [`class_light`] packs them): with a centre above
/// level 2, a neighbour at 0 sky and 0 block takes the centre's light and
/// one with 0 sky takes the centre's sky. The blend is then the sum of the
/// centre and its three neighbours (four times the blended level).
#[inline(always)]
fn blend_neighbour(n: u32, c: u32) -> u32 {
    let fill = c & 0xFFFF > 2 || c >> 16 > 2;
    if !fill || n & 0xFFFF != 0 {
        n
    } else if n == 0 {
        c
    } else {
        n + (c & 0xFFFF)
    }
}

/// `LightCoordsUtil.smoothWeightedBlend`: bilinearly blends the four cell
/// corners' [`blend_neighbour`] sums (in sixteenths of a level: `quarter * 4`,
/// `0..=240`) with vertex weights `w` (`(-u,-v), (+u,-v), (+u,+v), (-u,+v)`),
/// returning `(sky_sixteenths, block_sixteenths)` in `0..=240`.
#[inline(always)]
fn smooth_weighted_blend(c: [(u32, u32); 4], w: [f32; 4]) -> (u32, u32) {
    let sky = ((c[0].0 * 4) as f32 * w[0]
        + (c[1].0 * 4) as f32 * w[1]
        + (c[2].0 * 4) as f32 * w[2]
        + (c[3].0 * 4) as f32 * w[3]) as u32;
    let blk = ((c[0].1 * 4) as f32 * w[0]
        + (c[1].1 * 4) as f32 * w[1]
        + (c[2].1 * 4) as f32 * w[2]
        + (c[3].1 * 4) as f32 * w[3]) as u32;
    (sky.min(240), blk.min(240))
}

/// Bilinear weights for a point `(fu, fv)` in `[0, 1]²` over the four cell
/// corners `(-u,-v), (+u,-v), (+u,+v), (-u,+v)`.
#[inline(always)]
fn corner_weights(fu: f32, fv: f32) -> [f32; 4] {
    let u0 = (1.0 - fu).clamp(0.0, 1.0);
    let u1 = fu.clamp(0.0, 1.0);
    let v0 = (1.0 - fv).clamp(0.0, 1.0);
    let v1 = fv.clamp(0.0, 1.0);
    [u0 * v0, u1 * v0, u1 * v1, u0 * v1]
}

/// Packs four corners' quarter-level `(sky, block)` sums (`0..=60`) and
/// 5-step shades (`0..=4`) into word 1's AO bits, word 2's whole light
/// levels and word 3's quarter levels and darkest-AO bits.
#[inline(always)]
fn pack_corners(lights: [(u32, u32); 4], shades: [u32; 4]) -> (u64, u64, u64) {
    let (mut ao, mut lit, mut extra) = (0u64, 0u64, 0u64);
    for c in 0..4 {
        let (s, bl) = lights[c];
        let shade = shades[c];
        ao |= u64::from(shade.saturating_sub(1)) << (c * 2);
        lit |= u64::from(s >> 2 | (bl >> 2) << 4) << (c * 8);
        extra |= u64::from((s & 3) | (bl & 3) << 2) << (c * 4) | u64::from(shade == 0) << (28 + c);
    }
    (ao, lit, extra)
}

/// Java 26.3's raw smooth lighting and ambient occlusion
/// (`BlockModelLighter.prepareQuadAmbientOcclusion`) for the four cell
/// corners `(-u,-v), (+u,-v), (+u,+v), (-u,+v)` of a face pointing along
/// `sd` (face `face`). Returns the four corners' [`blend_neighbour`] quarter
/// sums `(sky, block)` (`0..=60`) and 5-step shades (`0..=4`, where `0` is
/// Java's 0.2 and `4` is 1.0).
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn shade_corners_raw(
    blocks: &[Block],
    sky: &[u8],
    blk: &[u8],
    base: isize,
    sd: isize,
    su: isize,
    sv: isize,
    face: usize,
    cubic: bool,
) -> ([(u32, u32); 4], [u32; 4]) {
    let classes = light_classes();
    let class = |i: isize| classes[usize::from(blocks[i as usize].0)];
    // A cell's light and shade.
    let cell = |i: isize| {
        let class = class(i);
        (class_light(class, sky[i as usize], blk[i as usize]), u32::from(class & SHADE_DARK))
    };
    let (mut centre, centre_dark) = cell(base);
    if !cubic && class(base + sd) & SOLID_RENDER == 0 {
        centre = cell(base + sd).0;
    }
    // The four side cells (-u, +u, -v, +v), each read once: light, shade
    // and whether the cell beyond it lets light through.
    let sides = [base - su, base + su, base - sv, base + sv];
    let side = sides.map(|i| {
        let (light, dark) = cell(i);
        (blend_neighbour(light, centre), dark, class(i + sd) & PERMEABLE != 0)
    });
    let (along_v, positive) = SIDE0[face];
    let first = side[usize::from(along_v) * 2 + usize::from(positive)];
    let mut lights = [(0u32, 0u32); 4];
    let mut shades = [0u32; 4];
    for (c, (ku, kv)) in [(0, 2), (1, 2), (1, 3), (0, 3)].into_iter().enumerate() {
        let (a, b) = (side[ku], side[kv]);
        let (diag_light, diag_dark) = if a.2 || b.2 {
            let (light, dark) = cell(sides[ku] + sides[kv] - base);
            (blend_neighbour(light, centre), dark)
        } else {
            (first.0, first.1)
        };
        let sum = centre + a.0 + b.0 + diag_light;
        lights[c] = (sum & 0xFFFF, sum >> 16);
        shades[c] = 4 - (a.1 + b.1 + diag_dark + centre_dark);
    }
    (lights, shades)
}

/// Java 26.3's smooth lighting and ambient occlusion
/// (`BlockModelLighter.prepareQuadAmbientOcclusion`, square faces) for the
/// four corners (-u-v, +u-v, +u+v, -u+v) of a face pointing along `sd`
/// (face `face`).
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn shade_corners(
    blocks: &[Block],
    sky: &[u8],
    blk: &[u8],
    base: isize,
    sd: isize,
    su: isize,
    sv: isize,
    face: usize,
    cubic: bool,
) -> (u64, u64, u64) {
    let (lights, shades) = shade_corners_raw(blocks, sky, blk, base, sd, su, sv, face, cubic);
    pack_corners(lights, shades)
}

/// v1.3 Track 4 (ENV-05): Java 26.3's weighted smooth lighting and ambient
/// occlusion (`BlockModelLighter.prepareQuadAmbientOcclusion`, partial
/// faces) for four vertices at normalized face coordinates `verts` (`[u, v]`
/// in `[0, 1]²`). Computes `LightCoordsUtil.smoothWeightedBlend` in
/// sixteenths of a level and weighted shade, then packs to the 16-byte
/// quad's quarter-level and 5-step AO slots.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn shade_partial_verts(
    blocks: &[Block],
    sky: &[u8],
    blk: &[u8],
    base: isize,
    sd: isize,
    su: isize,
    sv: isize,
    face: usize,
    cubic: bool,
    verts: [[f32; 2]; 4],
) -> (u64, u64, u64) {
    let (corners, shades) = shade_corners_raw(blocks, sky, blk, base, sd, su, sv, face, cubic);
    let mut out_lights = [(0u32, 0u32); 4];
    let mut out_shades = [0u32; 4];
    for (k, [fu, fv]) in verts.into_iter().enumerate() {
        let w = corner_weights(fu, fv);
        let (s16, b16) = smooth_weighted_blend(corners, w);
        // Round sixteenths to nearest quarter level (0..=60).
        out_lights[k] = (((s16 + 2) >> 2).min(60), ((b16 + 2) >> 2).min(60));
        let sh = shades[0] as f32 * w[0] + shades[1] as f32 * w[1] + shades[2] as f32 * w[2] + shades[3] as f32 * w[3];
        out_shades[k] = (sh.round() as u32).min(4);
    }
    pack_corners(out_lights, out_shades)
}

/// Brightness proxy per corner for picking the triangulation diagonal:
/// whether to split along the other diagonal so AO and light gradients
/// stay symmetric (avoids the classic anisotropy artefact). v1.2 Track 9:
/// in quarter levels with word 3 (`extra`); a quad whose word 3 is 0 flips
/// as before.
#[inline(always)]
fn flip_corners(ao: u32, light: u32, extra: u32) -> u32 {
    let bright = |c: u32| {
        let a = if extra >> (28 + c) & 1 == 1 { 0 } else { (ao >> (c * 2) & 3) + 1 };
        let q = extra >> (c * 4);
        a * 64 + (light >> (c * 8) & 15) * 4 + (q & 3) + (light >> (c * 8 + 4) & 15) * 4 + (q >> 2 & 3)
    };
    (bright(0) + bright(2) < bright(1) + bright(3)) as u32
}

/// [`flip_corners`] for a quad with whole light levels.
#[inline(always)]
fn flip_diagonal(ao: u32, light: u32) -> u32 {
    flip_corners(ao, light, 0)
}

/// v1.2 Track 9: Java's fluid light (`FluidRenderer.getLightCoords`), the
/// same at every corner: the larger sky and block levels of the fluid's
/// cell and the one above it (for its bottom face, of the cell below and
/// its own).
#[inline(always)]
fn fluid_light(blocks: &[Block], sky: &[u8], blk: &[u8], i: usize, face: usize) -> u64 {
    let other = if face == 3 { i - D * D } else { i + D * D };
    let (a, b) = (cell_light(blocks, sky, blk, i), cell_light(blocks, sky, blk, other));
    u64::from(a.0.max(b.0) | a.1.max(b.1) << 4) * 0x0101_0101
}

/// Enhanced graphics' fluid data for a fluid face (`fluid_data` in
/// `water.wgsl`), only with [`MeshInput::fluid_detail`]: faces with
/// different data don't merge, so without it fluids mesh as they did. It is
/// stored inverted in word 1's AO bits, which a fluid leaves at 0xFF, so a
/// face without any is the quad it was. A top's bits 0-2 are the direction of Java's flow
/// (`FlowingFluid.getFlow`) in eighths of a turn from +x toward +z, bit 3
/// says it flows (a source stays still), and bits 4-7 that a fall lands
/// beside it on +x, -x, +z or -z. A side's bit 4 says a fall passes it (the
/// same fluid is above), bit 5 that it rises out of lower fluid (the same
/// fluid is across it: a step, or the cell a fall lands in), and bit 7 that
/// its fall reaches fluid just below and across it.
const FLUID_FLOWS: u64 = 1 << 3;
const FLUID_FALL: u64 = 1 << 4;
const FLUID_STEP: u64 = 1 << 5;
const FLUID_LANDS: u64 = 1 << 7;
/// The fluid data's place in the merge key, above [`FLUID`].
const FLUID_DATA_SHIFT: u32 = 97;

#[inline]
fn fluid_data(blocks: &[Block], i: isize, face: usize, strides: [isize; 3]) -> u64 {
    let at = |o: isize| water_view(blocks[(i + o) as usize]);
    let b = at(0);
    let Some(fluid) = b.fluid() else { return 0 };
    let same = |c: Block| c.fluid() == Some(fluid);
    let (sx, sy, sz) = (strides[0], strides[1], strides[2]);
    // `FluidState.getOwnHeight`.
    let height = |c: Block| if same(c) { f32::from(8 - c.fluid_level().unwrap_or(0)) / 9.0 } else { 0.0 };
    let sides = [(sx, 1.0f32, 0.0f32), (-sx, -1.0, 0.0), (sz, 0.0, 1.0), (-sz, 0.0, -1.0)];
    match face {
        2 => {
            let mut data = 0;
            for (k, &(o, _, _)) in sides.iter().enumerate() {
                if same(at(o)) && same(at(o + sy)) {
                    data |= 1 << (4 + k);
                }
            }
            if b.fluid_level() == Some(0) && b != fluid.falling() {
                return data;
            }
            let own = height(b);
            let (mut x, mut z) = (0.0f32, 0.0f32);
            for (o, dx, dz) in sides {
                let n = at(o);
                let g = if same(n) {
                    own - height(n)
                } else if n.fluid().is_none() && !n.is_solid() && same(at(o - sy)) {
                    own - (height(at(o - sy)) - 0.888_888_9)
                } else {
                    0.0
                };
                x += dx * g;
                z += dz * g;
            }
            if x == 0.0 && z == 0.0 {
                return data;
            }
            let eighth = (z.atan2(x) / std::f32::consts::FRAC_PI_4).round() as i32;
            data | FLUID_FLOWS | eighth.rem_euclid(8) as u64
        }
        3 => 0,
        _ => {
            let o = [sx, -sx, 0, 0, sz, -sz][face];
            let fall = same(at(sy));
            let mut data = if fall { FLUID_FALL } else { 0 };
            if same(at(o)) {
                data |= FLUID_STEP;
            }
            if fall && same(at(o - sy)) {
                data |= FLUID_LANDS;
            }
            data
        }
    }
}

/// v1.2 Track 9: the quad record list of one pass. It takes four-word
/// quads, and three-word quads as they were before word 3 (word 3 zero:
/// whole light levels, no tint), so producers written for the 12-byte
/// format still push unchanged.
#[derive(Default)]
struct Quads(Vec<[u32; 4]>);

trait IntoQuad {
    fn quad(self) -> [u32; 4];
}

impl IntoQuad for [u32; 4] {
    fn quad(self) -> [u32; 4] {
        self
    }
}

impl IntoQuad for [u32; 3] {
    fn quad(self) -> [u32; 4] {
        [self[0], self[1], self[2], 0]
    }
}

impl Quads {
    fn push(&mut self, q: impl IntoQuad) {
        self.0.push(q.quad());
    }
}

impl std::ops::Deref for Quads {
    type Target = Vec<[u32; 4]>;
    fn deref(&self) -> &Vec<[u32; 4]> {
        &self.0
    }
}

impl std::ops::DerefMut for Quads {
    fn deref_mut(&mut self) -> &mut Vec<[u32; 4]> {
        &mut self.0
    }
}

/// v1.2 Track 9: the chunk's biome colours and the palette its quads name.
struct Tinter<'a> {
    tints: biome_tint::ChunkTints<'a>,
    palette: Vec<u32>,
    index: rustc_hash::FxHashMap<u32, u32>,
    /// Per kind, each column's tint bits once worked out (0 not yet).
    columns: [Option<Box<[u32; CHUNK_SIZE * CHUNK_SIZE]>>; 4],
}

impl<'a> Tinter<'a> {
    fn new(input: &'a MeshInput) -> Self {
        Self {
            tints: biome_tint::ChunkTints::new(&input.tints, (input.origin.x, input.origin.z), input.blend),
            palette: Vec::new(),
            index: Default::default(),
            columns: Default::default(),
        }
    }

    /// Word 3's tint bits for a face of `b` drawn with `layer` in local
    /// column `(x, z)`: its palette entry + 1, or 0 untinted.
    #[inline]
    fn bits(&mut self, b: Block, layer: u32, x: usize, z: usize) -> u32 {
        let kind = match biome_tint::block_tint(b) {
            BlockTint::None => return 0,
            BlockTint::WaterLayer
                if layer != u32::from(tex::WATER) && layer != u32::from(crate::world::utilities::t::CAULDRON_WATER) =>
            {
                return 0;
            }
            BlockTint::WaterLayer => TintKind::Water,
            BlockTint::Kind(kind) => kind,
        };
        self.kind_bits(kind, x, z)
    }

    /// [`Tinter::bits`] for the biome colour `kind` in column `(x, z)`.
    #[inline]
    fn kind_bits(&mut self, kind: TintKind, x: usize, z: usize) -> u32 {
        let at = x + z * CHUNK_SIZE;
        if let Some(column) = &self.columns[kind.index()]
            && column[at] != 0
        {
            return column[at];
        }
        let entry = (kind as u32) << 24 | self.tints.get(kind, x, z);
        let bits = self.entry_bits(entry);
        self.columns[kind.index()].get_or_insert_with(|| Box::new([0; CHUNK_SIZE * CHUNK_SIZE]))[at] = bits;
        bits
    }

    /// The tint bits naming palette `entry` (a kind over a colour).
    #[inline]
    fn entry_bits(&mut self, entry: u32) -> u32 {
        let next = self.palette.len() as u32;
        let i = *self.index.entry(entry).or_insert_with(|| {
            self.palette.push(entry);
            next
        });
        // Twelve bits: 4095 entries (a chunk's 1024 columns rarely give
        // more than one per kind); a fuller palette repeats its last.
        (i.min(TINT_MAX - 1) + 1) << TINT_SHIFT
    }

    /// v1.8 Track 3: the tint bits of a resource pack model's face
    /// ([`crate::resource_pack::models::BlockFace::tint`]): none, a biome
    /// colour by kind, or a fixed colour, which the palette holds as a
    /// grass entry (the pack's art is painted in grass's reference colour).
    #[inline]
    fn pack_bits(&mut self, tint: u32, x: usize, z: usize) -> u32 {
        use crate::resource_pack::models::TINT_CONSTANT;
        if tint & TINT_CONSTANT != 0 {
            return self.entry_bits((TintKind::Grass as u32) << 24 | tint & 0xFF_FFFF);
        }
        let kind = match tint {
            0 => return 0,
            1 => TintKind::Grass,
            2 => TintKind::Foliage,
            3 => TintKind::DryFoliage,
            _ => TintKind::Water,
        };
        debug_assert_eq!(kind as u32, tint);
        self.kind_bits(kind, x, z)
    }
}

/// Word 3's tint field.
const TINT_SHIFT: u32 = 16;
const TINT_MAX: u32 = 4095;

/// Word 1 flag of a detail quad (see the module docs).
const DETAIL: u32 = 1 << 31;

const KIND_SHIFT: u64 = 24;
const AO_SHIFT: u64 = 16;
const LIGHT_SHIFT: u64 = 32;
const PRESENT: u64 = 1 << 31;
/// Top drop of a low block (see `Block::top_drop`), in 1/16 block, above
/// the 12 layer bits, AO and kind.
const DROP_SHIFT: u64 = 26;
/// v1.0 final track F3: a full cube's random variant group
/// ([`variants::group`]) in the merge key's four spare bits above the
/// layer, so faces of different groups never merge.
const GROUP_SHIFT: u64 = 12;
/// Word 1 bits of a normal quad's variant group (see the module docs).
const WORD_GROUP_SHIFT: u32 = 25;
/// v1.0 second gap round R7c: layer bit 12 of a normal or cross quad, for
/// the dappled forest's tinted layers (4352..): word 1 bit 29, and bit 15
/// of the merge key (the variant group uses its bits 12-13).
const WORD_LAYER_BIT_12: u32 = 29;
const LAYER_BIT_12_SHIFT: u64 = 15;
/// v1.9 Track 1: layer bit 12 of a plain detail quad (a box face, a rail or
/// frogspawn: every detail quad but a fine quad, a model face (code 29) and
/// a baked Java face (code 30)), word 0 bit 31, so that stairs and walls
/// can draw layers from 4096. Their diagonal, which that bit held, is
/// [`flip_corners`] of their words 1-3, which `chunk.wgsl`'s `detail_flip`
/// works out again.
const WORD_DETAIL_LAYER_BIT_12: u32 = 31;
/// A flat model face uses only five of word 1's eight AO bits for depth.
const WORD_MODEL_LAYER_BIT_12: u32 = 13;
/// v1.2 Track 9: the merge key is 128 bits: word 3 in bits 64-95, and a
/// fluid surface's flag (its AO bits holding its drop) in bit 96.
const WORD3_SHIFT: u32 = 64;
const FLUID: u128 = 1 << 96;
/// A fluid's face against something see-through, such as the sea under ice:
/// it stays a quad of one cell, above the fluid data of the merge key.
const FLUID_TOUCHES: u128 = 1 << 105;

/// Whether a face against `n` is seen through `n`'s own blended faces.
/// Those are sorted cell by cell. A patch of four by four cells has one
/// centre, which is nearer the camera than the cells over its far part, so
/// it was drawn after them and covered them.
fn blends_over_fluid(n: Block) -> bool {
    n.fluid().is_none()
        && (n.kind() == RenderKind::Translucent || material::Coverage::shaped(n) as usize == TRANSLUCENT)
}

/// What face culling and water surfaces see: waterlogged blocks are water
/// (their own model is added separately), except a waterlogged cube that
/// hides its water (a chest, drawn here as a full block).
#[inline(always)]
fn water_view(b: Block) -> Block {
    if b.is_waterlogged() && !b.is_opaque() { Block::WATER } else { b }
}

/// [`mesh_region`]'s fast path (2026-11-30 performance work): per block
/// state, whether its cell draws nothing in the face sweep (air and other
/// invisible states that hold no fluid), whether it is a plain opaque cube
/// (no fluid, no water, no model of its own), and whether, as a neighbour,
/// it hides a plain cube's face (an opaque state as the sweep sees it,
/// through [`water_view`]). Cells it settles are the ones the general path
/// gives no quad and collects nothing for; everything else (fluids,
/// waterlogged blocks, baked and detailed models) takes the general path.
const SWEEP_SKIP: u8 = 1;
const SWEEP_PLAIN: u8 = 2;
const SWEEP_HIDES: u8 = 4;

fn sweep_classes() -> &'static [u8] {
    static CLASSES: std::sync::OnceLock<Box<[u8]>> = std::sync::OnceLock::new();
    CLASSES.get_or_init(|| {
        crate::mods::content::seal();
        (0..crate::world::block::STATE_CAPACITY)
            .map(|id| {
                let b = Block(id as u16);
                let plain = !b.is_waterlogged() && b.fluid().is_none();
                let mut class = 0;
                if plain && matches!(b.kind(), RenderKind::Invisible | RenderKind::Undrawn) {
                    class |= SWEEP_SKIP;
                }
                if plain && b.kind() == RenderKind::Opaque && !java_uv::cube_model(b) {
                    class |= SWEEP_PLAIN;
                }
                if water_view(b).kind() == RenderKind::Opaque {
                    class |= SWEEP_HIDES;
                }
                class
            })
            .collect()
    })
}

/// What the face sweep draws of a state that is one cube and nothing else:
/// full height, no fluid or water, no model of its own and no light on its
/// faces but what falls on them. [`mesh_region`] takes these, most of what
/// it draws, straight from the table; every other state has `keys` of 0 and
/// takes the general path.
#[derive(Clone, Copy)]
struct Look {
    /// The merge key's low half for each face, all but its AO and light.
    keys: [u32; 6],
    tint: Option<TintKind>,
}

impl Look {
    const NONE: Self = Self { keys: [0; 6], tint: None };

    fn of(b: Block) -> Self {
        let kind = match b.kind() {
            RenderKind::Opaque if !java_uv::cube_model(b) => 0,
            RenderKind::Cutout if !java_uv::cutout_model(b) => 1,
            RenderKind::Translucent if !b.is_nether_portal() => 2,
            _ => return Self::NONE,
        };
        let tint = match biome_tint::block_tint(b) {
            BlockTint::None => None,
            BlockTint::Kind(kind) => Some(kind),
            BlockTint::WaterLayer => return Self::NONE,
        };
        if b.is_waterlogged() || b.fluid().is_some() || b.top_drop() > 0 || emissive(b) {
            return Self::NONE;
        }
        let group = if kind == 0 { variants::group(b) as u64 } else { 0 };
        let keys = b
            .info()
            .tex
            .map(|layer| (PRESENT | kind << KIND_SHIFT | layer_key(u64::from(layer)) | group << GROUP_SHIFT) as u32);
        Self { keys, tint }
    }

    fn table() -> &'static [Self] {
        static LOOKS: std::sync::OnceLock<Box<[Look]>> = std::sync::OnceLock::new();
        LOOKS.get_or_init(|| {
            crate::mods::content::seal();
            (0..crate::world::block::STATE_CAPACITY).map(|id| Self::of(Block(id as u16))).collect()
        })
    }
}

/// A texture layer in the merge key. R7c: its bit 12 (the dappled tint's
/// layers) goes in key bit 15, above the variant group's two bits.
#[inline(always)]
fn layer_key(layer: u64) -> u64 {
    (layer & 0xFFF) | (layer >> 12 & 1) << LAYER_BIT_12_SHIFT
}

/// The cells each face sweep has to look at, as bits: most of a chunk is air
/// or rock buried in rock, which [`sweep_classes`] settles 32 cells at a
/// time. Rows run along x: bit `x` of row `(y, z)`.
struct Sweep {
    /// Cells that aren't [`SWEEP_SKIP`], and the [`SWEEP_PLAIN`] ones.
    visit: [[u32; CHUNK_SIZE]; CHUNK_SIZE],
    plain: [[u32; CHUNK_SIZE]; CHUNK_SIZE],
    /// [`SWEEP_HIDES`] cells, with one cell around the chunk: bit `x + 1` of
    /// row `(y + 1, z + 1)`.
    hides: [[u64; CHUNK_SIZE + 2]; CHUNK_SIZE + 2],
}

impl Sweep {
    fn new(blocks: &[Block], pack_states: &[u32]) -> Self {
        const ROW: usize = CHUNK_SIZE + 2;
        let classes = sweep_classes();
        let class = |b: Block| {
            let class = classes[usize::from(b.0)];
            // A cell a resource pack draws is always looked at, whatever is
            // round it ([`mesh_region`] collects it).
            if pack_states.get(usize::from(b.0)).is_some_and(|&s| s != 0) { class & SWEEP_HIDES } else { class }
        };
        let mut out =
            Self { visit: [[0; CHUNK_SIZE]; CHUNK_SIZE], plain: [[0; CHUNK_SIZE]; CHUNK_SIZE], hides: [[0; ROW]; ROW] };
        for y in 0..ROW {
            for z in 0..ROW {
                let at = ridx(MARGIN - 1, y + MARGIN - 1, z + MARGIN - 1);
                let row: &[Block; ROW] = blocks[at..at + ROW].try_into().unwrap();
                // Bits 0-7 of each cell's class, spread into three masks.
                let (mut skip, mut plain, mut hides) = (0u64, 0u64, 0u64);
                if row.iter().fold(0, |m, b| m | (b.0 ^ row[0].0)) == 0 {
                    let class = class(row[0]);
                    let all = |bit: u8| if class & bit != 0 { (1 << ROW) - 1 } else { 0 };
                    (skip, plain, hides) = (all(SWEEP_SKIP), all(SWEEP_PLAIN), all(SWEEP_HIDES));
                } else {
                    for (x, &b) in row.iter().enumerate() {
                        let class = u64::from(class(b));
                        skip |= (class & 1) << x;
                        plain |= (class >> 1 & 1) << x;
                        hides |= (class >> 2 & 1) << x;
                    }
                }
                out.hides[y][z] = hides;
                if (1..=CHUNK_SIZE).contains(&y) && (1..=CHUNK_SIZE).contains(&z) {
                    out.visit[y - 1][z - 1] = !(skip >> 1) as u32;
                    out.plain[y - 1][z - 1] = (plain >> 1) as u32;
                }
            }
        }
        out
    }

    /// The cells `face`'s sweep looks at, as it runs: `[slice][vv]`, bit
    /// `uu`. The rest are air, or plain cubes against a block that hides
    /// that face.
    fn face(&self, face: usize) -> [[u32; CHUNK_SIZE]; CHUNK_SIZE] {
        // Rows along x, first as `[y][z]`.
        let row = |y: usize, z: usize| {
            let hides = match face {
                0 => self.hides[y + 1][z + 1] >> 2,
                1 => self.hides[y + 1][z + 1],
                2 => self.hides[y + 2][z + 1] >> 1,
                3 => self.hides[y][z + 1] >> 1,
                4 => self.hides[y + 1][z + 2] >> 1,
                _ => self.hides[y + 1][z] >> 1,
            };
            self.visit[y][z] & !(self.plain[y][z] & hides as u32)
        };
        match face / 2 {
            // Slices of x, rows of z along y.
            0 => {
                let mut out = [[0; CHUNK_SIZE]; CHUNK_SIZE];
                for z in 0..CHUNK_SIZE {
                    let mut plane = std::array::from_fn(|y| row(y, z));
                    if plane != [0; CHUNK_SIZE] {
                        transpose(&mut plane);
                        for (slice, bits) in out.iter_mut().zip(plane) {
                            slice[z] = bits;
                        }
                    }
                }
                out
            }
            // Slices of y, rows of x along z.
            1 => std::array::from_fn(|y| {
                let mut plane = std::array::from_fn(|z| row(y, z));
                if plane != [0; CHUNK_SIZE] {
                    transpose(&mut plane);
                }
                plane
            }),
            // Slices of z, rows of y along x.
            _ => std::array::from_fn(|z| std::array::from_fn(|y| row(y, z))),
        }
    }
}

/// Swaps the rows and columns of a 32 × 32 bit matrix, in place.
fn transpose(m: &mut [u32; 32]) {
    let (mut half, mut low) = (16, 0x0000_FFFFu32);
    while half != 0 {
        let mut k = 0;
        while k < 32 {
            let swap = ((m[k] >> half) ^ m[k + half]) & low;
            m[k] ^= swap << half;
            m[k + half] ^= swap;
            k = (k + half + 1) & !half;
        }
        half >>= 1;
        low ^= low << half;
    }
}

/// The boxes of the shaped block `b` at region index `i`.
fn shaped_boxes(blocks: &[Block], i: usize, b: Block) -> Boxes {
    // v1.2 Track 6 (GEN-05e): Java's `block/conduit` model has no
    // elements; `ConduitRenderer` draws the shell while the conduit is
    // inactive (`entity::model::build_conduits`).
    if crate::world::conduit::owns(b.0) {
        return Boxes::new();
    }
    let at = |d: glam::IVec3| {
        blocks[(i as isize + d.x as isize + d.y as isize * (D * D) as isize + d.z as isize * D as isize) as usize]
    };
    if matches!(b.shaped(), Some(crate::world::block::Shaped::Redstone)) {
        return shape::redstone_shape(b, at);
    }
    let neighbour = |f: Facing| at(f.offset());
    let below = i.checked_sub(D * D).map(|j| blocks[j]).unwrap_or(Block::AIR);
    let mut boxes = shape::shape_with(b, neighbour, below, shape::Above::read(b, at));
    if let Some((facing, head)) = crate::world::colour_blocks::straw_bed::decode(b.0) {
        for bx in crate::world::colour_blocks::straw_bed::strand_boxes(facing, head).as_slice() {
            boxes.push(*bx);
        }
    }
    // v1.0 gap Track 7: planes that are drawn but never collide: a leafy
    // bamboo's crossed leaves and the potted bamboo's leaf.
    let canonical = b.canonical();
    if let Some(planes) = crate::world::overworld_blocks::bamboo_leaf_planes(canonical) {
        planes.into_iter().for_each(|p| boxes.push(p));
    } else if crate::world::utilities::is_potted_bamboo(canonical) {
        debug_assert_eq!(boxes.as_slice().len(), crate::world::utilities::POTTED_BAMBOO_LEAF_BOX);
        boxes.push(crate::world::utilities::POTTED_BAMBOO_LEAF_PLANE);
    }
    boxes
}

/// v1.0 gap track 6e: detail plane codes 17-24, a face on the cell's edge
/// with Java's UV symmetry `code - 17` ([`java_uv`]).
const PLANE_JAVA_UV: u32 = 17;
/// v1.0 gap track 6e: detail plane codes 25-28, a rail's plane at 1/16
/// sloping east, west, north or south.
const PLANE_SLOPE: u32 = 25;
/// v1.0 gap track 6f: each face's neighbour offset (x, y, z), faces +X,
/// -X, +Y, -Y, +Z, -Z.
const FACE_OFFSET: [[isize; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
/// v1.0 gap track 6f: detail plane code 29, a face of a Java model drawn
/// without ambient occlusion ([`java_uv::ModelFace`]): the AO bits hold its
/// depth code (0-16 sixteenths, 17 Java's 0.001, 18 its 15.999; v1.12
/// Track 7: 19 a tenth of a sixteenth, 20 15.9 sixteenths), the spare
/// bits its UV symmetry, and the light word its one light (bits 0-7) and
/// texel offset (bits 8-11 u, 12-15 v).
const PLANE_MODEL: u32 = 29;

// v1.0 gap track 6c: fine-quad coordinate codes (`chunk.wgsl`'s
// `fine_coord`): sixteenths 0, 0.8, 6.5, 7, 9, 9.5, 15.2 and 16 for bounds,
// and 8 for a plane only.
const FINE_0: u32 = 0;
const FINE_0_8: u32 = 1;
const FINE_6_5: u32 = 2;
const FINE_7: u32 = 3;
const FINE_9: u32 = 4;
const FINE_9_5: u32 = 5;
const FINE_15_2: u32 = 6;
const FINE_16: u32 = 7;
const FINE_8: u32 = 8;

/// v1.0 gap track 6c: a fine quad (see the module docs) of the cell
/// `[x, y, z]` facing `face`, its plane and `[lo u, hi u, lo v, hi v]` as
/// coordinate codes.
#[allow(clippy::too_many_arguments)]
fn fine_quad(
    [x, y, z]: [usize; 3],
    face: u32,
    layer: u32,
    plane: u32,
    r: [u32; 4],
    leaf: bool,
    ao: u32,
    light: u32,
) -> [u32; 3] {
    [
        (x | y << 6 | z << 12) as u32
            | (layer >> 8 & 1) << 5
            | (layer >> 9 & 1) << 11
            | (layer >> 10 & 1) << 17
            | (layer >> 11 & 1) << 18
            | 3 << 19
            | face << 21
            | plane << 24
            | u32::from(leaf) << 28
            | flip_diagonal(ao, light) << 31,
        (layer & 255) | ao << 8 | r[0] << 16 | r[1] << 19 | r[2] << 22 | r[3] << 25 | DETAIL,
        light,
    ]
}

/// v1.0 second gap round R6: detail plane code 30, a face of a Java model
/// baked whole ([`java_uv::JFace`]), named by its index in the shader's
/// face table.
const PLANE_JAVA_FACE: u32 = 30;

/// v1.9 Track 1: whether `q` is a plain detail quad, whose word 0 bit
/// 31 is its layer bit 12 ([`WORD_DETAIL_LAYER_BIT_12`]) rather than
/// its diagonal.
#[cfg(test)]
fn plain_detail(q: [u32; 4]) -> bool {
    let code = q[1] >> 26 & 31;
    q[1] & DETAIL != 0 && q[0] >> 18 & 7 < 6 && code != PLANE_MODEL && code != PLANE_JAVA_FACE
}

/// Decode the same layer as the terrain shader. This is also used for
/// shadow dependencies when an animated pack changes a cutout's shape.
pub fn quad_layer(q: [u32; 4]) -> u16 {
    let word = q[1];
    if word & DETAIL == 0 {
        return ((word & 255) | (word >> 21 & 15) << 8 | (word >> WORD_LAYER_BIT_12 & 1) << 12) as u16;
    }
    let fine = (q[0] >> 18 & 7) >= 6;
    let top = if fine { q[0] >> 18 & 1 } else { q[0] >> 30 & 1 };
    let bit_12 = if fine {
        0
    } else {
        match word >> 26 & 31 {
            PLANE_MODEL => word >> WORD_MODEL_LAYER_BIT_12 & 1,
            PLANE_JAVA_FACE => word >> 25 & 1,
            _ => q[0] >> WORD_DETAIL_LAYER_BIT_12,
        }
    };
    ((q[1] & 255) | (q[0] >> 5 & 1) << 8 | (q[0] >> 11 & 1) << 9 | (q[0] >> 17 & 1) << 10 | top << 11 | bit_12 << 12)
        as u16
}

/// v1.0 second gap round R6: the region index beside `i` across face `f`.
fn beside(i: usize, f: usize) -> usize {
    let o = FACE_OFFSET[f];
    (i as isize + o[0] + o[1] * (D * D) as isize + o[2] * D as isize) as usize
}

/// v1.0 second gap round R6: the baked Java faces of the shaped cell `i`
/// (block `b`) that the face pass `face` draws: its faces pointing that way
/// in the block's pass `pass`, and on the first pass its turned faces in
/// the double-sided cross pass (the shader culls their backs). A face is
/// culled by its cullface, or when it lies on the cell's edge against an
/// opaque neighbour. Lit as Java lights it: with ambient occlusion from
/// the front cell (the neighbour for a face on the edge, else the cell
/// itself), each vertex taking the corner it is nearest, or flat when the
/// model has `ambientocclusion: false` or the block emits light
/// (`ModelBlockRenderer`).
#[allow(clippy::too_many_arguments)]
fn push_java_faces(
    out: &mut [Quads; PASSES],
    blocks: &[Block],
    sky: &[u8],
    blk: &[u8],
    tinter: &mut Tinter,
    i: usize,
    b: Block,
    jm: java_uv::JModel,
    face: usize,
    pass: usize,
) {
    let (x, y, z) = (i % D - MARGIN, i / (D * D) - MARGIN, i / D % D - MARGIN);
    let strides = [1isize, (D * D) as isize, D as isize];
    let emits = b.emission() > 0;
    for &id in jm.faces {
        let f = java_uv::jface(id);
        let dir = usize::from(f.dir);
        if if f.turned() { face != 0 } else { dir != face } {
            continue;
        }
        if f.cull < 6 {
            let n = blocks[beside(i, usize::from(f.cull))];
            if n.is_opaque() || cactus_join(b, n, f.cull) {
                continue;
            }
        }
        let edge = f.on_edge();
        let cubic = edge || jm.cubic();
        let front = if cubic { beside(i, dir) } else { i };
        if edge && blocks[front].is_opaque() {
            continue;
        }
        let base = u32::from(b.info().tex[dir]);
        let layer = jm.layer(b, f, base);
        let tint = if jm.untinted(f) { 0 } else { tinter.bits(b, layer, x, z) };
        let (ao, light, extra) = if emissive(b) {
            // v1.10 Track 5 (ENV-05): `prepareQuadFlat` reads the
            // block's own (emissive) state: full bright.
            (0xFF, FULL_BRIGHT, 0)
        } else if f.no_ao() || emits || jm.flat() {
            // `tesselateFlat`: the cell on the side that would hide it.
            let front = if jm.cubic() { beside(i, usize::from(f.cull)) } else { front };
            (0xFF, u32::from(sky[front] | blk[front] << 4) * 0x0101_0101, 0)
        } else {
            let d = dir / 2;
            let (u, v) = ((d + 1) % 3, (d + 2) % 3);
            let sd = if dir % 2 == 0 { strides[d] } else { -strides[d] };
            // v1.3 Track 4 (ENV-05): Java's weighted blend at each vertex's
            // (u, v) position in the cell, instead of snapping to the nearest
            // corner.
            let verts = f.pos.map(|p| [f32::from(p[u]) / java_uv::J_UNIT, f32::from(p[v]) / java_uv::J_UNIT]);
            let (ao, light, extra) =
                shade_partial_verts(blocks, sky, blk, front as isize, sd, strides[u], strides[v], dir, cubic, verts);
            (ao as u32, light as u32, extra as u32)
        };
        let pass = if f.turned() {
            CROSS
        } else if jm.cutout() && pass == OPAQUE {
            CUTOUT
        } else {
            pass
        };
        let id = u32::from(id);
        out[pass].push([
            (x | y << 6 | z << 12) as u32
                | (layer >> 8 & 1) << 5
                | (layer >> 9 & 1) << 11
                | (layer >> 10 & 1) << 17
                | (dir as u32) << 18
                | (id & 511) << 21
                | (layer >> 11 & 1) << 30
                | flip_corners(ao, light, extra) << 31,
            (layer & 255) | ao << 8 | (id >> 9 & 511) << 16 | (layer >> 12 & 1) << 25 | PLANE_JAVA_FACE << 26 | DETAIL,
            light,
            extra | tint,
        ]);
    }
}

/// v1.7 Track 3: the faces of a resource pack's model for the cell `i`
/// that the face pass `face` draws, as [`push_java_faces`] draws the
/// game's baked Java faces (plane code 30), naming them by their index in
/// the shader's face table (`first` for `faces[0]`, past the game's own):
/// its faces pointing that way in their pass, and on the first sweep its
/// turned faces with the same material as the unturned ones. A face is culled by its
/// cullface as Java's `Block.shouldRenderFace` culls it (an opaque
/// neighbour, or the same self-culling block), or when it lies on the
/// cell's edge against an opaque neighbour. Lit with ambient occlusion
/// unless `flat` (the block's first model part has `ambientocclusion:
/// false`) or the block emits light (`ModelBlockRenderer.tesselateBlock`),
/// and never under its element's `light_emission`; tinted by the source
/// its `tintindex` picks (v1.8 Track 3).
#[allow(clippy::too_many_arguments)]
fn push_pack_faces(
    out: &mut [Quads; PASSES],
    turned_passes: &mut u8,
    blocks: &[Block],
    sky: &[u8],
    blk: &[u8],
    tinter: &mut Tinter,
    i: usize,
    faces: &[crate::resource_pack::models::BlockFace],
    first: u32,
    face: usize,
    flat: bool,
) {
    use crate::resource_pack::models::{FLAG_TURNED, UNIT};
    let (x, y, z) = (i % D - MARGIN, i / (D * D) - MARGIN, i / D % D - MARGIN);
    let strides = [1isize, (D * D) as isize, D as isize];
    let b = blocks[i];
    let emits = b.emission() > 0;
    for (n, f) in faces.iter().enumerate() {
        let dir = usize::from(f.dir);
        let turned = f.flags & FLAG_TURNED != 0;
        if if turned { face != 0 } else { dir != face } {
            continue;
        }
        if f.cull < 6 {
            let n = blocks[beside(i, usize::from(f.cull))];
            if !face_visible(b, n) || pane_join(b.canonical(), n) || cactus_join(b, n, f.cull) {
                continue;
            }
        }
        let edge = f.on_edge();
        let front = if edge { beside(i, dir) } else { i };
        if edge && blocks[front].is_opaque() {
            continue;
        }
        let layer = u32::from(f.layer);
        let tint = if f.tint != 0 { tinter.pack_bits(f.tint, x, z) } else { 0 };
        let (ao, light, extra) = if emissive(b) {
            (0xFF, FULL_BRIGHT, 0)
        } else if flat || emits {
            (0xFF, u32::from(sky[front] | blk[front] << 4) * 0x0101_0101, 0)
        } else {
            let d = dir / 2;
            let (u, v) = ((d + 1) % 3, (d + 2) % 3);
            let sd = if dir % 2 == 0 { strides[d] } else { -strides[d] };
            let verts = f.pos.map(|p| [f32::from(p[u]) / UNIT, f32::from(p[v]) / UNIT]);
            let (ao, light, extra) =
                shade_partial_verts(blocks, sky, blk, front as isize, sd, strides[u], strides[v], dir, edge, verts);
            (ao as u32, light as u32, extra as u32)
        };
        let (light, extra) = if f.emission > 0 { emit(light, extra, u32::from(f.emission)) } else { (light, extra) };
        let pass = usize::from(f.pass);
        if turned {
            *turned_passes |= 1 << pass;
        }
        let id = first + n as u32;
        out[pass].push([
            (x | y << 6 | z << 12) as u32
                | (layer >> 8 & 1) << 5
                | (layer >> 9 & 1) << 11
                | (layer >> 10 & 1) << 17
                | (dir as u32) << 18
                | (id & 511) << 21
                | (layer >> 11 & 1) << 30
                | flip_corners(ao, light, extra) << 31,
            (layer & 255) | ao << 8 | (id >> 9 & 511) << 16 | (layer >> 12 & 1) << 25 | PLANE_JAVA_FACE << 26 | DETAIL,
            light,
            extra | tint,
        ]);
    }
}

/// v1.8 Track 3: a quad's light words with no corner under `level` of sky
/// or block light (`LightCoordsUtil.lightCoordsWithEmission`, which a
/// model element's `light_emission` applies to each vertex): word 2's
/// whole levels and word 3's quarter levels, as [`pack_corners`] lays
/// them out.
#[inline]
fn emit(mut light: u32, mut extra: u32, level: u32) -> (u32, u32) {
    for c in 0..4 {
        for (whole, quarter) in [(c * 8, c * 4), (c * 8 + 4, c * 4 + 2)] {
            if light >> whole & 15 < level {
                light = light & !(15 << whole) | level << whole;
                extra &= !(3 << quarter);
            }
        }
    }
    (light, extra)
}

/// Lights and meshes one chunk.
pub fn build(input: &MeshInput, region: &mut Region) -> MeshData {
    debug_assert!(input.light_sources.is_none(), "mesh input light not resolved");
    region.fill(&input.neighbors);
    for c in &input.models {
        let (x, y, z) = (c.x as usize + MARGIN, c.y as usize + MARGIN, c.z as usize + MARGIN);
        region.blocks[ridx(x, y, z)] = Block::AIR;
    }
    region.copy_light(&input.light);
    let mut tinter = Tinter::new(input);
    let mut mesh = mesh_region(region, &mut tinter, input);
    // Entry bits saturate at TINT_MAX. Later colours cannot be
    // referenced, even on a chunk with a different tint in every cell.
    tinter.palette.truncate(TINT_MAX as usize);
    mesh.tints = tinter.palette;
    #[cfg(test)]
    let mesh = MeshData {
        block_light: Region::centre_light(&region.block_light),
        sky_light: Region::centre_light(&region.sky),
        ..mesh
    };
    mesh
}

/// Greedy-meshes the centre chunk of a lit region.
fn mesh_region(r: &mut Region, tinter: &mut Tinter, input: &MeshInput) -> MeshData {
    let origin = input.origin;
    let fluid_detail = input.fluid_detail;
    let pack = input.pack.as_deref().map(|p| &p.blocks).filter(|p| !p.ids.is_empty());
    let pack_states: &[u32] = pack.map_or(&[], |p| &p.state);
    // Freeze the cells to draw while MOVING is still invisible. The moving
    // renderer owns both piston parts. Only then let neighbouring boxes,
    // bar layouts and pack models see the extended base in worker scratch.
    let sweep = Sweep::new(&r.blocks, pack_states);
    for &(local, base) in &input.piston_bases {
        let p = (local + glam::IVec3::splat(MARGIN as i32)).as_uvec3();
        r.blocks[ridx(p.x as usize, p.y as usize, p.z as usize)] = base;
    }
    let blocks = &r.blocks[..];
    let (sky, blk) = (&r.sky[..], &r.block_light[..]);
    let mut out: [Quads; PASSES] = Default::default();
    let mut turned_passes = 0;
    // Where each (pass, face) run of `out` starts, in face order.
    let mut face_start = [[0usize; 7]; PASSES];
    let strides = [1isize, (D * D) as isize, D as isize]; // x, y, z
    let mut mask = [0u128; CHUNK_SIZE * CHUNK_SIZE];
    // Region indices of cross-shaped blocks, and of shaped blocks with
    // their boxes, collected during the +X sweep.
    let mut cross_cells = Vec::new();
    let mut shaped_cells: Vec<(usize, Boxes)> = Vec::new();
    // v1.0 gap track 6f: each shaped cell's Java model faces, if the game
    // draws its whole model from the jar, found once (on the +X pass, when
    // the cells are all collected) for the six passes.
    let mut model_cells: Vec<Option<&'static [java_uv::ModelFace]>> = Vec::new();
    // v1.0 second gap round R6: each shaped cell's baked Java faces, if any.
    let mut java_cells: Vec<Option<java_uv::JModel>> = Vec::new();
    // v1.7 Track 3: the states a resource pack's models take over (empty
    // without packs), the cells holding them, and each cell's picked face
    // ranges (found on the +X pass, for the six passes).
    let looks = Look::table();
    let mut pack_cells: Vec<usize> = Vec::new();
    let mut pack_ranges: Vec<(usize, u32, u32, bool)> = Vec::new();

    for face in 0..6 {
        for (starts, quads) in face_start.iter_mut().zip(&out) {
            starts[face] = quads.len();
        }
        let d = face / 2;
        let positive = face % 2 == 0;
        let (u, v) = ((d + 1) % 3, (d + 2) % 3);
        let sd = if positive { strides[d] } else { -strides[d] };
        let (su, sv) = (strides[u], strides[v]);

        let cells = sweep.face(face);
        for (slice, rows) in cells.iter().enumerate() {
            // The row cells holding a key, one bit each.
            let mut present = [0u32; CHUNK_SIZE];
            for (vv, &row) in rows.iter().enumerate() {
                let mut p = [0usize; 3];
                p[d] = slice + MARGIN;
                p[u] = MARGIN;
                p[v] = vv + MARGIN;
                let first = ridx(p[0], p[1], p[2]) as isize;
                let mut left = row;
                while left != 0 {
                    let uu = left.trailing_zeros() as usize;
                    left &= left - 1;
                    let i = first + uu as isize * su;
                    let raw = blocks[i as usize];
                    // v1.7 Track 3: a pack's model draws the block (and
                    // nothing of the game's shape); its water still meshes.
                    let taken = !pack_states.is_empty() && pack_states[usize::from(raw.0)] != 0;
                    let look = &looks[usize::from(raw.0)];
                    if look.keys[face] != 0 && !taken {
                        let ni = i + sd;
                        if face_visible(raw, water_view(blocks[ni as usize])) {
                            let (ao, light, extra) = shade_corners(blocks, sky, blk, ni, sd, su, sv, face, true);
                            let tint = look.tint.map_or(0, |kind| {
                                let (x, z) = match d {
                                    0 => (slice, vv),
                                    1 => (vv, uu),
                                    _ => (uu, slice),
                                };
                                tinter.kind_bits(kind, x, z)
                            });
                            mask[vv * CHUNK_SIZE + uu] =
                                u128::from(u64::from(look.keys[face]) | ao << AO_SHIFT | light << LIGHT_SHIFT)
                                    | u128::from(extra | u64::from(tint)) << WORD3_SHIFT;
                            present[vv] |= 1 << uu;
                        }
                        continue;
                    }
                    if taken {
                        if face == 0 {
                            pack_cells.push(i as usize);
                        }
                        if !raw.is_waterlogged() {
                            continue;
                        }
                    }
                    // Waterlogged blocks mesh as water here; their own model
                    // joins the other cross-shaped or shaped blocks (a leaf
                    // or root cube, or a bottom slab, as one box).
                    if face == 0 && raw.is_waterlogged() && !raw.is_opaque() && !taken {
                        match raw.kind() {
                            // Barriers and lights draw just their water.
                            RenderKind::Undrawn => {}
                            // v1.0 second gap round R6b: wet sea pickles and
                            // small dripleaves are Java's baked models.
                            RenderKind::Cross if java_uv::cross_family(raw.canonical()) => {
                                shaped_cells.push((i as usize, Boxes::new()))
                            }
                            RenderKind::Shaped if side_cross(raw).is_some() => cross_cells.push(i as usize),
                            // v1.10 Track 5 (ENV-04b): a wet attached icicle's
                            // shell too.
                            RenderKind::Cross if java_uv::icicle_shell(raw.canonical()).is_some() => {
                                cross_cells.push(i as usize);
                                shaped_cells.push((i as usize, Boxes::new()));
                            }
                            RenderKind::Shaped => {
                                shaped_cells.push((i as usize, shaped_boxes(blocks, i as usize, raw)))
                            }
                            RenderKind::Cutout => shaped_cells.push((
                                i as usize,
                                Boxes::from_box(shape::Box16 { min: [0; 3], max: [16, 16 - raw.top_drop(), 16] }),
                            )),
                            _ => cross_cells.push(i as usize),
                        }
                    }
                    let b = water_view(raw);
                    let ni = i + sd;
                    let n = water_view(blocks[ni as usize]);
                    // Fluid surfaces sit lower than a full block unless more
                    // of the same fluid is stacked on top.
                    let drop_at = |idx: isize| -> u64 {
                        let f = water_view(blocks[idx as usize]);
                        if water_view(blocks[(idx + strides[1]) as usize]).fluid() == f.fluid() {
                            0
                        } else {
                            f.fluid_drop() as u64
                        }
                    };
                    let visible = if let Some(fluid) = b.fluid() {
                        if n.fluid() == Some(fluid) {
                            // Only a side stepping down to a lower level shows.
                            d != 1 && drop_at(ni) > drop_at(i)
                        } else {
                            !n.is_opaque()
                        }
                    } else {
                        match b.kind() {
                            // v1.0 gap Track 5c: a Nether portal is Java's
                            // plane along its axis, drawn with the shaped blocks.
                            RenderKind::Translucent if b.is_nether_portal() => {
                                if face == 0 {
                                    let along_x = crate::world::portal::along_x(
                                        b,
                                        blocks[i as usize + 1],
                                        blocks[i as usize - 1],
                                    );
                                    shaped_cells
                                        .push((i as usize, Boxes::from_box(crate::world::portal::plane(along_x))));
                                }
                                false
                            }
                            // v1.0 second gap round R6b: beds and vaults are
                            // Java's baked models, drawn with the shaped blocks.
                            RenderKind::Cutout if java_uv::cutout_model(b) => {
                                if face == 0 {
                                    shaped_cells.push((i as usize, Boxes::new()));
                                }
                                false
                            }
                            // Low blocks show their lowered top under anything.
                            RenderKind::Cutout if face == 2 && b.top_drop() > 0 => true,
                            // v1.0 second gap round R6: pistons and observers,
                            // whose sides turn with them in Java's models.
                            RenderKind::Opaque if java_uv::cube_model(b) => {
                                if face == 0 {
                                    shaped_cells.push((i as usize, Boxes::new()));
                                }
                                false
                            }
                            // Ice: the only translucent block that isn't a fluid.
                            RenderKind::Opaque | RenderKind::Cutout | RenderKind::Translucent => face_visible(b, n),
                            // v1.10 Track 5 (ENV-04b): an attached icicle's
                            // planes as a cross, its frost shell
                            // (`java_uv::icicle_shell`) with the shaped blocks.
                            RenderKind::Cross if face == 0 && java_uv::icicle_shell(b.canonical()).is_some() => {
                                cross_cells.push(i as usize);
                                shaped_cells.push((i as usize, Boxes::new()));
                                false
                            }
                            // v1.0 second gap round R6: stems and crops are
                            // Java's baked planes, drawn with the shaped blocks.
                            RenderKind::Cross if face == 0 && java_uv::cross_model(b.canonical()) => {
                                shaped_cells.push((i as usize, Boxes::new()));
                                false
                            }
                            RenderKind::Cross if face == 0 => {
                                cross_cells.push(i as usize);
                                false
                            }

                            RenderKind::Shaped if face == 0 && side_cross(b).is_some() => {
                                cross_cells.push(i as usize);
                                false
                            }
                            RenderKind::Shaped if face == 0 => {
                                shaped_cells.push((i as usize, shaped_boxes(blocks, i as usize, b)));
                                false
                            }
                            _ => false,
                        }
                    };
                    if visible {
                        let kind: u64 = match b.kind() {
                            RenderKind::Cutout => 1,
                            RenderKind::Translucent => 2,
                            _ => 0,
                        };
                        let (x, z) = match d {
                            0 => (slice, vv),
                            1 => (vv, uu),
                            _ => (uu, slice),
                        };
                        let base_layer = u32::from(b.info().tex[face]);
                        // v1.2 Track 9: fluids are lit flat as Java's
                        // `FluidRenderer` lights them, with no AO (their AO
                        // bits carry the surface drop); everything else by
                        // Java's smooth lighting.
                        let fluid = b.fluid().is_some();
                        let (ao, light, extra) = if fluid {
                            (drop_at(i), fluid_light(blocks, sky, blk, i as usize, face), 0)
                        } else if emissive(b) {
                            // v1.10 Track 5 (ENV-05): a magma block's faces
                            // full bright, flat (it emits light, so Java
                            // draws it without ambient occlusion).
                            (0xFF, u64::from(FULL_BRIGHT), 0)
                        } else if face == 2 && b.top_drop() > 0 {
                            // A low block's top lies inside its cell: Java's
                            // non-cubic face, sides read in the block's layer.
                            shade_corners(blocks, sky, blk, i, sd, su, sv, face, false)
                        } else {
                            shade_corners(blocks, sky, blk, ni, sd, su, sv, face, true)
                        };
                        let extra = extra | u64::from(tinter.bits(b, base_layer, x, z));
                        let layer = layer_key(u64::from(base_layer));
                        let drop = (b.top_drop() as u64) << DROP_SHIFT;
                        let group = if kind == 0 { variants::group(b) as u64 } else { 0 };
                        mask[vv * CHUNK_SIZE + uu] = u128::from(
                            PRESENT
                                | kind << KIND_SHIFT
                                | ao << AO_SHIFT
                                | layer
                                | group << GROUP_SHIFT
                                | drop
                                | light << LIGHT_SHIFT,
                        ) | u128::from(extra) << WORD3_SHIFT
                            | if fluid && fluid_detail {
                                FLUID | u128::from(fluid_data(blocks, i, face, strides)) << FLUID_DATA_SHIFT
                            } else if fluid {
                                FLUID
                            } else {
                                0
                            }
                            | if fluid && kind as usize == TRANSLUCENT && blends_over_fluid(n) {
                                FLUID_TOUCHES
                            } else {
                                0
                            };
                        present[vv] |= 1 << uu;
                    }
                }
            }

            // Greedy merge of identical keys into rectangles. Every cell's
            // key is taken out as its quad is made, so the next slice starts
            // with an empty mask.
            for vv in 0..CHUNK_SIZE {
                while present[vv] != 0 {
                    let uu = present[vv].trailing_zeros() as usize;
                    let key = mask[vv * CHUNK_SIZE + uu];
                    // Low blocks never merge: the shader only lowers a
                    // quad's upper edge. Bound the span sorted by one
                    // translucent centre. Keep glass at cell resolution,
                    // with the fluid it touches, and retain small patches
                    // on broad fluid surfaces.
                    let low = (key >> DROP_SHIFT) & 31 != 0;
                    let kind = ((key >> KIND_SHIFT) & 3) as usize;
                    let limit = if low {
                        1
                    } else if kind == TRANSLUCENT {
                        if key & FLUID != 0 && key & FLUID_TOUCHES == 0 { 4 } else { 1 }
                    } else {
                        CHUNK_SIZE
                    };
                    let mut w = 1;
                    while w < limit && uu + w < CHUNK_SIZE && mask[vv * CHUNK_SIZE + uu + w] == key {
                        w += 1;
                    }
                    let mut h = 1;
                    while h < limit && vv + h < CHUNK_SIZE {
                        let row = (vv + h) * CHUNK_SIZE + uu;
                        if mask[row..row + w].iter().any(|&k| k != key) {
                            break;
                        }
                        h += 1;
                    }
                    let quad = (u32::MAX >> (CHUNK_SIZE - w)) << uu;
                    for j in 0..h {
                        let row = (vv + j) * CHUNK_SIZE + uu;
                        mask[row..row + w].fill(0);
                        present[vv + j] &= !quad;
                    }

                    let word3 = (key >> WORD3_SHIFT) as u32;
                    let fluid_data = (key >> FLUID_DATA_SHIFT) as u32 & 0xFF;
                    let key = key as u64 as u128 | key & FLUID;
                    let layer = ((key & 0xFFF) | (key >> LAYER_BIT_12_SHIFT & 1) << 12) as u32;
                    // Fluids have no AO; their upper edge is lowered instead
                    // (their AO bits hold the surface drop).
                    let (corner_ao, drop) = if key & FLUID != 0 {
                        (0xFF, ((key >> AO_SHIFT) & 31) as u32)
                    } else {
                        (((key >> AO_SHIFT) & 0xFF) as u32, ((key >> DROP_SHIFT) & 31) as u32)
                    };
                    let flip = flip_corners(corner_ao, (key >> LIGHT_SHIFT) as u32, word3);
                    // A fluid's AO bits carry its data, inverted ([`fluid_data`]).
                    let ao_bits = if key & FLUID != 0 { !fluid_data & 0xFF } else { corner_ao };
                    let mut pos = [0u32; 3];
                    pos[d] = (slice + positive as usize) as u32;
                    pos[u] = uu as u32;
                    pos[v] = vv as u32;
                    out[kind].push([
                        pos[0]
                            | pos[1] << 6
                            | pos[2] << 12
                            | (face as u32) << 18
                            | (w as u32 - 1) << 21
                            | (h as u32 - 1) << 26
                            | flip << 31,
                        (layer & 255)
                            | ao_bits << 8
                            | drop << 16
                            | (layer >> 8 & 15) << 21
                            | (((key >> GROUP_SHIFT) & 7) as u32) << WORD_GROUP_SHIFT
                            | (layer >> 12 & 1) << WORD_LAYER_BIT_12,
                        (key >> LIGHT_SHIFT) as u32,
                        word3,
                    ]);
                }
            }
        }

        // Shaped blocks: each box face pointing this way, unless it's hidden
        // by another box or lies against an opaque neighbour.
        if face == 0 {
            model_cells = shaped_cells
                .iter()
                .map(|&(i, _)| {
                    let neighbour = |f: Facing| {
                        let o = f.offset();
                        let n =
                            (i as isize + o.x as isize + o.y as isize * (D * D) as isize + o.z as isize * D as isize)
                                as usize;
                        blocks[n].canonical()
                    };
                    java_uv::model_faces(blocks[i].canonical(), neighbour)
                })
                .collect();
            java_cells = shaped_cells
                .iter()
                .map(|&(i, _)| {
                    let neighbour = |f: Facing| {
                        let o = f.offset();
                        let n =
                            (i as isize + o.x as isize + o.y as isize * (D * D) as isize + o.z as isize * D as isize)
                                as usize;
                        blocks[n].canonical()
                    };
                    let local = glam::IVec3::new(
                        (i % D - MARGIN) as i32,
                        (i / (D * D) - MARGIN) as i32,
                        (i / D % D - MARGIN) as i32,
                    );
                    java_uv::java_model_at(blocks[i], (origin + local).to_array(), neighbour)
                })
                .collect();
        }
        for (k, (i, boxes)) in shaped_cells.iter().enumerate() {
            // A waterlogged block draws as its dry original.
            let (i, b) = (*i, blocks[*i].canonical());
            let portal = b.is_nether_portal();
            let pass = material::Coverage::shaped(b) as usize;
            let (x, y, z) = (i % D - MARGIN, i / (D * D) - MARGIN, i / D % D - MARGIN);
            // v1.2 Track 9: the plain layer, tinted by the block's biome
            // colour (`Tinter`) rather than a per-group layer.
            let layer = u32::from(b.info().tex[face]);
            if let Some(rail) = b.rail_shape() {
                if face == 2 || face == 3 {
                    // Detail lower-u values 17..20 tag the four slopes; all
                    // ordinary detail bounds remain 0..16. Rails are a plane.
                    // v1.0 gap track 6e: plane codes 25-28 are the plane at
                    // 1/16 sloping east, west, north or south; 1 a flat rail.
                    let plane = match rail {
                        crate::world::block::RailShape::AscendingEast => PLANE_SLOPE,
                        crate::world::block::RailShape::AscendingWest => PLANE_SLOPE + 1,
                        crate::world::block::RailShape::AscendingNorth => PLANE_SLOPE + 2,
                        crate::world::block::RailShape::AscendingSouth => PLANE_SLOPE + 3,
                        _ => 1,
                    };
                    let light = (sky[i] as u32 | (blk[i] as u32) << 4) * 0x01010101;
                    // Upper bounds of 16 are stored as 0 (see the module docs).
                    out[CUTOUT].push([
                        (x | y << 6 | z << 12) as u32
                            | (layer >> 8 & 1) << 5
                            | (layer >> 9 & 1) << 11
                            | (layer >> 10 & 1) << 17
                            | (face as u32) << 18
                            | (layer >> 11 & 1) << 30
                            | (layer >> 12 & 1) << WORD_DETAIL_LAYER_BIT_12,
                        // v1.0 second gap round R6b: Java's rail models
                        // (`rail_flat`, `rail_curved`, the raised templates)
                        // give the down face `uv [0, 16, 16, 0]`, the
                        // planar UVs mirrored in v (symmetry 2, the second
                        // spare bit).
                        (layer & 255) | 255 << 8 | u32::from(face == 3) << 20 | plane << 26 | DETAIL,
                        light,
                    ]);
                }
                continue;
            }
            // v1.0 gap track 6c: bamboo as Java's models: a stalk 2 or 3
            // texels across by its age and leaf planes from 0.8 to 15.2, in
            // fine quads moved by the column's offset.
            if let Some((age, leaves)) = crate::world::overworld_blocks::bamboo_stalk(b) {
                let edge = || {
                    let front = i as isize + sd;
                    (!blocks[front as usize].is_opaque()).then_some(front)
                };
                let (lo, hi) = if age == 0 { (FINE_7, FINE_9) } else { (FINE_6_5, FINE_9_5) };
                let stalk_layer = crate::world::overworld_blocks::t::BAMBOO as u32;
                let stalk = if d == 1 {
                    // The top or bottom, at the cell's edge.
                    edge().map(|front| (front, if positive { FINE_16 } else { FINE_0 }, [lo, hi, lo, hi]))
                } else {
                    let full = [FINE_0, FINE_16];
                    let r = if d == 0 { [full[0], full[1], lo, hi] } else { [lo, hi, full[0], full[1]] };
                    Some((i as isize, if positive { hi } else { lo }, r))
                };
                if let Some((front, plane, r)) = stalk {
                    let cubic = front != i as isize;
                    let base = if cubic { front } else { i as isize };
                    let fine_f = |c: u32| match c {
                        FINE_0 => 0.0,
                        FINE_0_8 => 0.8 / 16.0,
                        FINE_6_5 => 6.5 / 16.0,
                        FINE_7 => 7.0 / 16.0,
                        FINE_8 => 8.0 / 16.0,
                        FINE_9 => 9.0 / 16.0,
                        FINE_9_5 => 9.5 / 16.0,
                        FINE_15_2 => 15.2 / 16.0,
                        _ => 1.0,
                    };
                    let (u0, u1, v0, v1) = (fine_f(r[0]), fine_f(r[1]), fine_f(r[2]), fine_f(r[3]));
                    let verts = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
                    let (ao, light, extra) =
                        shade_partial_verts(blocks, sky, blk, base, sd, su, sv, face, cubic, verts);
                    let (ao, light, extra) = (ao as u32, light as u32, extra as u32);
                    // v1.0 gap track 6d: Java's stalk model for the cell, in
                    // word 0 bits 29-30 (its texture column).
                    let at = origin + glam::IVec3::new(x as i32, y as i32, z as i32);
                    let model = u32::from(crate::world::offset::bamboo_model(at.x, at.y, at.z));
                    let q = fine_quad([x, y, z], face as u32, stalk_layer, plane, r, false, ao, light);
                    let flip = flip_corners(ao, light, extra) << 31;
                    out[pass].push([q[0] & !(1 << 31) | flip | model << 29, q[1], q[2], extra]);
                }
                // The leaf planes: x across at z 8 (faces +-Z) and z across
                // at x 8 (faces +-X), lit flat by the cell, no occlusion.
                if leaves != 0 && d != 1 {
                    let (across, up) = ([FINE_0_8, FINE_15_2], [FINE_0, FINE_16]);
                    let r = if d == 0 {
                        [up[0], up[1], across[0], across[1]]
                    } else {
                        [across[0], across[1], up[0], up[1]]
                    };
                    let light = u32::from(sky[i] | blk[i] << 4) * 0x0101_0101;
                    out[pass].push(fine_quad([x, y, z], face as u32, layer, FINE_8, r, true, 0xFF, light));
                }
                continue;
            }
            // v1.0 second gap round R6: Java's baked faces (plane code 30).
            if let Some(jm) = java_cells[k] {
                push_java_faces(&mut out, blocks, sky, blk, tinter, i, b, jm, face, pass);
                if jm.replaces() {
                    continue;
                }
            }
            // v1.0 gap track 6f: Java's whole element layout (bars, hoppers,
            // end rods): each face as the jar's model has it, lit flat (Java
            // draws them without ambient occlusion: the cell's own light, or
            // the neighbour's for a face on the cell's edge), in plane code 29.
            if let Some(faces) = model_cells[k] {
                for mf in faces.iter().filter(|m| usize::from(m.face) == face) {
                    let depth = if positive { mf.hi[d] } else { mf.lo[d] };
                    let r = [mf.lo[u], mf.hi[u], mf.lo[v], mf.hi[v]].map(u32::from);
                    let on_edge = !mf.inset && depth == if positive { 16 } else { 0 };
                    let front = if on_edge { (i as isize + sd) as usize } else { i };
                    // Java culls a face by its cullface (a hopper's inner
                    // rim faces by the block above); a face on the edge
                    // against an opaque neighbour can't be seen either.
                    let culled = mf.cull < 6 && {
                        let o = FACE_OFFSET[usize::from(mf.cull)];
                        let n = i as isize + o[0] + o[1] * (D * D) as isize + o[2] * D as isize;
                        blocks[n as usize].is_opaque()
                    };
                    if culled || (on_edge && blocks[front].is_opaque()) {
                        continue;
                    }
                    let layer = java_uv::model_layer(b, mf.tex, layer);
                    let light = u32::from(sky[front] | blk[front] << 4)
                        | u32::from(mf.offset[0]) << 8
                        | u32::from(mf.offset[1]) << 12;
                    let bits = match (mf.inset, mf.tenth, depth) {
                        (true, false, 0) => 17,
                        (true, false, _) => 18,
                        (true, true, 0) => 19,
                        (true, true, _) => 20,
                        _ => u32::from(depth),
                    };
                    let spare = u32::from(mf.sym);
                    // v1.12 Track 7: a face with a solid texture in the
                    // opaque pass, as Java's layer by transparency has it.
                    let pass = if mf.solid { OPAQUE } else { pass };
                    out[pass].push([
                        (x | y << 6 | z << 12) as u32
                            | (layer >> 8 & 1) << 5
                            | (layer >> 9 & 1) << 11
                            | (layer >> 10 & 1) << 17
                            | (face as u32) << 18
                            | r[0] << 21
                            | (spare & 1) << 25
                            | r[2] << 26
                            | (layer >> 11 & 1) << 30,
                        (layer & 255)
                            | bits << 8
                            | (layer >> 12 & 1) << WORD_MODEL_LAYER_BIT_12
                            | (r[1] & 15) << 16
                            | (spare >> 1 & 1) << 20
                            | (r[3] & 15) << 21
                            | (spare >> 2 & 1) << 25
                            | PLANE_MODEL << 26
                            | DETAIL,
                        light,
                    ]);
                }
                continue;
            }
            // v1.0 gap track 6e: Java's explicit face UVs (`java_uv`).
            let java_uvs = java_uv::has_ops(b);
            let frogspawn = b == crate::world::frog_blocks::FROGSPAWN;
            let replaced = java_cells[k].map_or(0, |jm| jm.boxes_replaced());
            for (j, bx) in boxes.as_slice().iter().enumerate() {
                if j < replaced {
                    continue;
                }
                // v1.0 gap track 6e: Java's frogspawn is a plane at 1.5/16
                // (both faces there, no sides), which also keeps the 1.5/16
                // code out of the bounds.
                let plane = shape::Box16 { min: [0, 2, 0], max: [16, 2, 16] };
                let bx = if frogspawn { &plane } else { bx };
                // Candle wax and wicks have layers of their own.
                let layer = crate::world::colour_blocks::box_layer(b, j)
                    .or_else(|| crate::world::beacon::box_layer(b, j))
                    .or_else(|| crate::world::overworld_blocks::box_layer(b, j))
                    .or_else(|| crate::world::utilities::box_layer(b, j))
                    .map_or(layer, u32::from);
                let depth = if positive { bx.max[d] } else { bx.min[d] };
                let r = [bx.min[u], bx.max[u], bx.min[v], bx.max[v]];
                // Flat boxes have no area on their edge faces; skipping them
                // also keeps the lower v bound below 16 (see the module docs).
                if r[0] >= r[1] || r[2] >= r[3] {
                    continue;
                }
                if portal && bx.max[d] - bx.min[d] == 16 {
                    continue;
                }

                let on_edge = depth == if positive { 16 } else { 0 };
                let front = if on_edge { i as isize + sd } else { i as isize };
                let neighbour = blocks[front as usize];
                if (on_edge && (neighbour.is_opaque() || pane_join(b, neighbour)))
                    || boxes.face_hidden(j, d, positive, r)
                {
                    continue;
                }
                // `ModelBlockRenderer` draws a light-emitting block without
                // ambient occlusion, its faces inside the cell flat with the
                // cell's own light.
                let (ao, light, extra) = if portal {
                    (0xFF, u64::from(sky[i] | blk[i] << 4) * 0x0101_0101, 0)
                } else if emissive(b) {
                    // v1.10 Track 5 (ENV-05): an active sculk sensor's
                    // boxes full bright.
                    (0xFF, u64::from(FULL_BRIGHT), 0)
                } else if r == [0, 16, 0, 16] {
                    // v1.2 Track 9: Java's smooth lighting, cubic on the
                    // cell's edge (the cell in front), otherwise read from
                    // the block's own cell.
                    shade_corners(blocks, sky, blk, front, sd, su, sv, face, on_edge)
                } else {
                    // v1.3 Track 4 (ENV-05): partial face weighted blend.
                    let (u0, u1, v0, v1) = (
                        f32::from(r[0]) / 16.0,
                        f32::from(r[1]) / 16.0,
                        f32::from(r[2]) / 16.0,
                        f32::from(r[3]) / 16.0,
                    );
                    shade_partial_verts(
                        blocks,
                        sky,
                        blk,
                        front,
                        sd,
                        su,
                        sv,
                        face,
                        on_edge,
                        [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
                    )
                };
                let (ao, light, extra) = (ao as u32, light as u32, extra as u32);
                let extra = extra | tinter.bits(b, layer, x, z);
                let coord = |value: u8, axis: usize| {
                    if b == crate::world::frog_blocks::FROGSPAWN && axis == 1 && value == 2 {
                        31
                    } else {
                        u32::from(value)
                    }
                };
                // Upper bounds of 16 are stored as 0, freeing their top bits.
                let r = [coord(r[0], u), coord(r[1], u) & 15, coord(r[2], v), coord(r[3], v) & 15];
                let edge_depth = depth;
                let mut depth = coord(depth, d);
                // v1.0 gap track 6e: Java's explicit UVs. A face on the cell's
                // edge keeps its symmetry in the plane code and its offset in
                // the three spare bound bits; an inner face its symmetry there.
                let mut spare = 0;
                if java_uvs {
                    let mut flat_lo = bx.min;
                    let mut flat_hi = bx.max;
                    flat_lo[d] = edge_depth;
                    flat_hi[d] = edge_depth;
                    let op = java_uv::face_op(b, blocks[i - D * D], face, flat_lo, flat_hi);
                    if java_uv::on_edge(op) {
                        debug_assert!(on_edge, "{b:?} face {face}");
                        depth = PLANE_JAVA_UV + java_uv::symmetry(op);
                        spare = java_uv::offset(op);
                    } else {
                        debug_assert_eq!(java_uv::offset(op), 0, "{b:?} face {face}");
                        spare = java_uv::symmetry(op);
                    }
                }
                out[pass].push([
                    (x | y << 6 | z << 12) as u32
                        | (layer >> 8 & 1) << 5
                        | (layer >> 9 & 1) << 11
                        | (layer >> 10 & 1) << 17
                        | (face as u32) << 18
                        | r[0] << 21
                        | (spare & 1) << 25
                        | r[2] << 26
                        | (layer >> 11 & 1) << 30
                        | (layer >> 12 & 1) << WORD_DETAIL_LAYER_BIT_12,
                    (layer & 255)
                        | ao << 8
                        | r[1] << 16
                        | (spare >> 1 & 1) << 20
                        | r[3] << 21
                        | (spare >> 2 & 1) << 25
                        | depth << 26
                        | DETAIL,
                    light,
                    extra,
                ]);
            }
        }

        // v1.7 Track 3: the faces of the packs' models, each cell's picked
        // variant (Java's random by position) found once.
        if let Some(pack) = pack {
            if face == 0 {
                for &i in &pack_cells {
                    let local = glam::IVec3::new(
                        (i % D - MARGIN) as i32,
                        (i / (D * D) - MARGIN) as i32,
                        (i / D % D - MARGIN) as i32,
                    );
                    // v1.8 Track 3: a fence's, wall's or wire's model by
                    // the neighbours its arms join.
                    let at = |o: glam::IVec3| {
                        blocks[(i as isize + o.x as isize + o.y as isize * (D * D) as isize + o.z as isize * D as isize)
                            as usize]
                    };
                    if let Some(m) = pack.model_at(blocks[i], &at) {
                        m.pick((origin + local).to_array(), |r, ao| {
                            pack_ranges.push((i, r.start as u32, r.end as u32, !ao));
                        });
                    }
                }
            }
            for &(i, start, end, flat) in &pack_ranges {
                let faces = &pack.faces[start as usize..end as usize];
                let first = java_uv::face_count() + start;
                push_pack_faces(&mut out, &mut turned_passes, blocks, sky, blk, tinter, i, faces, first, face, flat);
            }
        }
    }

    // Cross-shaped blocks: two diagonal planes each, lit by their own cell.
    let cross = &mut out[CROSS];
    for &i in &cross_cells {
        let b = blocks[i];
        let (x, y, z) = (i % D - MARGIN, i / (D * D) - MARGIN, i / D % D - MARGIN);
        // v1.10 Track 5 (ENV-05): an emissive state's planes full bright.
        let l = if emissive(b) { 0xFF } else { (sky[i] | blk[i] << 4) as u32 };
        let pos = (x | y << 6 | z << 12) as u32;
        let layer = u32::from(b.info().tex[0]);
        let tint = tinter.bits(b, layer, x, z);
        let turn = side_cross(b).unwrap_or(0) << 21;
        // v1.0 gap track 6c: the plant's offset kind (`world::offset`).
        let shift = if turn == 0 { crate::world::offset::kind(b).map_or(0, |k| k as u32) << 24 } else { 0 };
        for face in [6u32, 7] {
            cross.push([
                pos | face << 18 | turn | shift,
                (layer & 255) | 0xFF << 8 | (layer >> 8 & 15) << 21 | (layer >> 12 & 1) << WORD_LAYER_BIT_12,
                l * 0x0101_0101,
                tint,
            ]);
        }
    }
    // Every cross quad belongs to face group 0.
    face_start[CROSS] = [0, cross.len(), cross.len(), cross.len(), cross.len(), cross.len(), 0];

    // Concatenate the passes, reordering face groups into FACE_ORDER.
    let mut mesh =
        MeshData { quads: Vec::with_capacity(out.iter().map(|q| q.len()).sum()), turned_passes, ..Default::default() };
    for pass in 0..PASSES {
        face_start[pass][6] = out[pass].len();
        for (group, &face) in FACE_ORDER[pass].iter().enumerate() {
            let run = &out[pass][face_start[pass][face]..face_start[pass][face + 1]];
            mesh.quads.extend_from_slice(run);
            mesh.face_quads[pass][group] = run.len() as u32;
        }
    }
    mesh
}

/// World Y of the highest light-blocking block in each column of a chunk,
/// indexed `x + z * 32`; `i16::MIN` where the column is clear.
pub fn chunk_heights(data: &ChunkData, base_y: i32) -> [i16; CHUNK_SIZE * CHUNK_SIZE] {
    // Select storage once per chunk, rather than dispatching on the enum for
    // every candidate cell of each heightmap column during streaming.
    fn scan(base_y: i32, at: impl Fn(usize) -> Block) -> [i16; CHUNK_SIZE * CHUNK_SIZE] {
        let mut out = [NO_HEIGHT; CHUNK_SIZE * CHUNK_SIZE];
        for z in 0..CHUNK_SIZE {
            for x in 0..CHUNK_SIZE {
                if let Some(y) = (0..CHUNK_SIZE)
                    .rev()
                    .find(|&y| at(crate::world::chunk::index(x, y, z)).sky_stop_height(base_y + y as i32).is_some())
                {
                    out[x + z * CHUNK_SIZE] =
                        at(crate::world::chunk::index(x, y, z)).sky_stop_height(base_y + y as i32).unwrap() as i16;
                }
            }
        }
        out
    }
    match data {
        ChunkData::Uniform(b) => {
            let height = b.sky_stop_height(base_y + CHUNK_SIZE_I - 1).map_or(NO_HEIGHT, |h| h as i16);
            [height; CHUNK_SIZE * CHUNK_SIZE]
        }
        ChunkData::Bytes(blocks) => scan(base_y, |i| Block(blocks[i] as u16)),
        ChunkData::Dense(blocks) => scan(base_y, |i| blocks[i]),
        ChunkData::Paletted { indices, palette, .. } => scan(base_y, |i| palette[indices[i] as usize]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sweep's fast path settles air and buried plain cubes only.
    #[test]
    fn sweep_classes_take_only_plain_cells() {
        let class = |b: Block| sweep_classes()[usize::from(b.0)];
        assert_eq!(class(Block::AIR), SWEEP_SKIP);
        assert_eq!(class(Block::STONE), SWEEP_PLAIN | SWEEP_HIDES);
        for b in [Block::WATER, Block::LAVA, Block::GLASS, Block::LEAVES] {
            assert_eq!(class(b) & (SWEEP_SKIP | SWEEP_PLAIN), 0, "{b:?}");
        }
        for id in 0..crate::world::block::STATE_CAPACITY {
            let b = Block(id as u16);
            if class(b) & (SWEEP_SKIP | SWEEP_PLAIN) != 0 {
                assert!(!b.is_waterlogged() && b.fluid().is_none(), "{b:?}");
            }
        }
    }

    /// The bit sweep looks at exactly the cells a walk of the chunk would:
    /// all but air and plain cubes against a block that hides their face.
    #[test]
    fn the_sweep_picks_the_cells_a_walk_would() {
        let kinds = [Block::AIR, Block::STONE, Block::STONE, Block::WATER, Block::GLASS, Block::DIRT];
        let mut blocks = vec![Block::AIR; REGION_VOLUME];
        for (i, b) in blocks.iter_mut().enumerate() {
            let (x, y, z) = (i % D, i / (D * D), i / D % D);
            // Solid below, scattered above, with a run of plain rows.
            let r = crate::world::noise::hash3(x as i32, y as i32, z as i32, 9) as usize;
            *b = if y < 9 { Block::STONE } else { kinds[r % kinds.len()] };
        }
        let mut packed = vec![0u32; crate::world::block::STATE_CAPACITY];
        packed[usize::from(Block::DIRT.0)] = 1;
        let classes = sweep_classes();
        for pack_states in [&[][..], &packed] {
            let sweep = Sweep::new(&blocks, pack_states);
            let strides = [1isize, (D * D) as isize, D as isize];
            for face in 0..6 {
                let d = face / 2;
                let (u, v) = ((d + 1) % 3, (d + 2) % 3);
                let sd = if face % 2 == 0 { strides[d] } else { -strides[d] };
                let cells = sweep.face(face);
                for (slice, rows) in cells.iter().enumerate() {
                    for (vv, bits) in rows.iter().enumerate() {
                        for uu in 0..CHUNK_SIZE {
                            let mut p = [0; 3];
                            (p[d], p[u], p[v]) = (slice + MARGIN, uu + MARGIN, vv + MARGIN);
                            let i = ridx(p[0], p[1], p[2]);
                            let class = |i: usize| classes[usize::from(blocks[i].0)];
                            let taken = !pack_states.is_empty() && blocks[i] == Block::DIRT;
                            let behind = class((i as isize + sd) as usize) & SWEEP_HIDES != 0;
                            let settled = class(i) & SWEEP_SKIP != 0 || class(i) & SWEEP_PLAIN != 0 && behind;
                            assert_eq!(bits >> uu & 1 == 1, taken || !settled, "face {face} at {p:?}");
                        }
                    }
                }
            }
        }
    }

    /// One corner of a quad, decoded the way `chunk.wgsl` does it.
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Corner {
        pos: [f32; 3],
        face: u32,
        ao: u32,
        sky: u32,
        block: u32,
    }

    /// The quad's diagonal as `chunk.wgsl` picks it: word 0 bit 31, or a
    /// plain detail quad's [`flip_corners`] (`detail_flip`).
    fn quad_flip(q: [u32; 4]) -> u32 {
        if plain_detail(q) { flip_corners(q[1] >> 8 & 255, q[2], q[3]) } else { q[0] >> 31 }
    }

    /// The quad's corners in index-buffer order (triangles 0-1-2, 2-3-0).
    fn corners(q: [u32; 4]) -> [Corner; 4] {
        let face = (q[0] >> 18) & 7;
        let d = (face / 2) as usize;
        let (u, v) = ((d + 1) % 3, (d + 2) % 3);
        let (w, h) = ((q[0] >> 21 & 31) + 1, (q[0] >> 26 & 31) + 1);
        let detail = q[1] >> 31 == 1;
        let flip = quad_flip(q);
        std::array::from_fn(|k| {
            let j = (k as u32 + flip) & 3;
            let c = if face.is_multiple_of(2) { j } else { (4 - j) & 3 };
            // v1.0 gap track 6f: a model face (plane code 29) has one light.
            let model = detail && q[1] >> 26 & 31 == PLANE_MODEL;
            let light = if model { q[2] & 0xFF } else { q[2] >> (c * 8) & 0xFF };
            let coord_mask = if detail { 31 } else { 63 };
            let base = [q[0] & coord_mask, q[0] >> 6 & coord_mask, q[0] >> 12 & coord_mask].map(|x| x as f32);
            let pos = if detail {
                let p_ = detail_position(q, c);
                [base[0] + p_[0], base[1] + p_[1], base[2] + p_[2]]
            } else {
                let du = if c == 1 || c == 2 { w } else { 0 };
                let dv = if c >= 2 { h } else { 0 };
                let mut p = base;
                p[u] += du as f32;
                p[v] += dv as f32;
                let (y_off, y_ext) = match d {
                    0 => (du, w),
                    2 => (dv, h),
                    _ => (0, 0),
                };
                let drop = if face != 3 && y_off == y_ext { q[1] >> 16 & 31 } else { 0 };
                p[1] -= drop as f32 / 16.0;
                p
            };
            Corner { pos, face, ao: q[1] >> (8 + c * 2) & 3, sky: light & 15, block: light >> 4 }
        })
    }

    /// A detail quad's corner `c` in its cell (blocks), decoded as
    /// `chunk.wgsl` does: bounds in sixteenths with upper bounds of 16
    /// stored as 0, the plane's code (1.5/16 for 31, the edge the face
    /// points to for Java's UV codes 17-24, 1/16 for a rail's slope, a
    /// model face's depth code for 29).
    fn detail_position(q: [u32; 4], c: u32) -> [f32; 3] {
        let face = (q[0] >> 18) & 7;
        let d = (face / 2) as usize;
        let (u, v) = ((d + 1) % 3, (d + 2) % 3);
        let upper = |shift: u32| match q[1] >> shift & 15 {
            0 => 1.0,
            value => value as f32 / 16.0,
        };
        let code = q[1] >> 26 & 31;
        let mut p = [0.0; 3];
        p[d] = match code {
            31 => 1.5 / 16.0,
            29 => match q[1] >> 8 & 31 {
                17 => 0.001 / 16.0,
                18 => 15.999 / 16.0,
                19 => 0.1 / 16.0,
                20 => 15.9 / 16.0,
                value => value as f32 / 16.0,
            },
            17..=24 => face.is_multiple_of(2) as u32 as f32,
            25..=28 => 1.0 / 16.0,
            value => value as f32 / 16.0,
        };
        p[u] = if c == 1 || c == 2 { upper(16) } else { (q[0] >> 21 & 15) as f32 / 16.0 };
        // The lower v bound's top bit is layer bit 11.
        p[v] = if c >= 2 { upper(21) } else { (q[0] >> 26 & 15) as f32 / 16.0 };
        p
    }

    /// v1.0 gap track 6e: a detail quad's texture coordinates at its corner
    /// `c` in texels (0..16, wrapped), decoded as `chunk.wgsl` does: the
    /// planar default under Java's UV symmetry and offset.
    fn detail_uv(q: [u32; 4], c: u32) -> [f32; 2] {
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
        const OFFSET: [[f32; 2]; 8] =
            [[0., 0.], [3., 0.], [13., 0.], [0., 3.], [0., 13.], [0., 7.], [0., 9.], [1., 0.]];
        let face = (q[0] >> 18) & 7;
        let code = q[1] >> 26 & 31;
        let spare = (q[0] >> 25 & 1) | (q[1] >> 20 & 1) << 1 | (q[1] >> 25 & 1) << 2;
        let (m, o) = match code {
            17..=24 => (code - 17, OFFSET[spare as usize]),
            29 => (spare, [(q[2] >> 8 & 15) as f32, (q[2] >> 12 & 15) as f32]),
            _ => (spare, [0.0; 2]),
        };
        let g = face_uv(face as usize, detail_position(q, c)).map(|x| x * 16.0);
        let [a, b, cc, dd] = M[m as usize];
        [(a * g[0] + b * g[1] + o[0]).rem_euclid(16.0), (cc * g[0] + dd * g[1] + o[1]).rem_euclid(16.0)]
    }

    fn all_corners(m: &MeshData) -> impl Iterator<Item = Corner> + '_ {
        m.quads.iter().flat_map(|&q| corners(q))
    }

    impl MeshData {
        /// A mesh holding only one pass's quads.
        fn quads_of(&self, pass: usize) -> MeshData {
            let start: u32 = self.face_quads[..pass].iter().flatten().sum();
            let n = self.pass_quads(pass);
            let quads = self.quads[start as usize..(start + n) as usize].to_vec();
            MeshData { quads, ..Default::default() }
        }
    }

    /// Meshes a single chunk surrounded by air with open sky.
    fn mesh_blocks(blocks: &[([usize; 3], Block)]) -> MeshData {
        mesh_placed(blocks).0
    }

    /// [`mesh_blocks`], and the blocks the world holds at those cells once
    /// placed (a door's halves pair up, an unpowered iron door shuts).
    fn mesh_placed(blocks: &[([usize; 3], Block)]) -> (MeshData, Vec<Block>) {
        mesh_placed_with(blocks, false)
    }

    /// [`mesh_placed`], with Enhanced's fluid data or without.
    fn mesh_placed_with(blocks: &[([usize; 3], Block)], fluid_detail: bool) -> (MeshData, Vec<Block>) {
        let columns = (-1..=1).flat_map(|z| (-1..=1).map(move |x| glam::IVec2::new(x, z)));
        let mut world = crate::world::lighting::flat_test_world(columns, -64);
        world.set_fluid_detail(fluid_detail);
        let at = |p: [usize; 3]| glam::IVec3::new(p[0] as i32, 64 + p[1] as i32, p[2] as i32);
        for &(p, b) in blocks {
            world.edit(at(p), b, false);
        }
        world.update_block_light();
        let placed = blocks.iter().map(|&(p, _)| world.get_block(at(p)).unwrap_or(Block::AIR)).collect();
        (build(&world.mesh_input(glam::IVec3::new(0, 2, 0)), &mut Region::default()), placed)
    }

    /// v1.2 Track 6 (GEN-05e): Java's `block/conduit` model is empty (the
    /// shell is `ConduitRenderer`'s, drawn only while inactive), so a dry
    /// conduit meshes nothing and a waterlogged one only its water.
    #[test]
    fn conduits_mesh_no_shell() {
        assert!(mesh_blocks(&[([5, 5, 5], crate::world::conduit::CONDUIT)]).quads.is_empty());
        let wet = mesh_blocks(&[([5, 5, 5], crate::world::conduit::WATERLOGGED)]);
        let water = mesh_blocks(&[([5, 5, 5], Block::WATER)]);
        assert_eq!(wet.quads.len(), water.quads.len());
    }

    /// v1.7 Track 3: a block a resource pack's model takes over meshes
    /// as that model's faces (baked Java faces past the game's own in the
    /// shader's table) and none of the game's own; without the pack the
    /// chunk meshes exactly as before.
    #[test]
    fn pack_models_replace_a_blocks_mesh() {
        let columns = (-1..=1).flat_map(|z| (-1..=1).map(move |x| glam::IVec2::new(x, z)));
        let mut world = crate::world::lighting::flat_test_world(columns, -64);
        world.edit(glam::IVec3::new(4, 70, 4), Block::STONE, false);
        world.edit(glam::IVec3::new(8, 70, 8), Block::DIRT, false);
        let input = world.mesh_input(glam::IVec3::new(0, 2, 0));
        let vanilla = build(&input, &mut Region::default());
        let pack = crate::resource_pack::models::tests::stone_slab_pack();
        let baked = Arc::new(crate::resource_pack::models::bake_all(&pack));
        let mut input = world.mesh_input(glam::IVec3::new(0, 2, 0));
        input.pack = Some(baked.clone());
        let packed = build(&input, &mut Region::default());
        let first = java_uv::face_count();
        let pack_ids = |m: &MeshData| -> Vec<u32> {
            m.quads
                .iter()
                .filter(|q| q[1] & DETAIL != 0 && (q[1] >> 26 & 31) == PLANE_JAVA_FACE)
                .map(|q| (q[0] >> 21 & 511) | (q[1] >> 16 & 511) << 9)
                .filter(|&id| id >= first)
                .collect()
        };
        assert!(pack_ids(&vanilla).is_empty());
        let ids = pack_ids(&packed);
        // Six faces in the air, each one of the baked faces.
        assert_eq!(ids.len(), 6, "{ids:?}");
        assert!(ids.iter().all(|&id| ((id - first) as usize) < baked.blocks.faces.len()));
        // The game's stone cube is gone; dirt is drawn as before.
        let stone = |m: &MeshData| {
            m.quads.iter().filter(|q| q[1] & DETAIL == 0 && q[1] & 255 == u32::from(tex::STONE) & 255).count()
        };
        assert_eq!(stone(&vanilla), 6);
        assert_eq!(packed.quads.len(), vanilla.quads.len());
        // Back to vanilla: no pack, the same mesh.
        input.pack = None;
        assert_eq!(build(&input, &mut Region::default()).quads, vanilla.quads);
        // An empty set (packs that reshape nothing) draws the game's own.
        let empty = Arc::new(crate::resource_pack::models::Baked::default());
        input.pack = Some(empty);
        assert_eq!(build(&input, &mut Region::default()).quads, vanilla.quads);
    }

    #[test]
    fn panes_use_their_own_coverage_in_every_direction() {
        for (block, pass) in
            [(Block::GLASS_PANE, CUTOUT), (Block::stained_pane(crate::color::DyeColor::Blue), TRANSLUCENT)]
        {
            let m = mesh_blocks(&[([5, 5, 5], block)]);
            assert!(m.face_quads[pass].iter().all(|n| *n > 0));
            assert_eq!(m.quads.len() as u32, m.pass_quads(pass));
        }
    }

    #[test]
    fn joined_pane_edges_are_hidden_only_for_matching_glass() {
        let red = Block::stained_pane(crate::color::DyeColor::Red);
        let blue = Block::stained_pane(crate::color::DyeColor::Blue);
        for axis in 0..3 {
            let mut neighbour = [5, 5, 5];
            neighbour[axis] += 1;
            for (a, b, hidden) in [(red, red, true), (Block::GLASS_PANE, Block::GLASS_PANE, true), (red, blue, false)] {
                let m = mesh_blocks(&[([5, 5, 5], a), (neighbour, b)]);
                let shared = m.quads.iter().filter(|&&q| corners(q).iter().all(|p| p.pos[axis] == 6.0)).count();
                assert_eq!(shared == 0, hidden, "axis {axis}, panes {a:?} and {b:?}");
            }
        }
    }

    #[test]
    fn glass_faces_stay_local_while_large_water_surfaces_keep_small_batches() {
        for (block, max_side) in [(Block::WATER, 4), (Block::stained_glass(crate::color::DyeColor::Blue), 1)] {
            let blocks: Vec<_> = (1..17).flat_map(|x| (1..17).map(move |z| ([x, 5, z], block))).collect();
            let m = mesh_blocks(&blocks).quads_of(TRANSLUCENT);
            assert!(!m.is_empty());
            for q in m.quads {
                assert!((q[0] >> 21) & 31 < max_side);
                assert!((q[0] >> 26) & 31 < max_side);
            }
        }
    }

    #[test]
    fn pack_rotation_does_not_change_coverage_or_lose_the_back_view() {
        use crate::resource_pack::models::{FLAG_TURNED, bake_all, tests::stone_slab_pack};
        let columns = (-1..=1).flat_map(|z| (-1..=1).map(move |x| glam::IVec2::new(x, z)));
        let mut world = crate::world::lighting::flat_test_world(columns, -64);
        world.edit(glam::IVec3::new(4, 70, 4), Block::STONE, false);
        let mut input = world.mesh_input(glam::IVec3::new(0, 2, 0));
        for pass in [OPAQUE, CUTOUT, TRANSLUCENT] {
            let mut baked = bake_all(&stone_slab_pack());
            for f in &mut baked.blocks.faces {
                f.flags |= FLAG_TURNED;
                f.pass = pass as u8;
            }
            input.pack = Some(Arc::new(baked));
            let m = build(&input, &mut Region::default());
            assert_eq!(m.face_quads[pass], [6, 0, 0, 0, 0, 0]);
            assert_eq!(m.turned_passes, 1 << pass);
            assert_eq!(m.pass_quads(CROSS), 0);
        }
    }

    /// The pack faces `m` draws, each with its quad
    /// ([`pack_models_replace_a_blocks_mesh`] reads the ids the same way).
    fn pack_faces<'a>(
        m: &'a MeshData,
        baked: &'a crate::resource_pack::models::Baked,
    ) -> Vec<(&'a crate::resource_pack::models::BlockFace, &'a [u32; 4])> {
        let first = java_uv::face_count();
        m.quads
            .iter()
            .filter(|q| q[1] & DETAIL != 0 && (q[1] >> 26 & 31) == PLANE_JAVA_FACE)
            .filter_map(|q| {
                let id = (q[0] >> 21 & 511) | (q[1] >> 16 & 511) << 9;
                Some((baked.blocks.faces.get(id.checked_sub(first)? as usize)?, q))
            })
            .collect()
    }

    /// v1.8 Track 3 (DEF-05): a pack's fence is meshed with the arms its
    /// neighbours give it, the connection properties the game derives
    /// while meshing: two fences side by side each draw a rail to the
    /// other, a third standing alone only its post.
    #[test]
    fn pack_fences_join_their_neighbours_in_the_mesh() {
        let columns = (-1..=1).flat_map(|z| (-1..=1).map(move |x| glam::IVec2::new(x, z)));
        let mut world = crate::world::lighting::flat_test_world(columns, -64);
        for p in [(4, 4), (5, 4), (10, 10)] {
            world.edit(glam::IVec3::new(p.0, 70, p.1), Block::OAK_FENCE, false);
        }
        let baked =
            Arc::new(crate::resource_pack::models::bake_all(&crate::resource_pack::models::tests::fence_pack()));
        let mut input = world.mesh_input(glam::IVec3::new(0, 2, 0));
        let vanilla = build(&input, &mut Region::default());
        input.pack = Some(baked.clone());
        let packed = build(&input, &mut Region::default());
        assert!(pack_faces(&vanilla, &baked).is_empty());
        let faces = pack_faces(&packed, &baked);
        let planks = Block::PLANKS.info().tex[0];
        let stone = Block::STONE.info().tex[0];
        let cell = |q: &[u32; 4]| ((q[0] & 31) as i32, (q[0] >> 12 & 31) as i32);
        let count =
            |layer: u16, at: (i32, i32)| faces.iter().filter(|(f, q)| f.layer == layer && cell(q) == at).count();
        // Every fence draws its post's six faces.
        for at in [(4, 4), (5, 4), (10, 10)] {
            assert_eq!(count(planks, at), 6, "{at:?}");
        }
        // The pair draw a rail each (six faces), toward one another.
        assert_eq!((count(stone, (4, 4)), count(stone, (5, 4)), count(stone, (10, 10))), (6, 6, 0));
        let reach = |at: (i32, i32)| {
            let rail = faces.iter().filter(|(f, q)| f.layer == stone && cell(q) == at);
            rail.flat_map(|(f, _)| f.pos.iter().map(|p| p[0]))
                .fold((i16::MAX, i16::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)))
        };
        assert_eq!(reach((4, 4)), (9 * 256, 4096), "east, to the fence beside it");
        assert_eq!(reach((5, 4)), (0, 7 * 256), "west");
        // The game's own fence boxes are gone.
        assert!(packed.quads.len() < vanilla.quads.len() + faces.len());
    }

    /// v1.8 Track 3 (DEF-05): `light_emission` raises a face's sky and
    /// block light to its level at every corner; a face's `tintindex`
    /// names the palette entry of the block's tint source; and a model
    /// with `ambientocclusion: false` is lit flat.
    #[test]
    fn pack_faces_carry_emission_tint_and_flat_light() {
        use crate::resource_pack::models::tests::MemoryPack;
        use serde_json::json;
        // Stone is one model here (Java's file picks mirrored and turned
        // copies by position).
        let pack = MemoryPack::default()
            .with("minecraft/blockstates/stone.json", json!({"variants": {"": {"model": "minecraft:block/stone"}}}))
            .with(
                "minecraft/models/block/stone.json",
                json!({"ambientocclusion": false, "textures": {"t": "minecraft:block/stone", "particle": "#t"},
                    "elements": [
                        {"from": [0, 0, 0], "to": [16, 8, 16], "light_emission": 11, "faces": {"north": {"texture": "#t"}}},
                        {"from": [0, 8, 0], "to": [16, 16, 16], "faces": {"south": {"texture": "#t"}}}]}),
            )
            .with(
                "minecraft/models/block/grass_block.json",
                json!({"textures": {"t": "minecraft:block/grass_block_top", "particle": "#t"},
                    "elements": [{"from": [0, 0, 0], "to": [16, 16, 16], "faces": {
                        "up": {"texture": "#t", "tintindex": 0}, "north": {"texture": "#t", "tintindex": 1}}}]}),
            );
        let baked = Arc::new(crate::resource_pack::models::bake_all(&pack));
        let columns = (-1..=1).flat_map(|z| (-1..=1).map(move |x| glam::IVec2::new(x, z)));
        let mut world = crate::world::lighting::flat_test_world(columns, -64);
        // Stone under a roof, in a corner of two walls: dim, with the
        // corners smooth lighting would darken.
        world.edit(glam::IVec3::new(4, 70, 4), Block::STONE, false);
        world.edit(glam::IVec3::new(8, 70, 8), Block::GRASS, false);
        let mut input = world.mesh_input(glam::IVec3::new(0, 2, 0));
        let dappled = biome_tint::id_of("dappled_forest").unwrap();
        input.tints = std::array::from_fn(|_| Some(std::sync::Arc::new([dappled; CHUNK_SIZE * CHUNK_SIZE])));
        input.pack = Some(baked.clone());
        let m = build(&input, &mut Region::default());
        let faces = pack_faces(&m, &baked);
        let lit = |emission: u8| faces.iter().find(|(f, q)| f.emission == emission && (q[0] & 31) == 4).unwrap().1;
        // Block light at each corner: the emitting face's is 11, the other's 0;
        // the sky's 15 stays.
        let levels = |q: &[u32; 4], shift: u32| [0, 1, 2, 3].map(|c| q[2] >> (c * 8 + shift) & 15);
        assert_eq!((levels(lit(11), 4), levels(lit(11), 0)), ([11; 4], [15; 4]));
        let plain = lit(0);
        assert_eq!((levels(plain, 4), levels(plain, 0)), ([0; 4], [15; 4]));
        // Flat light: no corner is darkened.
        assert_eq!(plain[1] >> 8 & 0xFF, 0xFF);
        // Grass: the top takes the column's grass colour, the side
        // (an index past the block's sources) none.
        let top = faces.iter().find(|(f, _)| f.tint != 0).expect("the tinted top");
        assert_eq!(top.0.dir, 2);
        assert_eq!(tint_of(&m, top.1), Some((TintKind::Grass as u32) << 24 | 0xDF_6827));
        // (Java's grass turns its model by position, so the side faces anywhere.)
        let side = faces.iter().find(|(f, q)| f.tint == 0 && f.dir != 2 && (q[0] & 31) == 8).unwrap();
        assert_eq!(tint_of(&m, side.1), None);
    }

    /// Sample named built-in states in ID order, side by side in fourteen
    /// layers so fences, walls, panes, wire and vines have neighbours.
    /// Hash the mesh words with FNV-1a and count the quads.
    fn no_pack_mesh_hash() -> (u64, usize) {
        use crate::world::redstone_order::flags::*;
        let columns = (-1..=1).flat_map(|z| (-1..=1).map(move |x| glam::IVec2::new(x, z)));
        let mut world = crate::world::lighting::flat_test_world(columns, -64);
        let states: Vec<Block> = (1..crate::world::block::STATE_CAPACITY as u16)
            .map(Block)
            .filter(|&b| b.kind() != RenderKind::Invisible && !crate::mods::content::owns_state(b.0))
            .filter(|&b| crate::commands::blocks::java_id(b) != "air")
            .collect();
        let cells: Vec<glam::IVec3> = (66..94)
            .step_by(2)
            .flat_map(|y| (1..31).flat_map(move |z| (1..31).map(move |x| glam::IVec3::new(x, y, z))))
            .collect();
        let step = (states.len() / cells.len()).max(1);
        // Written as given: no neighbour updates, so nothing pops off.
        let quiet = UPDATE_CLIENTS | UPDATE_KNOWN_SHAPE | UPDATE_SUPPRESS_DROPS | UPDATE_SKIP_ON_PLACE;
        for (cell, b) in cells.iter().zip(states.iter().step_by(step)) {
            world.edit_exact_flags(*cell, *b, quiet);
        }
        // Check after the last write. A later neighbour used to change
        // thousands of already written cells even with UPDATE_KNOWN_SHAPE.
        for (cell, b) in cells.iter().zip(states.iter().step_by(step)) {
            assert_eq!(world.get_block(*cell), Some(*b), "state at {cell}");
        }
        let input = world.mesh_input(glam::IVec3::new(0, 2, 0));
        let m = build(&input, &mut Region::default());
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        let mut eat = |w: u32| {
            for byte in w.to_le_bytes() {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        };
        m.quads.iter().flatten().for_each(|&w| eat(w));
        m.face_quads.iter().flatten().for_each(|&w| eat(w));
        m.tints.iter().for_each(|&w| eat(w));
        (hash, m.quads.len())
    }

    /// v1.8 Track 3 (DEF-05): pin the mesh with no resource pack, including
    /// neighbour-shaped blocks, tints, emission and ambient occlusion.
    /// The first baseline came from 02c36436. See [`NO_PACK_MESH`] for
    /// changes to the sample and the expected mesh since then.
    #[test]
    fn without_a_pack_chunks_mesh_as_before() {
        let got = no_pack_mesh_hash();
        println!("no-pack mesh hash: {:#018x} over {} quads", got.0, got.1);
        assert_eq!(got, NO_PACK_MESH);
        // And the same again: the mesher is deterministic.
        assert_eq!(no_pack_mesh_hash(), got);
    }

    /// See [`without_a_pack_chunks_mesh_as_before`]. v1.9 moved the name
    /// table to Java 26.4, which names the game's calcite stairs, slab and
    /// wall, so their states joined the hashed chunk; the mesher is
    /// unchanged (the hash before was `0x8a46_ccc8_14f4_0b8b` over 125,926
    /// quads). Then v1.9 Track 1 moved a plain detail quad's diagonal out
    /// of word 0 bit 31 (now its layer bit 12, [`WORD_DETAIL_LAYER_BIT_12`]),
    /// which the shader draws as before, and Track 2's icicle, ice crystal
    /// and brittle ice states joined the sampled states, with ice blocks
    /// hiding faces against `#face_occluding_ice_blocks` (before both:
    /// `0x68c5_46b4_6333_e7ee` over 126,082 quads). Then v1.10 Track 5
    /// drew the sampled attached icicles' frost shells (9 quads each) and
    /// the emissive states full bright (before: `0xac64_71f2_ef0c_b253`
    /// over 126,076 quads). The graphics overhaul moves 39 clear and 555
    /// stained pane faces out of opaque. Bounded translucent merging adds
    /// 1,129 water quads with unchanged surface area and palette (before:
    /// `0xc813_6ab8_890f_0b98` over 126,103 quads). v1.14 Track 1's states
    /// joined the hashed chunk, and torches, petals and leaf litter take
    /// Java's models (before: `0x894b_ddf4_9f0d_ae6c` over 127,232 quads).
    /// Its Track 7 made frosted ice solid, which moved no quad (before:
    /// `0xd021_2815_3121_ca42`), and water that touches ice or glass is
    /// drawn by the cell, 4 quads more (before: `0xe284_c271_a950_8228`
    /// over 127,356 quads). After the tracks the old upper half of tall dry
    /// grass draws nothing and left the sampled states, a cactus takes Java's
    /// model, and monster and trial spawners Java's inner bars (before:
    /// `0x7707_5408_c13a_0f18` over 127,360 quads). v1.15 honours
    /// UPDATE_KNOWN_SHAPE. The v1.14 writer changed 4,740 of the 12,600
    /// states (hash `0x5b9b_bea5_495c_31e8` over 127,296 quads). Given
    /// the requested states directly, the v1.14 mesher gave
    /// `0xe24a_8fb0_a3e3_eabe` over 133,013 quads. The same 12,600 cells
    /// end at state 23,302, before the icicles. The v1.15 light audit
    /// changed 278 quads. Both brown mushroom planes, 26 faces on each
    /// of eight brewing stands and seven adjacent repeater faces now
    /// read level 1. Another 61 neighbouring faces gain quarter levels,
    /// changing the diagonal on three anvil faces and one cherry slab face.
    const NO_PACK_MESH: (u64, usize) = (0x81c4_6ff1_8ec9_dcd6, 133_013);

    /// A brown mushroom and every bottle combination emit one level. Glass
    /// keeps the stand's four bottom faces visible. They read the unlit
    /// cell below, while the other faces and mushroom planes read their own.
    #[test]
    fn mushrooms_and_brewing_stands_light_their_models_and_support() {
        use crate::world::model_states::brewing_stand;
        let quarters = |[_, _, light, extra]: [u32; 4]| {
            [0u32, 1, 2, 3].map(|c| (light >> (8 * c + 4) & 15) * 4 + (extra >> (4 * c + 2) & 3))
        };
        for b in [Block::BROWN_MUSHROOM, Block::RED_MUSHROOM].into_iter().chain((0..8).map(brewing_stand)) {
            let (mesh, placed) = mesh_placed(&[([5, 4, 5], Block::GLASS), ([6, 4, 4], Block::GLASS), ([5, 5, 5], b)]);
            assert_eq!(placed[2], b);
            let level = u32::from(b != Block::RED_MUSHROOM);
            let mut counts = [0; 2];
            for &q in mesh.quads.iter().filter(|&&q| quad_layer(q) != tex::GLASS) {
                let bottom = q[0] >> 18 & 7 == 3;
                counts[usize::from(bottom)] += 1;
                assert_eq!(quarters(q), [if bottom { 0 } else { 4 * level }; 4], "{b:?} {q:x?}");
                assert_eq!(q[1] >> 8 & 255, 0xFF, "flat shading on {b:?}");
            }
            assert_eq!(counts, if b.is_brewing_stand() { [26, 4] } else { [2, 0] }, "{b:?}");

            // Each corner blends four cells. All four corners of the support
            // see the source. Only corner 1 of the other glass top sees it,
            // so the light also changes that quad's diagonal.
            let top = |x| {
                *mesh
                    .quads
                    .iter()
                    .find(|&&q| quad_layer(q) == tex::GLASS && q[0] >> 18 & 7 == 2 && q[0] & 63 == x)
                    .unwrap()
            };
            assert_eq!(quarters(top(5)), [level; 4], "glass under {b:?}");
            let adjacent = top(6);
            assert_eq!(quarters(adjacent), [0, level, 0, 0], "beside {b:?}");
            assert_eq!(quad_flip(adjacent), level, "beside {b:?}");
        }
    }

    /// The sea is drawn in patches of four by four cells, but cell by cell
    /// under ice and against glass, which are sorted by the cell. The top of
    /// a patch covered the ice over its far part: dark bands lay on frozen
    /// seas, one every four blocks.
    #[test]
    fn water_under_ice_is_drawn_by_the_cell() {
        let sizes = |over: Block| {
            let columns = (-1..=1).flat_map(|z| (-1..=1).map(move |x| glam::IVec2::new(x, z)));
            let mut world = crate::world::lighting::flat_test_world(columns, -64);
            for (x, z) in (0..8).flat_map(|x| (0..8).map(move |z| (x, z))) {
                world.edit(glam::IVec3::new(8 + x, 69, 8 + z), Block::STONE, false);
                world.edit(glam::IVec3::new(8 + x, 70, 8 + z), Block::WATER, false);
                world.edit(glam::IVec3::new(8 + x, 71, 8 + z), over, false);
            }
            let m = build(&world.mesh_input(glam::IVec3::new(0, 2, 0)), &mut Region::default());
            let mut sizes: Vec<_> = m
                .quads
                .iter()
                .filter(|q| {
                    let layer = (q[1] & 255) | (q[1] >> 21 & 15) << 8;
                    q[1] & DETAIL == 0 && layer == u32::from(tex::WATER) && q[0] >> 18 & 7 == 2
                })
                .map(|q| ((q[0] >> 21 & 31) + 1, (q[0] >> 26 & 31) + 1))
                .collect();
            sizes.sort_unstable();
            sizes
        };
        assert_eq!(sizes(Block::AIR), [(4, 4); 4]);
        for over in [Block::ICE, Block(638)] {
            assert_eq!(sizes(over), [(1, 1); 64], "{over:?}");
        }
    }

    /// The palette entry a quad's word 3 names, as `chunk.wgsl` reads it.
    fn tint_of(m: &MeshData, q: &[u32; 4]) -> Option<u32> {
        let i = q[3] >> TINT_SHIFT & 0xFFF;
        (i != 0).then(|| m.tints[i as usize - 1])
    }

    /// v1.2 Track 9 (replacing R7c's dappled layers): grass tops, oak
    /// leaves and short grass draw their plain layers, tinted by their
    /// column's biome colour: in a dappled forest Java's `grass_color`
    /// #DF6827 and `foliage_color` #E68E30; stone stays untinted.
    #[test]
    fn biome_colours_tint_grass_and_leaves() {
        let columns = (-1..=1).flat_map(|z| (-1..=1).map(move |x| glam::IVec2::new(x, z)));
        let mut world = crate::world::lighting::flat_test_world(columns, -64);
        world.edit(glam::IVec3::new(4, 70, 4), Block::GRASS, false);
        world.edit(glam::IVec3::new(8, 70, 8), Block::LEAVES, false);
        world.edit(glam::IVec3::new(12, 70, 12), Block::TALL_GRASS, false);
        world.edit(glam::IVec3::new(16, 70, 16), Block::STONE, false);
        let mut input = world.mesh_input(glam::IVec3::new(0, 2, 0));
        let dappled = biome_tint::id_of("dappled_forest").unwrap();
        input.tints = std::array::from_fn(|_| Some(std::sync::Arc::new([dappled; CHUNK_SIZE * CHUNK_SIZE])));
        let m = build(&input, &mut Region::default());
        let layer = |q: &[u32; 4]| (q[1] & 255) | (q[1] >> 21 & 15) << 8 | (q[1] >> WORD_LAYER_BIT_12 & 1) << 12;
        let tinted = |l: u16| {
            m.quads
                .iter()
                .filter(|q| q[1] & DETAIL == 0 && layer(q) == u32::from(l))
                .map(|q| tint_of(&m, q))
                .collect::<Vec<_>>()
        };
        let grass = (TintKind::Grass as u32) << 24 | 0xDF_6827;
        let foliage = (TintKind::Foliage as u32) << 24 | 0xE6_8E30;
        for (l, want) in [(tex::GRASS_TOP, grass), (tex::TALL_GRASS, grass), (tex::LEAVES, foliage)] {
            let got = tinted(l);
            assert!(!got.is_empty() && got.iter().all(|&t| t == Some(want)), "{l}: {got:x?}");
        }
        assert!(tinted(tex::STONE).iter().all(Option::is_none));
    }

    fn smooth_fixture() -> serde_json::Value {
        serde_json::from_str(include_str!("../tests/fixtures/java/26.3/smooth_light.json")).unwrap()
    }

    /// [`Look`] holds only cubes the general path would draw from the same
    /// values: never low, wet, fluid, emissive or drawn from a model.
    #[test]
    fn looks_are_of_plain_cubes() {
        let looks = Look::table();
        let drawn = looks.iter().filter(|l| l.keys[0] != 0).count();
        assert!(drawn > 500, "{drawn}");
        for b in [Block::STONE, Block::GRASS, Block::LEAVES, Block::GLASS, Block::ICE] {
            let look = &looks[usize::from(b.0)];
            for (face, key) in look.keys.into_iter().enumerate() {
                let layer = key & 0xFFF | (key >> LAYER_BIT_12_SHIFT & 1) << 12;
                assert_eq!(layer, u32::from(b.info().tex[face]), "{b:?}");
                assert_eq!((key >> DROP_SHIFT) & 31, 0, "{b:?}");
            }
        }
        for b in [Block::AIR, Block::WATER, Block::LAVA, Block::MAGMA, Block::FARMLAND, Block::TORCH] {
            assert_eq!(looks[usize::from(b.0)].keys, [0; 6], "{b:?}");
        }
    }

    /// `LightCoordsUtil.smoothBlend` through [`blend_neighbour`]: the sums
    /// of three neighbours and the centre, as `(sky, block)`.
    fn smooth_blend(n: [(u32, u32); 3], c: (u32, u32)) -> (u32, u32) {
        let pack = |(sky, block): (u32, u32)| sky | block << 16;
        let sum = n.into_iter().fold(pack(c), |sum, n| sum + blend_neighbour(pack(n), pack(c)));
        (sum & 0xFFFF, sum >> 16)
    }

    /// v1.2 Track 9: [`blend_neighbour`]'s sums against the jar's
    /// `LightCoordsUtil.smoothBlend` (four times the blended level, the
    /// quarter levels Java's lightmap samples).
    #[test]
    fn smooth_blend_matches_javas_light_coords() {
        let java = smooth_fixture();
        let unpack = |v: u64| ((v >> 20 & 15) as u32, (v >> 4 & 15) as u32);
        for s in java["smooth_blend"]["samples"].as_array().unwrap() {
            let v: Vec<u64> = s.as_array().unwrap().iter().map(|x| x.as_u64().unwrap()).collect();
            let (sky, block) = smooth_blend([unpack(v[0]), unpack(v[1]), unpack(v[2])], unpack(v[3]));
            assert_eq!((sky * 4, block * 4), ((v[4] >> 16 & 0xFF) as u32, (v[4] & 0xFF) as u32), "{s}");
        }
    }

    /// v1.2 Track 9: [`SIDE0`] is Java's `AdjacencyInfo.corners[0]` for
    /// each face, in the face's (u, v) plane.
    #[test]
    fn first_side_cells_are_javas() {
        let java = smooth_fixture();
        let dir = |n: &str| match n {
            "down" => [0, -1, 0],
            "up" => [0, 1, 0],
            "north" => [0, 0, -1],
            "south" => [0, 0, 1],
            "west" => [-1, 0, 0],
            _ => [1, 0, 0],
        };
        for (face, name) in ["east", "west", "up", "down", "south", "north"].into_iter().enumerate() {
            let first = dir(java["adjacency_corners"][name][0].as_str().unwrap());
            let d = face / 2;
            let (u, v) = ((d + 1) % 3, (d + 2) % 3);
            let (along_v, positive) = SIDE0[face];
            let axis = if along_v { v } else { u };
            let mut want = [0; 3];
            want[axis] = if positive { 1 } else { -1 };
            assert_eq!(first, want, "{name}");
        }
    }

    /// v1.2 Track 9: [`shade_corners`] against a literal port of Java's
    /// `prepareQuadAmbientOcclusion` for a square cubic face (its four
    /// `corners` directions, the diagonal skipped as Java skips it, taking
    /// side 0's values), over random cells: each of our corners equals
    /// Java's vertex at the same place, light and shade.
    #[test]
    fn corners_match_javas_ambient_occlusion() {
        let java = smooth_fixture();
        let palette = [
            Block::AIR,
            Block::STONE,
            Block::LEAVES,
            Block::GLASS,
            Block::GLOWSTONE,
            Block::WATER,
            Block::TORCH,
            Block::GRAVEL,
        ];
        let mut rng = crate::enchant::JavaRandom::new(9);
        let classes = light_classes();
        let names = ["east", "west", "up", "down", "south", "north"];
        let step = |n: &str| -> [isize; 3] {
            match n {
                "down" => [0, -1, 0],
                "up" => [0, 1, 0],
                "north" => [0, 0, -1],
                "south" => [0, 0, 1],
                "west" => [-1, 0, 0],
                _ => [1, 0, 0],
            }
        };
        let strides = [1isize, (D * D) as isize, D as isize];
        let off = |v: [isize; 3]| v[0] * strides[0] + v[1] * strides[1] + v[2] * strides[2];
        for _ in 0..300 {
            let mut blocks = vec![Block::AIR; REGION_VOLUME];
            let (mut sky, mut blk) = (vec![0u8; REGION_VOLUME], vec![0u8; REGION_VOLUME]);
            let centre = ridx(8, 8, 8) as isize;
            for dz in -3..=3isize {
                for dy in -3..=3isize {
                    for dx in -3..=3isize {
                        let i = (centre + off([dx, dy, dz])) as usize;
                        blocks[i] = palette[rng.next_bounded(palette.len() as i32) as usize];
                        let opaque = blocks[i].is_opaque();
                        sky[i] = if opaque || rng.next_bounded(4) == 0 { 0 } else { rng.next_bounded(16) as u8 };
                        blk[i] = if opaque { blocks[i].emission() } else { rng.next_bounded(16) as u8 };
                    }
                }
            }
            for (face, name) in names.into_iter().enumerate() {
                let d = face / 2;
                let (u, v) = ((d + 1) % 3, (d + 2) % 3);
                let sd = off(step(name));
                let base = centre + sd;
                let (ao, light, extra) =
                    shade_corners(&blocks, &sky, &blk, base, sd, strides[u], strides[v], face, true);
                // Java, literally.
                let light_of = |i: isize| cell_light(&blocks, &sky, &blk, i as usize);
                let shade =
                    |i: isize| if classes[usize::from(blocks[i as usize].0)] & SHADE_DARK != 0 { 0.2f32 } else { 1.0 };
                let corner: Vec<[isize; 3]> = java["adjacency_corners"][match name {
                    "east" => "east",
                    "west" => "west",
                    "up" => "up",
                    "down" => "down",
                    "south" => "south",
                    _ => "north",
                }]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| step(n.as_str().unwrap()))
                .collect();
                let side = |k: usize| base + off(corner[k]);
                let perm = |k: usize| classes[usize::from(blocks[(side(k) + sd) as usize].0)] & PERMEABLE != 0;
                let diag = |i: usize, j: usize| {
                    if !perm(i) && !perm(j) { side(0) } else { base + off(corner[i]) + off(corner[j]) }
                };
                for (i, j) in [(0, 3), (0, 2), (1, 2), (1, 3)] {
                    let at = [0, 1, 2].map(|a| corner[i][a] + corner[j][a]);
                    let c = match (at[u] > 0, at[v] > 0) {
                        (false, false) => 0,
                        (true, false) => 1,
                        (true, true) => 2,
                        (false, true) => 3,
                    };
                    let (s, b) =
                        smooth_blend([light_of(side(j)), light_of(side(i)), light_of(diag(i, j))], light_of(base));
                    let java_shade = (shade(side(j)) + shade(side(i)) + shade(diag(i, j)) + shade(base)) * 0.25;
                    let ours_light = (light >> (c * 8) & 255) as u32;
                    let q = (extra >> (c * 4) & 15) as u32;
                    assert_eq!((ours_light & 15) * 4 + (q & 3), s, "sky, {name} corner {c}");
                    assert_eq!((ours_light >> 4) * 4 + (q >> 2), b, "block, {name} corner {c}");
                    let a = if extra >> (28 + c) & 1 == 1 { 0 } else { (ao >> (c * 2) & 3) + 1 };
                    assert!(
                        (0.2 + 0.2 * a as f32 - java_shade).abs() < 1e-5,
                        "shade, {name} corner {c}: {a} vs {java_shade}"
                    );
                }
            }
        }
    }

    /// v1.2 Track 9: a quarter level reaches the quad. A stone floor lit
    /// by sky through one open column beside a roofed one: the corner
    /// between them blends 15s and darker cells into a level with quarters.
    #[test]
    fn floor_corners_carry_quarter_levels() {
        let mut blocks = Vec::new();
        for x in 0..12 {
            for z in 0..12 {
                blocks.push(([x, 4, z], Block::STONE));
                if x >= 6 {
                    blocks.push(([x, 6, z], Block::STONE));
                }
            }
        }
        let m = mesh_blocks(&blocks);
        assert!(m.quads.iter().any(|q| q[3] & 0xFFFF != 0), "some corner has a quarter level");
    }

    /// v1.3 Track 4 (ENV-05): `smooth_weighted_blend` computes Java 26.3's
    /// `LightCoordsUtil.smoothWeightedBlend` in sixteenths of a level.
    #[test]
    fn smooth_weighted_blend_matches_java_formula() {
        let corners = [(60, 0), (0, 60), (30, 30), (15, 45)];
        // At each corner, the result is exactly `corner * 4` sixteenths.
        for (i, (s, b)) in corners.into_iter().enumerate() {
            let mut w = [0.0; 4];
            w[i] = 1.0;
            assert_eq!(smooth_weighted_blend(corners, w), (s * 4, b * 4));
        }
        // Centre `(0.5, 0.5)`: equal 0.25 weights -> exact average in sixteenths.
        let (s, b) = smooth_weighted_blend(corners, corner_weights(0.5, 0.5));
        assert_eq!(s, (240 + 120 + 60) / 4);
        assert_eq!(b, (240 + 120 + 180) / 4);
        // Half-height slab top edge `(0.0, 0.5)` blends corners 0 and 3.
        let (s, b) = smooth_weighted_blend(corners, corner_weights(0.0, 0.5));
        assert_eq!(s, (240 + 60) / 2);
        assert_eq!(b, 180 / 2);
    }

    /// v1.3 Track 4 (ENV-05): a partial face's vertices get the bilinear
    /// weighted blend of the four cell corners rather than snapping to a
    /// corner.
    #[test]
    fn partial_face_blends_between_corners_instead_of_snapping() {
        let blocks = vec![Block::AIR; REGION_VOLUME];
        let mut sky = vec![0u8; REGION_VOLUME];
        let blk = vec![0u8; REGION_VOLUME];
        let centre = ridx(8, 8, 8) as isize;
        let strides = [1isize, (D * D) as isize, D as isize];
        // Face +Y (face 2, d=1, u=2 (+Z), v=0 (+X)): brighten -X side, darken +X side.
        let base = centre + strides[1];
        for dz in -1..=1isize {
            for dx in -1..=1isize {
                let i = (base + dx * strides[0] + dz * strides[2]) as usize;
                sky[i] = if dx < 0 {
                    15
                } else if dx == 0 {
                    8
                } else {
                    0
                };
            }
        }
        let (_, full_light, full_extra) =
            shade_corners(&blocks, &sky, &blk, base, strides[1], strides[2], strides[0], 2, true);
        let corner_sky = |light: u64, extra: u64, c: usize| -> u32 {
            ((light >> (c * 8)) & 15) as u32 * 4 + ((extra >> (c * 4)) & 3) as u32
        };
        let c0 = corner_sky(full_light, full_extra, 0);
        let c3 = corner_sky(full_light, full_extra, 3);
        assert!(c0 > c3 + 8, "setup gradient should be steep: {c0} vs {c3}");
        // A partial face covering `[0, 1] x [0, 0.5]` along `(u, v)`:
        // vertex 3 is at `(0.0, 0.5)`, halfway between corner 0 and corner 3.
        let (_, part_light, part_extra) = shade_partial_verts(
            &blocks,
            &sky,
            &blk,
            base,
            strides[1],
            strides[2],
            strides[0],
            2,
            true,
            [[0.0, 0.0], [1.0, 0.0], [1.0, 0.5], [0.0, 0.5]],
        );
        let mid = corner_sky(part_light, part_extra, 3);
        let expected = (c0 + c3).div_ceil(2);
        assert!(
            mid.abs_diff(expected) <= 1 && mid != c0 && mid != c3,
            "midpoint {mid} should blend between {c0} and {c3} (expected ~{expected})"
        );
    }

    /// v1.3 Track 4 (BLD-01d): straw beds mesh visual loose straw strands
    /// above the mattress while keeping `StrawBedBlock.getShape` unchanged.
    #[test]
    fn straw_bed_meshes_loose_straw_strands_without_changing_collision() {
        use crate::world::colour_blocks::straw_bed;
        let foot = straw_bed::half(Facing::South, false);
        let head = straw_bed::half(Facing::South, true);
        assert_eq!(crate::world::shape::collision(foot, |_| Block::AIR, Block::AIR).as_slice().len(), 1);
        assert_eq!(crate::world::shape::collision(head, |_| Block::AIR, Block::AIR).as_slice().len(), 2);
        let m = mesh_blocks(&[([4, 4, 4], foot), ([4, 4, 5], head)]);
        // Base mattress + pillow without strands would have <= 18 faces;
        // 8 strand boxes add visible faces above the mattress.
        assert!(m.quads.len() > 24, "expected loose straw strand quads, got {}", m.quads.len());
    }

    #[test]
    fn heightmaps_agree_across_storage_representations() {
        let mut blocks = ChunkData::new_dense(Block::AIR);
        blocks[crate::world::chunk::index(1, 4, 3)] = Block::STONE;
        blocks[crate::world::chunk::index(31, 31, 31)] = Block::STONE;
        let indices = blocks.iter().map(|b| b.0 as u8).collect::<Vec<_>>().into_boxed_slice().try_into().unwrap();
        let mut palette = Box::new([Block::AIR; 256]);
        palette[1] = Block::STONE;
        let paletted = ChunkData::Paletted { indices, palette, len: 2 };
        let compact = ChunkData::from_dense(blocks.clone());
        let direct = ChunkData::Dense(blocks);
        let heights = chunk_heights(&direct, 64);
        assert_eq!(heights[1 + 3 * CHUNK_SIZE], 68);
        assert_eq!(heights[31 + 31 * CHUNK_SIZE], 95);
        assert_eq!(heights[0], NO_HEIGHT);
        assert_eq!(chunk_heights(&compact, 64), heights);
        assert_eq!(chunk_heights(&paletted, 64), heights);
    }

    #[test]
    fn high_layers_render_cube_detail_and_cross_without_corrupting_geometry() {
        // Test-only registry entries mirror the render paths at the registry/layer limits.
        for (high, low, layer, pass) in [
            (Block(32767), Block::STONE, 4095, OPAQUE),
            (Block(32766), Block::STONE_STAIRS, 3072, OPAQUE),
            (Block(32765), Block::TALL_GRASS, 2560, CROSS),
        ] {
            let high = mesh_blocks(&[([31, 31, 31], high)]).quads_of(pass);
            let low = mesh_blocks(&[([31, 31, 31], low)]).quads_of(pass);
            assert_eq!(high.quads.len(), low.quads.len());
            for (high, low) in high.quads.iter().zip(&low.quads) {
                let detail = high[1] & DETAIL != 0;
                let high_bits = if detail {
                    (high[0] >> 5 & 1) | (high[0] >> 11 & 1) << 1 | (high[0] >> 17 & 1) << 2 | (high[0] >> 30 & 1) << 3
                } else {
                    high[1] >> 21 & 15
                };
                assert_eq!((high[1] & 255) | high_bits << 8, layer);
                assert_eq!(u32::from(quad_layer(*high)), layer);
                // v1.0 gap track 6c: a cross also names its offset kind,
                // which follows the block, not its layer.
                let offset_kind = if pass == CROSS { 7 << 24 } else { 0 };
                let coord_extras = if detail { (1 << 5) | (1 << 11) | (1 << 17) | (1 << 30) } else { offset_kind };
                assert_eq!(high[0] & !coord_extras, low[0] & !coord_extras);
                // v1.0 final track F3: stone also names its variant group.
                let layer_bits = 255 | if detail { 0 } else { 15 << 21 | 3 << WORD_GROUP_SHIFT };
                assert_eq!(high[1] & !layer_bits, low[1] & !layer_bits);
                assert_eq!(high[2], low[2]);
                if pass != CROSS {
                    assert_eq!(corners(*high), corners(*low));
                }
            }
        }
    }

    /// v1.9 Track 1: the ice and calcite families' stairs and walls draw
    /// their full blocks' layers, from 4096 (layer bit 12 in word 0 bit
    /// 31), with stone stairs' and a cobblestone wall's geometry, light and
    /// diagonals (which `chunk.wgsl` works out from the light words).
    #[test]
    fn track_1_stairs_and_walls_draw_layers_from_4096() {
        use crate::world::ice_calcite as ic;
        let lit = |b: Block| {
            mesh_blocks(&[([5, 5, 5], b), ([6, 6, 5], Block::STONE), ([5, 6, 6], Block::GLOWSTONE), ([4, 5, 5], b)])
        };
        let mut flips = [0; 2];
        for f in 0..4 {
            let layer = ic::SHAPE_BASES[usize::from(f)].info().tex[0];
            assert!(layer >= 4096, "{layer}");
            for (b, stone) in [(ic::stairs(f), Block::STONE_STAIRS), (ic::wall(f), Block::COBBLESTONE_WALL)] {
                let (ours, theirs) = (lit(b), lit(stone));
                assert_eq!(ours.face_quads, theirs.face_quads, "{b:?}");
                let (mut drawn, mut stone_count) = (0, 0);
                for (q, s) in ours.quads.iter().zip(&theirs.quads) {
                    assert_eq!(corners(*q), corners(*s), "{b:?}");
                    if q[1] & DETAIL != 0 {
                        assert_eq!(quad_layer(*q), layer, "{b:?} {q:x?}");
                        drawn += 1;
                        flips[quad_flip(*q) as usize] += 1;
                    } else {
                        stone_count += 1;
                    }
                }
                assert!(drawn > 0 && stone_count > 0, "{b:?}");
            }
        }
        assert!(flips[0] > 0 && flips[1] > 0, "{flips:?}");
    }

    /// v1.0 final track F3: full cubes with Java's random variants carry
    /// their group in word 1 and still merge (a top face runs x along v);
    /// their neighbours of another
    /// group (or none) don't merge with them.
    #[test]
    fn variant_groups_ride_on_normal_quads_and_keep_merging() {
        let mut blocks: Vec<([usize; 3], Block)> = (0..4).map(|x| ([x, 8, 8], Block::GRASS)).collect();
        blocks.extend((4..6).map(|x| ([x, 8, 8], Block::STONE)));
        blocks.push(([6, 8, 8], Block::NETHERRACK));
        blocks.push(([7, 8, 8], Block::SNOWY_GRASS));
        let mesh = mesh_blocks(&blocks).quads_of(OPAQUE);
        let tops: Vec<(u32, u32, u32)> = mesh
            .quads
            .iter()
            .filter(|q| (q[0] >> 18) & 7 == 2)
            .map(|q| (q[0] & 63, ((q[0] >> 26) & 31) + 1, (q[1] >> WORD_GROUP_SHIFT) & 3))
            .collect();
        let mut tops = tops;
        tops.sort();
        assert_eq!(
            tops,
            [(0, 4, variants::TURNED), (4, 2, variants::MIRRORED), (6, 1, variants::NETHERRACK), (7, 1, 0)]
        );
    }

    #[test]
    fn stored_wall_post_reaches_meshing_for_dry_and_waterlogged_stacks() {
        // Straight 3-wide wall rows, three levels high. A torch raises the
        // middle column's posts all the way down; its lowest post must
        // appear as an 8-pixel-wide face rather than the 6-pixel arms.
        for wet in [false, true] {
            let mut blocks = Vec::new();
            for y in 5..8 {
                for z in 4..7 {
                    blocks.push(([5, y, z], Block::COBBLESTONE_WALL.with_water(wet)));
                }
            }
            let low = mesh_blocks(&blocks);
            blocks.push(([5, 8, 5], Block::TORCH));
            let raised = mesh_blocks(&blocks);
            let post_face = |m: &MeshData| {
                m.quads.iter().any(|q| {
                    let c = corners(*q);
                    c.iter().all(|c| {
                        c.pos[0] == 5.25 && c.pos[1] >= 5.0 && c.pos[1] <= 6.0 && c.pos[2] >= 5.25 && c.pos[2] <= 5.75
                    }) && c.iter().any(|c| c.pos[1] == 6.0)
                })
            };
            assert!(!post_face(&low));
            assert!(post_face(&raised), "wet={wet}");
            if wet {
                assert!(raised.pass_quads(TRANSLUCENT) > 0);
            }
        }
    }

    #[test]
    fn single_block_has_six_faces() {
        let m = mesh_blocks(&[([5, 5, 5], Block::STONE)]);
        assert_eq!(m.pass_quads(OPAQUE), 6);
        assert_eq!(m.quads.len(), 6);
        assert_eq!(m.face_quads[OPAQUE], [1; 6]);
        // Every face is a unit square on the block's surface.
        for q in &m.quads {
            for c in corners(*q) {
                assert!(c.pos.iter().all(|&x| x == 5.0 || x == 6.0), "{c:?}");
            }
        }
    }

    #[test]
    fn quads_are_grouped_by_face_in_face_order() {
        let blocks = [
            ([5, 5, 5], Block::STONE),
            ([9, 5, 5], Block::STONE),
            ([9, 9, 9], Block::LEAVES),
            ([20, 20, 20], Block::WATER),
        ];
        let m = mesh_blocks(&blocks);
        assert_eq!(m.face_quads, [[2; 6], [1; 6], [1; 6], [0; 6]]);
        let faces: Vec<u32> = m.quads.iter().map(|q| (q[0] >> 18) & 7).collect();
        let fq = m.face_quads;
        let expected: Vec<u32> = (0..PASSES)
            .flat_map(|pass| FACE_ORDER[pass].iter().flat_map(move |&f| vec![f as u32; fq[pass][0] as usize]))
            .collect();
        assert_eq!(faces, expected);
    }

    #[test]
    fn adjacent_blocks_merge() {
        let m = mesh_blocks(&[([5, 5, 5], Block::STONE), ([6, 5, 5], Block::STONE)]);
        // v1.2 Track 9: every face merges but the underside, whose two
        // cells' corners differ by quarter levels of the skylight under them.
        for face in [0, 1, 2, 4, 5] {
            assert_eq!(m.quads.iter().filter(|q| (q[0] >> 18) & 7 == face).count(), 1, "face {face}");
        }
        let under: Vec<_> = m.quads.iter().filter(|q| (q[0] >> 18) & 7 == 3).collect();
        assert_eq!(under.len(), 2);
        assert_eq!(under[0][1], under[1][1], "same layer and AO");
        assert_ne!((under[0][2], under[0][3]), (under[1][2], under[1][3]), "different light");
    }

    #[test]
    fn full_layer_merges_lit_faces_and_shades_underside() {
        let blocks: Vec<_> = (0..32).flat_map(|x| (0..32).map(move |z| ([x, 0, z], Block::STONE))).collect();
        let m = mesh_blocks(&blocks);
        let quads_on = |face: u32| m.quads.iter().filter(|q| (q[0] >> 18) & 7 == face).count();
        // Sunlit top and sides merge into one quad each...
        for face in [0, 1, 2, 4, 5] {
            assert_eq!(quads_on(face), 1, "face {face}");
        }
        // ...while skylight fades toward the middle of the underside.
        assert!(quads_on(3) > 1);
    }

    #[test]
    fn water_and_leaves_go_to_their_passes() {
        let m = mesh_blocks(&[([1, 1, 1], Block::WATER), ([2, 1, 1], Block::WATER), ([10, 10, 10], Block::LEAVES)]);
        assert_eq!(m.pass_quads(OPAQUE), 0);
        assert_eq!(m.pass_quads(CUTOUT), 6);
        assert_eq!(m.pass_quads(TRANSLUCENT), 6);
    }

    #[test]
    fn ambient_occlusion_darkens_corners() {
        let m = mesh_blocks(&[([5, 0, 5], Block::STONE), ([6, 1, 5], Block::STONE)]);
        assert!(all_corners(&m).any(|c| c.ao < 3));
    }

    #[test]
    fn sky_is_bright_and_enclosed_space_is_dark() {
        // A sealed 3x3x3 stone box with an air cell inside: the inner faces
        // must be unlit while the outer top face sees full sky.
        let mut blocks = Vec::new();
        for x in 10..13 {
            for y in 10..13 {
                for z in 10..13 {
                    if (x, y, z) != (11, 11, 11) {
                        blocks.push(([x, y, z], Block::STONE));
                    }
                }
            }
        }
        let m = mesh_blocks(&blocks);
        let sky_levels: Vec<u32> = all_corners(&m).map(|c| c.sky).collect();
        assert!(sky_levels.contains(&15));
        assert!(sky_levels.contains(&0));
    }

    #[test]
    fn glowstone_lights_its_surroundings() {
        // Glowstone in a sealed room lights the inside walls.
        let mut blocks = Vec::new();
        for x in 8..15 {
            for y in 8..15 {
                for z in 8..15 {
                    let edge = x == 8 || x == 14 || y == 8 || y == 14 || z == 8 || z == 14;
                    if edge {
                        blocks.push(([x, y, z], Block::STONE));
                    }
                }
            }
        }
        blocks.push(([11, 11, 11], Block::GLOWSTONE));
        let m = mesh_blocks(&blocks);
        assert!(all_corners(&m).any(|c| c.block >= 12));
    }

    /// v1.10 Track 5 (ENV-04b): an attached icicle draws Java's frost shell
    /// (`template_icicle_base`): five plates' outer and inner faces as
    /// model faces (plane code 29), the outer one on the block it stands on
    /// culled; an icicle that isn't attached has none. Both keep their
    /// crossed planes. v1.12 Track 7: the side plates' faces in the cutout
    /// pass and the root plate's (`#top`, solid) in the opaque pass, as
    /// Java's layer by transparency puts them, and the inner faces a tenth
    /// of a pixel in (Java's 0.1 and 15.9), not at 0.001 and 15.999.
    #[test]
    fn attached_icicles_draw_their_frost_shell() {
        use crate::world::ice_blocks::{icicle, icicle_of, t};
        use crate::world::overworld_blocks::Thickness;
        let (m, placed) = mesh_placed(&[
            ([5, 0, 5], Block::STONE),
            ([5, 1, 5], icicle(false, Thickness::Frustum, true, false)),
            ([5, 2, 5], icicle(false, Thickness::Tip, false, false)),
        ]);
        let states: Vec<_> = placed.iter().map(|&b| icicle_of(b).map(|s| s.attached)).collect();
        assert_eq!(states, [None, Some(true), Some(false)], "{placed:?}");
        let model_in = |pass: usize, y: f32| -> Vec<[u32; 4]> {
            m.quads_of(pass)
                .quads
                .iter()
                .filter(|q| q[1] & DETAIL != 0 && q[1] >> 26 & 31 == PLANE_MODEL)
                .filter(|&&q| corners(q).iter().all(|c| c.pos[1] >= y && c.pos[1] <= y + 1.0))
                .copied()
                .collect()
        };
        let (sides, root) = (model_in(CUTOUT, 1.0), model_in(OPAQUE, 1.0));
        assert_eq!((sides.len(), root.len()), (8, 1), "ten faces less the bottom on the stone");
        assert_eq!(quad_layer(root[0]), t::ICICLE_TOP);
        for &side in &sides {
            assert_eq!(quad_layer(side), t::ICICLE_SIDE);
        }
        assert!(model_in(CUTOUT, 2.0).is_empty() && model_in(OPAQUE, 2.0).is_empty());
        assert!(m.pass_quads(CROSS) >= 4, "both icicles' crossed planes");
        // Each face's depth within its cell: the outer faces on the edges,
        // the inner ones (the root plate's facing up) a tenth of a pixel in.
        let depth = |q: [u32; 4]| detail_position(q, 0)[(q[0] >> 18 & 7) as usize / 2];
        assert_eq!(depth(root[0]), 0.1 / 16.0, "the standing icicle's root plate, at the bottom");
        let mut depths: Vec<f32> = sides.iter().map(|&q| depth(q)).collect();
        depths.sort_by(f32::total_cmp);
        assert_eq!(depths, [0.0, 0.0, 0.1 / 16.0, 0.1 / 16.0, 15.9 / 16.0, 15.9 / 16.0, 1.0, 1.0]);
    }

    /// v1.10 Track 5 (ENV-05): Java 26.4's `emissiveRendering` states (the
    /// magma block, active sculk sensors) draw full bright, flat, and
    /// neighbours' smooth lighting reads their cells as full bright; an
    /// inactive sensor and other light sources don't.
    #[test]
    fn emissive_states_draw_full_bright() {
        use crate::world::cave_blocks::{Phase, calibrated_sensor, sculk_sensor};
        let classes = light_classes();
        let is = |b: Block| classes[usize::from(b.0)] & EMISSIVE != 0;
        assert!(is(Block::MAGMA));
        assert!(is(sculk_sensor(Phase::Active, false)) && is(sculk_sensor(Phase::Active, true)));
        assert!(is(calibrated_sensor(crate::world::block::Facing::North, Phase::Active, false)));
        for b in [sculk_sensor(Phase::Inactive, false), sculk_sensor(Phase::Cooldown, false)] {
            assert!(!is(b), "{b:?}");
        }
        for b in [Block::GLOWSTONE, Block::STONE, Block::LAVA, Block::TORCH] {
            assert!(!is(b), "{b:?}");
        }
        let mut blocks = Vec::new();
        for x in 4..8 {
            for z in 4..8 {
                blocks.push(([x, 0, z], Block::STONE));
            }
        }
        blocks.push(([5, 1, 5], Block::MAGMA));
        let m = mesh_blocks(&blocks);
        let inside = |c: &Corner, lo: [f32; 3]| (0..3).all(|k| c.pos[k] >= lo[k] && c.pos[k] <= lo[k] + 1.0);
        let magma: Vec<Corner> = all_corners(&m).filter(|c| inside(c, [5.0, 1.0, 5.0]) && c.pos[1] > 1.0).collect();
        assert!(magma.len() >= 12, "{}", magma.len());
        for c in &magma {
            assert_eq!((c.sky, c.block, c.ao), (15, 15, 3), "{c:?}");
        }
        // The floor beside it reads its cell at 15: above magma's own
        // light (3) could give.
        let floor = all_corners(&m).filter(|c| c.face == 2 && c.pos[1] == 1.0);
        assert!(floor.map(|c| c.block).max() > Some(3));
        // An active sensor's faces are full bright; an inactive one's
        // aren't (its own light is 1).
        let sensor = |phase: Phase| {
            let m = mesh_blocks(&[([5, 0, 5], Block::STONE), ([5, 1, 5], sculk_sensor(phase, false))]);
            let quads: Vec<[Corner; 4]> = m
                .quads
                .iter()
                .map(|&q| corners(q))
                .filter(|c| c.iter().all(|c| inside(c, [5.0, 1.0, 5.0])) && c.iter().any(|c| c.pos[1] > 1.0))
                .collect();
            assert!(!quads.is_empty());
            quads.iter().flatten().map(|c| c.block).min().unwrap()
        };
        assert_eq!(sensor(Phase::Active), 15);
        assert!(sensor(Phase::Inactive) < 15);
    }

    #[test]
    fn corners_wind_counter_clockwise_seen_from_outside() {
        // Mixed AO and light so both triangulation diagonals occur.
        let m = mesh_blocks(&[([5, 5, 5], Block::STONE), ([6, 6, 5], Block::STONE), ([5, 6, 6], Block::GLOWSTONE)]);
        let mut flips = [0; 2];
        for &q in &m.quads {
            flips[quad_flip(q) as usize] += 1;
            let c = corners(q);
            let normal = [[1., 0., 0.], [-1., 0., 0.], [0., 1., 0.], [0., -1., 0.], [0., 0., 1.], [0., 0., -1.]]
                [c[0].face as usize];
            let v = |i: usize| glam::Vec3::from_array(c[i].pos);
            for (a, b, t) in [(0, 1, 2), (2, 3, 0)] {
                let n = (v(b) - v(a)).cross(v(t) - v(a));
                assert!(n.dot(glam::Vec3::from_array(normal)) > 0.0, "{q:x?}");
            }
        }
        assert!(flips[0] > 0 && flips[1] > 0, "{flips:?}");
    }

    /// v1.0 Track 8 (BLD-05c): amethyst buds and clusters on walls draw as
    /// Java's cross model turned onto its side, pointing away from the wall
    /// (blockstates `x: 90` with `y` 0/90/180/270); upright and hanging buds
    /// stay upright crosses. Waterlogged buds keep their cross too.
    #[test]
    fn wall_amethyst_buds_are_crosses_turned_away_from_their_wall() {
        use crate::world::overworld_blocks::{amethyst_bud_facing, bud_facing};
        for size in 0..4 {
            for (facing, turn) in [
                (glam::IVec3::X, 1),
                (glam::IVec3::NEG_X, 1 | 4),
                (glam::IVec3::Z, 2),
                (glam::IVec3::NEG_Z, 2 | 4),
                (glam::IVec3::Y, 0),
                (glam::IVec3::NEG_Y, 0),
            ] {
                let bud = amethyst_bud_facing(size, facing);
                assert_eq!(bud_facing(bud), Some((size, facing)));
                for b in [bud, bud.with_water(true)] {
                    let m = mesh_blocks(&[([5, 5, 5], b)]);
                    let crosses: Vec<_> = m.quads.iter().filter(|q| (q[0] >> 18 & 7) >= 6).collect();
                    assert_eq!(crosses.len(), 2, "{} {facing}", b.name());
                    for q in crosses {
                        assert_eq!(q[0] >> 21 & 7, turn, "{} {facing}", b.name());
                    }
                    // No box faces remain for the dry bud.
                    if !b.is_waterlogged() {
                        assert_eq!(m.quads.len(), 2, "{} {facing}", b.name());
                    }
                }
                assert_eq!(side_cross(bud), (turn != 0).then_some(turn));
            }
        }
    }

    #[test]
    fn all_structure_modes_and_jigsaw_orientations_draw_their_marked_faces() {
        use crate::commands::blocks::with_property;
        use crate::world::{crafter::ORIENTATIONS, technical_blocks::t};

        let check = |block: Block, layers: [u16; 6]| {
            let m = mesh_blocks(&[([5, 5, 5], block)]);
            assert_eq!(m.face_quads[OPAQUE], [1; 6], "{block:?}");
            assert_eq!(m.quads.len(), 6);
            for q in m.quads {
                let face = (q[0] >> 18 & 7) as usize;
                assert_eq!(quad_layer(q), layers[face], "{block:?} face {face}");
            }
        };
        for (i, mode) in ["save", "load", "corner", "data"].into_iter().enumerate() {
            let block = with_property(Block::STRUCTURE_BLOCK, "mode", mode).unwrap();
            check(block, [t::STRUCTURE + i as u16; 6]);
        }
        let face = |dir: &str| ["east", "west", "up", "down", "south", "north"].iter().position(|&n| n == dir).unwrap();
        for orientation in ORIENTATIONS {
            let block = with_property(Block::JIGSAW, "orientation", orientation).unwrap();
            let (front, top) = orientation.split_once('_').unwrap();
            let mut layers = [t::SIDE; 6];
            layers[face(front)] = t::FRONT;
            layers[face(front) ^ 1] = t::BACK;
            layers[face(top)] = t::TOP;
            check(block, layers);
        }
    }

    #[test]
    fn invisible_map_blocks_draw_only_their_water_and_leave_neighbour_faces() {
        use crate::commands::blocks::with_property;

        // These high IDs fall outside the no-pack sample. Exercise all
        // sixteen light levels with and without water.
        let lights = (0..16).map(|level| with_property(Block::LIGHT, "level", &level.to_string()).unwrap());
        let water = mesh_blocks(&[([5, 5, 5], Block::WATER)]);
        for block in [Block::BARRIER, Block::STRUCTURE_VOID].into_iter().chain(lights) {
            let dry = mesh_blocks(&[([5, 5, 5], block), ([6, 5, 5], Block::STONE)]);
            assert_eq!(dry.quads.len(), 6, "{block:?}");
            assert_eq!(dry.face_quads[OPAQUE], [1; 6], "{block:?}");
            if block != Block::STRUCTURE_VOID {
                let wet = mesh_blocks(&[([5, 5, 5], block.with_water(true))]);
                assert_eq!(wet.quads.len(), water.quads.len(), "{block:?}");
                assert_eq!(wet.face_quads, water.face_quads, "{block:?}");
            }
        }
    }

    #[test]
    fn plants_are_two_crossed_quads_that_hide_nothing() {
        let m = mesh_blocks(&[([5, 5, 5], Block::STONE), ([6, 5, 5], Block::TALL_GRASS)]);
        // The stone keeps all six faces, including the one behind the grass.
        assert_eq!(m.pass_quads(OPAQUE), 6);
        assert_eq!(m.pass_quads(CROSS), 2);
        assert_eq!(m.face_quads[CROSS], [2, 0, 0, 0, 0, 0]);
        let cross = &m.quads[m.quads.len() - 2..];
        let faces: Vec<u32> = cross.iter().map(|q| (q[0] >> 18) & 7).collect();
        assert_eq!(faces, [6, 7]);
        let grass = cross[0];
        assert_eq!([grass[0] & 63, grass[0] >> 6 & 63, grass[0] >> 12 & 63], [6, 5, 5]);
        assert_eq!(grass[1] & 0xFF, crate::world::block::tex::TALL_GRASS as u32);
        // Open sky: full skylight on every corner.
        assert_eq!(grass[2] & 15, 15);
    }

    /// v1.14 Track 1: `template_torch.json` and `template_torch_wall.json`:
    /// four faces around the stick, its top and its bottom, lit by the
    /// torch's own light.
    #[test]
    fn torches_mesh_javas_stick_standing_or_leaning() {
        use crate::world::{nether_biome_blocks::SOUL_TORCH, wall_torches};
        for (standing, soul, layer, light) in
            [(Block::TORCH, false, tex::TORCH, 14), (SOUL_TORCH, true, tex::SOUL_TORCH, 10)]
        {
            let mut blocks = vec![standing];
            blocks.extend(wall_torches::FACINGS.map(|f| wall_torches::block(soul, f)));
            for b in blocks {
                let m = mesh_blocks(&[([9, 9, 9], b)]);
                assert_eq!(m.quads.len(), 6, "{b:?}");
                // Leaning faces look along no axis, so they go with the
                // faces drawn from every side.
                assert_eq!(m.pass_quads(CROSS), if b == standing { 0 } else { 6 }, "{b:?}");
                for q in &m.quads {
                    assert_eq!(q[1] & 0xFF, u32::from(layer) & 0xFF, "{b:?}");
                    // A face on the cell's edge takes the light beside it.
                    assert!((light - 1..=light).contains(&(q[2] >> 4 & 15)), "{b:?}");
                }
            }
        }
    }

    #[test]
    fn fire_lights_its_cell_and_neighbours_with_identical_meshes_at_every_age() {
        let mesh = |age| mesh_blocks(&[([8, 8, 8], Block::STONE), ([8, 9, 8], Block::fire(age))]);
        let young = mesh(0);
        assert_eq!(young.pass_quads(CROSS), 2);
        assert_eq!(young.quads, mesh(15).quads);
        let fire = young.quads.last().unwrap();
        assert_eq!((fire[2] >> 4) & 15, 15);
        assert!(young.quads.iter().any(|q| q[1] & 255 != tex::FIRE_0 as u32 && (q[2] >> 4) & 15 >= 14));
    }

    #[test]
    fn torch_lights_a_sealed_room() {
        let mut blocks = Vec::new();
        for x in 8..15 {
            for y in 8..15 {
                for z in 8..15 {
                    if x == 8 || x == 14 || y == 8 || y == 14 || z == 8 || z == 14 {
                        blocks.push(([x, y, z], Block::STONE));
                    }
                }
            }
        }
        blocks.push(([11, 9, 11], Block::TORCH));
        let m = mesh_blocks(&blocks);
        assert!(all_corners(&m.quads_of(OPAQUE)).any(|c| c.block >= 11));
    }

    #[test]
    fn lava_and_water_show_faces_to_each_other() {
        let m = mesh_blocks(&[([5, 5, 5], Block::LAVA), ([6, 5, 5], Block::WATER)]);
        // Each keeps the face it shares with the other fluid: no merged blob.
        assert_eq!(m.pass_quads(TRANSLUCENT), 12);
        let top =
            m.quads.iter().find(|q| (q[0] >> 18) & 7 == 2 && q[1] & 0xFF == crate::world::block::tex::LAVA as u32);
        assert_eq!(top.unwrap()[1] >> 16 & 31, Block::LAVA.fluid_drop() as u32);
    }

    /// v1.0 second gap round R6b: each half of a bed of every facing draws
    /// Java's `template_bed_head` or `template_bed_foot` faces, facing from
    /// the foot to the head, in its colour's layers; a lone half faces
    /// north.
    #[test]
    fn beds_are_javas_baked_models() {
        use crate::color::DyeColor;
        use crate::content::model_art::{BED_DOWN, BED_HEAD_NORTH, BedFace, bed_layer};
        let fixture = baked_fixture();
        let names = ["south", "north", "east", "west"];
        for colour in [DyeColor::Red, DyeColor::Cyan, DyeColor::White] {
            for (fi, facing) in [Facing::South, Facing::North, Facing::East, Facing::West].into_iter().enumerate() {
                for head in [false, true] {
                    let o = facing.offset();
                    let o = if head { -o } else { o };
                    let partner = [5 + o.x, 5 + o.y, 5 + o.z].map(|c| c as usize);
                    let me = Block::colored_bed(colour, head);
                    let mesh = mesh_blocks(&[([5, 5, 5], me), (partner, Block::colored_bed(colour, !head))]);
                    let label = format!("facing={},part={}", names[fi], if head { "head" } else { "foot" });
                    let drawn = check_java_faces(&mesh, &fixture["j_beds"][&label], &format!("{colour:?} {label}"));
                    let c = colour as u8;
                    let own =
                        [BedFace::Up, BedFace::South, BedFace::West, BedFace::East].map(|f| bed_layer(c, head, f));
                    for (f, l) in drawn {
                        let l = l as u16;
                        assert!(l == BED_DOWN || l == BED_HEAD_NORTH || own.contains(&l), "{label}: layer {l}");
                        if f.dir == 2 && f.pos[0][1] == 9 * 256 {
                            assert_eq!(l, bed_layer(c, head, BedFace::Up), "{label}: the top");
                        }
                    }
                }
            }
        }
        let lone = mesh_blocks(&[([5, 5, 5], Block::BED_HEAD)]);
        check_java_faces(&lone, &fixture["j_beds"]["facing=north,part=head"], "a lone head");
    }

    #[test]
    fn water_lowers_only_the_upper_edge() {
        // A single water block with a partial level: tops and the upper edge
        // of the sides are lowered, the bottom face is not.
        let m = mesh_blocks(&[([5, 5, 5], Block::flowing_water(3))]);
        assert_eq!(m.pass_quads(TRANSLUCENT), 6);
        let drop = Block::flowing_water(3).fluid_drop() as f32 / 16.0;
        assert!(drop > 0.0);
        for &q in &m.quads {
            for c in corners(q) {
                assert_eq!(c.ao, 3);
                let expected = match c.face {
                    2 => &[6.0 - drop][..],
                    3 => &[5.0][..],
                    _ => &[5.0, 6.0 - drop][..],
                };
                assert!(expected.contains(&c.pos[1]), "{c:?}");
            }
        }
    }

    /// Enhanced graphics' fluid data ([`fluid_data`]) in the water quads'
    /// AO bits, inverted: per face, sorted.
    fn fluid_bits(m: &MeshData, face: u32) -> Vec<u32> {
        let water = |q: &&[u32; 4]| q[1] & 0xFF == u32::from(crate::world::block::tex::WATER);
        let mut bits: Vec<_> =
            m.quads.iter().filter(water).filter(|q| (q[0] >> 18) & 7 == face).map(|q| !(q[1] >> 8) & 0xFF).collect();
        bits.sort_unstable();
        bits
    }

    #[test]
    fn fluids_carry_their_flow_and_falls() {
        use crate::world::block::Fluid;
        let mesh_blocks = |cells: &[([usize; 3], Block)]| mesh_placed_with(cells, true).0;
        // A fall onto the middle of a pool: the tops round it foam on the
        // side it lands, and the fall's sides know they pass a fall that
        // reaches water just below. The fall's own top has nothing.
        let mut cells = vec![([5, 6, 5], Fluid::Water.falling()), ([5, 7, 5], Fluid::Water.falling())];
        for x in 4..=6 {
            for z in 4..=6 {
                cells.push(([x, 5, z], Block::WATER));
            }
        }
        let m = mesh_blocks(&cells);
        // Without Water Detail the pool and the fall mesh as they did,
        // merged across the cells the data tells apart.
        let classic = mesh_placed(&cells).0;
        assert!(classic.quads.iter().all(|q| (q[1] >> 8) & 0xFF == 0xFF));
        assert!(classic.quads.len() <= m.quads.len(), "{} {}", classic.quads.len(), m.quads.len());
        assert_eq!(fluid_bits(&m, 2), [0, 0, 0, 0, 0, 1 << 4, 1 << 5, 1 << 6, 1 << 7]);
        // Each side: the pool's and the fall's upper cell, which no fall
        // passes, the fall's lower cell, and the cell it lands in, which
        // rises 2/16 out of the pool round it.
        for face in [0, 1, 4, 5] {
            let fall = (FLUID_FALL | FLUID_LANDS) as u32;
            let landing = (FLUID_FALL | FLUID_STEP) as u32;
            assert_eq!(fluid_bits(&m, face), [0, 0, landing, fall], "{face}");
        }
        assert!(fluid_bits(&m, 3).iter().all(|&b| b == 0));

        // Java's flow: down a row of levels toward +x, and between two
        // sources toward +x and +z.
        let row = [
            ([10, 5, 10], Block::WATER),
            ([11, 5, 10], Block::flowing_water(1)),
            ([12, 5, 10], Block::flowing_water(2)),
        ];
        assert_eq!(fluid_bits(&mesh_blocks(&row), 2), [0, FLUID_FLOWS as u32, FLUID_FLOWS as u32]);
        let corner = [([19, 5, 20], Block::WATER), ([20, 5, 19], Block::WATER), ([20, 5, 20], Block::flowing_water(1))];
        assert_eq!(fluid_bits(&mesh_blocks(&corner), 2), [0, 0, FLUID_FLOWS as u32 | 1]);

        // A lone still block has none, so it meshes as it did before.
        let still = mesh_blocks(&[([5, 5, 5], Block::WATER)]);
        assert!(still.quads.iter().all(|q| (q[1] >> 8) & 0xFF == 0xFF));
    }

    #[test]
    fn frogspawn_cutout_mesh_uses_the_exact_half_sixteenth_top() {
        let m = mesh_blocks(&[([5, 4, 5], Block::WATER), ([5, 5, 5], crate::world::frog_blocks::FROGSPAWN)]);
        let pass = m.quads_of(CUTOUT);
        // v1.0 gap track 6e: Java's plane, its top and bottom at 1.5/16.
        assert_eq!(pass.quads.len(), 2);
        assert!(m.quads_of(OPAQUE).quads.is_empty());
        let ys: Vec<_> = all_corners(&pass).map(|c| c.pos[1]).collect();
        assert!(ys.iter().all(|y| *y == 5.09375), "{ys:?}");
    }

    #[test]
    fn stairs_are_detail_quads_inside_their_cell() {
        let stairs = Block::STONE_STAIRS.with_facing(Facing::East);
        let m = mesh_blocks(&[([5, 5, 5], stairs), ([5, 4, 5], Block::STONE)]);
        let opaque = m.quads_of(OPAQUE);
        let detail: Vec<_> = opaque.quads.iter().filter(|q| q[1] >> 31 == 1).copied().collect();
        // Slab: 6 faces but its bottom sits on stone. Tall half: 5 faces
        // (its underside is inside the slab). The stone keeps all six.
        assert_eq!(detail.len(), 5 + 5);
        assert_eq!(opaque.quads.len() - detail.len(), 6);
        for &q in &detail {
            assert_eq!(q[1] & 0xFF, tex::STONE as u32);
            for c in corners(q) {
                assert!(c.pos.iter().all(|&x| (5.0..=6.0).contains(&x)), "{c:?}");
                assert!(c.sky > 0, "lit: {c:?}");
            }
        }
        // The step is at half height, and the tall half's top covers only
        // the west (back) half.
        let tops: Vec<_> = detail.iter().map(|&q| corners(q)).filter(|c| c[0].face == 2).collect();
        assert!(tops.iter().any(|c| c[0].pos[1] == 5.5));
        let top = tops.iter().find(|c| c[0].pos[1] == 6.0).unwrap();
        assert!(top.iter().all(|c| c.pos[0] <= 5.5));
    }

    #[test]
    fn fences_join_and_ladders_are_cutout() {
        let m =
            mesh_blocks(&[([5, 5, 5], Block::OAK_FENCE), ([6, 5, 5], Block::OAK_FENCE), ([9, 5, 5], Block::LADDER)]);
        // A lone post has 6 faces; joined posts add rails between them.
        let opaque = m.pass_quads(OPAQUE);
        let lone = mesh_blocks(&[([5, 5, 5], Block::OAK_FENCE)]).pass_quads(OPAQUE);
        assert_eq!(lone, 6);
        assert!(opaque > 2 * lone, "{opaque}");
        // A ladder is a thin cutout panel.
        let ladder = m.quads_of(CUTOUT);
        assert_eq!(ladder.quads.len(), 6);
        assert!(ladder.quads.iter().all(|q| q[1] & 0xFF == tex::LADDER as u32));
    }

    /// Vines are a see-through plate against their wall (v1.0 Track 10b):
    /// drawn in the alpha-tested pass, so the wall shows between the leaves.
    #[test]
    fn vines_are_cutout() {
        let vine = crate::world::overworld_blocks::vine(crate::world::block::Facing::South);
        let m = mesh_blocks(&[([5, 5, 5], vine)]);
        assert_eq!(m.pass_quads(OPAQUE), 0);
        assert!(m.pass_quads(CUTOUT) > 0);
    }

    /// v1.0 gap Track 5c: a lit portal is Java's `nether_portal_ns` (along
    /// X) or `nether_portal_ew` (along Z) model: per block, the two broad
    /// faces of a 4/16 plane through the middle of the cell, translucent,
    /// with nothing drawn between portal blocks or against the frame, and
    /// lit flat by the cell's own light (no ambient occlusion, as Java draws
    /// light-emitting blocks).
    #[test]
    fn nether_portals_are_javas_thin_plane_along_their_axis() {
        for along_x in [true, false] {
            let at = |a: usize, y: usize| if along_x { [a, y, 5] } else { [5, y, a] };
            let mut blocks = Vec::new();
            for a in 4..=7 {
                for y in 4..=8 {
                    let edge = a == 4 || a == 7 || y == 4 || y == 8;
                    let b = if edge { Block::OBSIDIAN } else { crate::world::portal::of_axis(along_x) };
                    blocks.push((at(a, y), b));
                }
            }
            let m = mesh_blocks(&blocks);
            let portal = m.quads_of(TRANSLUCENT);
            assert_eq!(portal.quads.len(), 2 * 6, "along x: {along_x}");
            let thin = if along_x { 2 } else { 0 };
            let mut faces = [0; 6];
            for &q in &portal.quads {
                assert_eq!(q[1] >> 31, 1, "a detail quad");
                assert_eq!(quad_layer(q), tex::PORTAL);
                let cs = corners(q);
                let face = cs[0].face as usize;
                faces[face] += 1;
                assert_eq!(face / 2, thin);
                let depth = 5.0 + if face.is_multiple_of(2) { 10.0 / 16.0 } else { 6.0 / 16.0 };
                for c in cs {
                    assert!((c.pos[thin] - depth).abs() < 1e-6, "{c:?}");
                    assert_eq!((c.ao, c.block, c.sky), (3, 11, cs[0].sky), "{c:?}");
                }
            }
            assert_eq!(faces[2 * thin], 6);
            // An older save's portal draws the same once its axis is read
            // from the frame beside it.
            let legacy: Vec<_> =
                blocks.iter().map(|&(p, b)| (p, if b.is_nether_portal() { Block::NETHER_PORTAL } else { b })).collect();
            assert_eq!(mesh_blocks(&legacy).quads_of(TRANSLUCENT).quads, portal.quads);
        }
    }

    /// v1.0 gap track 6e: every door, trapdoor and glass pane face, and
    /// every glazed terracotta face, takes the UVs Java 26.3's models give
    /// it, corner by corner (`tests/fixtures/java/26.3/block_model_uvs.json`,
    /// read from the jar's models and blockstates by
    /// `tools/extract_java_model_uvs.py`: each face's world rectangle and
    /// each vertex's position and UV). Faces Java's model doesn't list keep
    /// the default UVs.
    #[test]
    fn shaped_faces_take_javas_model_uvs() {
        use crate::world::block::Shaped;
        type Faces = Vec<(usize, [f32; 3], [f32; 3], Vec<([f32; 3], [f32; 2])>)>;
        let fixture: std::collections::HashMap<String, std::collections::HashMap<String, Faces>> =
            serde_json::from_str(include_str!("../tests/fixtures/java/26.3/block_model_uvs.json")).unwrap();
        let wrap = |t: [f32; 2]| t.map(|x| x.rem_euclid(16.0));
        let near = |a: [f32; 2], b: [f32; 2]| {
            let d = |x: f32, y: f32| ((x - y).rem_euclid(16.0)).min((y - x).rem_euclid(16.0));
            d(a[0], b[0]) < 1e-3 && d(a[1], b[1]) < 1e-3
        };
        // Checks the detail quads of the block at `at` against `faces`;
        // returns how many of them Java's model lists.
        let check = |m: &MeshData, at: [usize; 3], faces: &Faces, what: &str| {
            let mut matched = 0;
            for &q in m.quads.iter().filter(|q| q[1] & DETAIL != 0 && (q[0] >> 18 & 7) < 6) {
                let cell = [q[0] & 31, q[0] >> 6 & 31, q[0] >> 12 & 31].map(|x| x as usize);
                if cell != at {
                    continue;
                }
                let face = (q[0] >> 18 & 7) as usize;
                let corners: Vec<[f32; 3]> = (0..4).map(|c| detail_position(q, c).map(|x| x * 16.0)).collect();
                let lo: [f32; 3] = std::array::from_fn(|a| corners.iter().map(|p| p[a]).fold(f32::MAX, f32::min));
                let hi: [f32; 3] = std::array::from_fn(|a| corners.iter().map(|p| p[a]).fold(f32::MIN, f32::max));
                let Some((_, _, _, verts)) = faces.iter().find(|f| f.0 == face && f.1 == lo && f.2 == hi) else {
                    continue;
                };
                matched += 1;
                for (c, p) in corners.iter().enumerate() {
                    let (_, java) = verts.iter().find(|(vp, _)| vp == p).expect("a Java vertex at each corner");
                    let ours = detail_uv(q, c as u32);
                    assert!(
                        near(ours, wrap(*java)),
                        "{what} face {face} {lo:?}-{hi:?} corner {p:?}: {ours:?} vs {java:?}"
                    );
                }
            }
            matched
        };
        let facing_name = |f: Facing| ["south", "north", "east", "west"][java_uv::facing_index(f)];
        // Doors, both halves and hinges.
        let doors = &fixture["doors"];
        let mut checked = 0;
        for id in 0..crate::world::block::STATE_CAPACITY as u16 {
            let lower = Block(id);
            if !matches!(lower.shaped(), Some(Shaped::Door { upper: false, .. }))
                || crate::world::mount_states::is_right_hinge(lower)
            {
                continue;
            }
            let Some(right) = crate::world::mount_states::right_of(lower) else { continue };
            let upper = (0..crate::world::block::STATE_CAPACITY as u16)
                .map(Block)
                .find(|u| u.name() == lower.name() && matches!(u.shaped(), Some(Shaped::Door { upper: true, .. })));
            for b in [lower, right] {
                let mut blocks = vec![([5, 5, 5], b)];
                if let Some(u) = upper {
                    blocks.push(([5, 6, 5], u));
                }
                let (m, placed) = mesh_placed(&blocks);
                let b = placed[0];
                for (at, half) in [([5, 5, 5], "lower"), ([5, 6, 5], "upper")] {
                    if half == "upper" && upper.is_none() {
                        continue;
                    }
                    let Some(Shaped::Door { facing, open, .. }) = b.shaped() else { unreachable!() };
                    let label = format!(
                        "facing={},half={half},hinge={},open={open}",
                        facing_name(facing.clockwise().clockwise()),
                        if crate::world::mount_states::is_right_hinge(b) { "right" } else { "left" }
                    );
                    let faces = &doors[&label];
                    let matched = check(&m, at, faces, &format!("{} {label}", b.name()));
                    if matched != faces.len() {
                        let ours: Vec<_> = m
                            .quads
                            .iter()
                            .filter(|q| q[1] & DETAIL != 0)
                            .map(|&q| {
                                let c: Vec<[f32; 3]> =
                                    (0..4).map(|c| detail_position(q, c).map(|x| x * 16.0)).collect();
                                (q[0] >> 18 & 7, q[0] & 31, q[0] >> 6 & 31, q[0] >> 12 & 31, c[0], c[2])
                            })
                            .collect();
                        let java: Vec<_> = faces.iter().map(|f| (f.0, f.1, f.2)).collect();
                        panic!("{} {label}: {matched} of {}: ours {ours:?} java {java:?}", b.name(), faces.len());
                    }
                    checked += 1;
                }
            }
        }
        assert!(checked >= 2 * 2 * 8 * 13, "{checked} door halves");
        // Trapdoors: both templates.
        let mut trapdoors = 0;
        for id in 0..crate::world::block::STATE_CAPACITY as u16 {
            let b = Block(id);
            let Some(crate::world::redstone_blocks::Component::Trapdoor { facing, open, top, .. }) =
                crate::world::redstone_blocks::component(b)
            else {
                continue;
            };
            if b.is_waterlogged() {
                continue;
            }
            let family = if java_uv::orientable_trapdoor(b) { "orientable_trapdoors" } else { "trapdoors" };
            let label =
                format!("facing={},half={},open={open}", facing_name(facing), if top { "top" } else { "bottom" });
            let faces = &fixture[family][&label];
            let (m, placed) = mesh_placed(&[([5, 5, 5], b)]);
            if placed[0] != b {
                // An unpowered iron trapdoor shuts.
                continue;
            }
            let matched = check(&m, [5, 5, 5], faces, &format!("{} {label}", b.name()));
            assert_eq!(matched, faces.len(), "{} {label}", b.name());
            trapdoors += 1;
        }
        assert!(trapdoors >= 16 * 14, "{trapdoors} trapdoors");
        // Glass panes, every set of connections (stone beside each joined side).
        for bits in 0..16usize {
            let label: String =
                ["n", "e", "s", "w"].iter().enumerate().filter(|(i, _)| bits >> i & 1 == 1).map(|(_, s)| *s).collect();
            let faces = &fixture["panes"][if label.is_empty() { "-" } else { &label }];
            for pane in [Block::GLASS_PANE, Block::stained_pane(crate::color::DyeColor::Red)] {
                let mut blocks = vec![([5, 5, 5], pane)];
                for (i, at) in [[5, 5, 4], [6, 5, 5], [5, 5, 6], [4, 5, 5]].into_iter().enumerate() {
                    if bits >> i & 1 == 1 {
                        blocks.push((at, Block::GLASS));
                    }
                }
                let m = mesh_blocks(&blocks);
                let matched = check(&m, [5, 5, 5], faces, &format!("{} {label}", pane.name()));
                assert!(matched >= 4, "{} {label}: {matched}", pane.name());
            }
        }
        // Glazed terracotta: whole faces, the layer's quarter turn on the
        // planar UVs (`render::textures::glazed_pixel`).
        for (i, facing) in [Facing::South, Facing::North, Facing::East, Facing::West].into_iter().enumerate() {
            let b = Block::glazed(crate::color::DyeColor::Lime).with_facing(facing);
            assert_eq!(b, Block(Block::glazed(crate::color::DyeColor::Lime).0 + i as u16));
            let faces = &fixture["glazed"][&format!("facing={}", facing_name(facing))];
            let m = mesh_blocks(&[([5, 5, 5], b)]);
            let mut seen = 0;
            for &q in &m.quads {
                let face = (q[0] >> 18 & 7) as usize;
                let layer = (q[1] & 255 | (q[1] >> 21 & 15) << 8) as u16;
                let turn = (layer - tex::GLAZED) % 4;
                let (_, _, _, verts) = faces.iter().find(|f| f.0 == face).expect("every face listed");
                for c in corners(q) {
                    let p = [c.pos[0] - 5.0, c.pos[1] - 5.0, c.pos[2] - 5.0].map(|x| x * 16.0);
                    let g = face_uv(face, [p[0] / 16.0, p[1] / 16.0, p[2] / 16.0]).map(|x| x * 16.0);
                    let base = match turn {
                        1 => [g[1], -g[0]],
                        2 => [-g[0], -g[1]],
                        3 => [-g[1], g[0]],
                        _ => g,
                    };
                    let (_, java) = verts.iter().find(|(vp, _)| *vp == p).expect("a Java vertex");
                    assert!(near(wrap(base), wrap(*java)), "{facing:?} face {face}: {base:?} vs {java:?}");
                }
                seen += 1;
            }
            assert_eq!(seen, 6, "{facing:?}");
        }
    }

    /// v1.0 gap track 6f: a trapdoor item is the jar's unturned
    /// `*_trapdoor_bottom` model: every face of its box, corner by corner,
    /// takes the UVs of the north-facing, bottom, closed state.
    #[test]
    fn trapdoor_items_take_javas_model_uvs() {
        type Faces = Vec<(usize, [f32; 3], [f32; 3], Vec<([f32; 3], [f32; 2])>)>;
        let fixture: std::collections::HashMap<String, std::collections::HashMap<String, Faces>> =
            serde_json::from_str(include_str!("../tests/fixtures/java/26.3/block_model_uvs.json")).unwrap();
        let near = |a: [f32; 2], b: [f32; 2]| {
            let d = |x: f32, y: f32| ((x - y).rem_euclid(16.0)).min((y - x).rem_euclid(16.0));
            d(a[0], b[0]) < 1e-3 && d(a[1], b[1]) < 1e-3
        };
        let mut checked = 0;
        for id in 0..crate::world::block::STATE_CAPACITY as u16 {
            let b = Block(id);
            if !matches!(
                crate::world::redstone_blocks::component(b),
                Some(crate::world::redstone_blocks::Component::Trapdoor { open: false, top: false, .. })
            ) || b.is_waterlogged()
            {
                continue;
            }
            let family = if java_uv::orientable_trapdoor(b) { "orientable_trapdoors" } else { "trapdoors" };
            let faces = &fixture[family]["facing=north,half=bottom,open=false"];
            let boxes = shape::item_boxes(b);
            assert_eq!(boxes.as_slice().len(), 1, "{}", b.name());
            let bx = boxes.as_slice()[0];
            for face in 0..6 {
                let (d, positive) = (face / 2, face % 2 == 0);
                let (u, v) = ((d + 1) % 3, (d + 2) % 3);
                let corner = |a: bool, bb: bool| {
                    let mut p = [0u8; 3];
                    p[d] = if positive { bx.max[d] } else { bx.min[d] };
                    p[u] = if a { bx.max[u] } else { bx.min[u] };
                    p[v] = if bb { bx.max[v] } else { bx.min[v] };
                    p.map(f32::from)
                };
                let c = [corner(false, false), corner(true, false), corner(true, true), corner(false, true)];
                let uv = item_face_uvs(b, face, bx.min, bx.max, c.map(|p| face_uv(face, p.map(|x| x / 16.0))));
                let (_, _, _, verts) = faces.iter().find(|f| f.0 == face).expect("every face in Java's model");
                for (p, t) in c.iter().zip(uv) {
                    let (_, java) = verts.iter().find(|(vp, _)| vp == p).expect("a Java vertex at each corner");
                    let ours = t.map(|x| x * 16.0);
                    assert!(near(ours, *java), "{} face {face} {p:?}: {ours:?} vs {java:?}", b.name());
                    assert!(t.iter().all(|x| (-1e-3..=1.0 + 1e-3).contains(x)), "{} face {face}: {t:?}", b.name());
                }
            }
            checked += 1;
        }
        assert!(checked >= 4 * 14, "{checked} trapdoor states");
    }

    /// A fixture face: its face, rect, and each corner with its Java UV.
    type FixtureFace = (usize, [f32; 3], [f32; 3], Vec<([f32; 3], [f32; 2])>);
    type ModelFixture = std::collections::HashMap<String, std::collections::HashMap<String, Vec<FixtureFace>>>;

    /// v1.0 second gap round R6: a baked fixture face: its game direction,
    /// texture variable, whether its element turns it, and each vertex
    /// (blocks) with its UV (texture units), in Java's order.
    type BakedFace = (usize, String, bool, Vec<([f32; 3], [f32; 2])>);
    type BakedFixture = std::collections::HashMap<String, std::collections::HashMap<String, Vec<BakedFace>>>;

    fn baked_fixture() -> BakedFixture {
        serde_json::from_str(include_str!("../tests/fixtures/java/26.3/block_model_faces.json")).unwrap()
    }

    /// v1.0 second gap round R6: checks that the code-30 quads of the cell
    /// `[5, 5, 5]` in `m` are exactly Java's baked `faces` (none culled:
    /// no opaque neighbours), vertex by vertex in Java's order with Java's
    /// UVs, each turned face in the cross pass and every other in a pass of
    /// its own direction. Returns each quad's face table entry and layer.
    fn check_java_faces(m: &MeshData, faces: &[BakedFace], what: &str) -> Vec<(java_uv::JFace, u32)> {
        let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 2.0 / java_uv::J_UNIT);
        let mut seen = vec![false; faces.len()];
        let mut out = Vec::new();
        let cross = m.quads.len() - m.pass_quads(CROSS) as usize;
        for (n, &q) in m.quads.iter().enumerate() {
            if q[1] & DETAIL == 0 || q[1] >> 26 & 31 != PLANE_JAVA_FACE || (q[0] >> 18 & 7) >= 6 {
                continue;
            }
            if [q[0] & 31, q[0] >> 6 & 31, q[0] >> 12 & 31] != [5, 5, 5] {
                continue;
            }
            let id = (q[0] >> 21 & 511) | (q[1] >> 16 & 511) << 9;
            let f = *java_uv::jface(id as u16);
            assert_eq!(f.turned(), n >= cross, "{what}: face {id} in the cross pass iff turned");
            assert_eq!((q[0] >> 18 & 7) as u8, f.dir, "{what}: face {id}'s direction");
            let k = faces
                .iter()
                .enumerate()
                .position(|(k, (dir, _, turned, verts))| {
                    !seen[k]
                        && *dir == usize::from(f.dir)
                        && *turned == f.turned()
                        && verts.iter().enumerate().all(|(v, (p, t))| near(p, &f.vertex(v)) && near(t, &f.tex_uv(v)))
                })
                .unwrap_or_else(|| panic!("{what}: face {id} {:?} isn't one of Java's", f.pos));
            seen[k] = true;
            let layer = (q[1] & 255)
                | (q[0] >> 5 & 1) << 8
                | (q[0] >> 11 & 1) << 9
                | (q[0] >> 17 & 1) << 10
                | (q[0] >> 30 & 1) << 11
                | (q[1] >> 25 & 1) << 12;
            out.push((f, layer));
        }
        assert!(seen.iter().all(|&s| s), "{what}: Java faces not drawn {seen:?}");
        out
    }

    /// v1.0 second gap round R6: a lit repeater's and comparator's glow
    /// planes (the half-sixteenth elements round the lit torches) and a
    /// subtracting comparator's front glow, as Java's lit models draw them,
    /// in the lit torch's layer; a lantern's turned handle planes, standing
    /// and hanging.
    #[test]
    fn diode_glows_and_lantern_handles_are_javas_baked_faces() {
        use crate::world::redstone_blocks::{comparator as comparator_state, repeater as repeater_state};
        let fixture = baked_fixture();
        let facings = [Facing::South, Facing::North, Facing::East, Facing::West];
        for (fi, java) in facings.into_iter().enumerate() {
            // The game's facing is the output side, Java's the input.
            let ours = java.clockwise().clockwise();
            for delay in 1..=4u8 {
                let label = format!(
                    "delay={delay},facing={},locked=false,powered=true",
                    ["south", "north", "east", "west"][fi]
                );
                let b = repeater_state(ours, delay, true);
                let mesh = mesh_blocks(&[([5, 4, 5], Block::STONE), ([5, 5, 5], b)]);
                let drawn = check_java_faces(&mesh, &fixture["j_repeater_glows"][&label], &label);
                assert!(!drawn.is_empty() && drawn.iter().all(|&(_, l)| l == 1116), "{label}");
                let off = mesh_blocks(&[([5, 4, 5], Block::STONE), ([5, 5, 5], repeater_state(ours, delay, false))]);
                assert!(check_java_faces(&off, &[], &format!("{label} off")).is_empty());
            }
            for subtract in [false, true] {
                let mode = if subtract { "subtract" } else { "compare" };
                let label = format!("facing={},mode={mode},powered=true", ["south", "north", "east", "west"][fi]);
                let b = comparator_state(ours, subtract, true);
                let mesh = mesh_blocks(&[([5, 4, 5], Block::STONE), ([5, 5, 5], b)]);
                check_java_faces(&mesh, &fixture["j_comparator_glows"][&label], &label);
            }
            let label = format!("facing={},mode=subtract,powered=false", ["south", "north", "east", "west"][fi]);
            let mesh = mesh_blocks(&[([5, 4, 5], Block::STONE), ([5, 5, 5], comparator_state(ours, true, false))]);
            check_java_faces(&mesh, &fixture["j_comparator_subtract_glows"][&label], &label);
        }
        for hanging in [false, true] {
            let label = format!("hanging={hanging}");
            let b = crate::world::mount_states::lantern_block(false, hanging, false);
            let mut blocks = vec![([5, 5, 5], b)];
            blocks.push(if hanging { ([5, 6, 5], Block::STONE) } else { ([5, 4, 5], Block::STONE) });
            let drawn = check_java_faces(&mesh_blocks(&blocks), &fixture["j_lantern_handles"][&label], &label);
            assert!(drawn.iter().all(|(f, _)| f.turned()), "{label}");
        }
    }

    /// v1.0 second gap round R6: each family drawn from Java's baked
    /// faces meshes exactly its jar model's faces for a state of each kind
    /// (on glass, or farmland for plants, so no face is culled), every
    /// face's layer one of the family's, and its item model (where Java's is
    /// the block model) is the unturned row.
    #[test]
    fn java_model_families_mesh_their_baked_faces() {
        use crate::world::block::Crop;
        use crate::world::crops::{Fruit, attached, stem_block};
        use crate::world::redstone_blocks::{observer, piston, piston_head};
        use crate::world::utilities::{Campfire, campfire};
        let fixture = baked_fixture();
        let glass = Block::GLASS;
        let farmland = Block::FARMLAND;
        let cases: Vec<(Block, Block, &str, String)> = vec![
            (Block::ANVIL, glass, "j_anvils", "facing=south".into()),
            (Block(Block::DAMAGED_ANVIL.0 + 1), glass, "j_anvils", "facing=east".into()),
            (
                crate::world::mount_states::grindstone_block(
                    crate::world::mount_states::AttachFace::Floor,
                    Facing::North,
                ),
                glass,
                "j_grindstones",
                "face=floor,facing=north".into(),
            ),
            (
                crate::world::mount_states::grindstone_block(
                    crate::world::mount_states::AttachFace::Wall,
                    Facing::East,
                ),
                Block::AIR,
                "j_grindstones",
                "face=wall,facing=east".into(),
            ),
            (
                crate::world::workstations::lectern_state(Facing::West, false, false),
                glass,
                "j_lecterns",
                "facing=west,has_book=false,powered=false".into(),
            ),
            (Block::STONECUTTER.with_facing(Facing::North), glass, "j_stonecutters", "facing=north".into()),
            (Block::BELL.with_facing(Facing::East), glass, "j_bells", "attachment=floor,facing=east".into()),
            (Block::CHAIN, Block::AIR, "j_chains", "axis=y,waterlogged=false".into()),
            (
                campfire(Campfire { soul: false, lit: true, signal: false, wet: false, facing: Facing::South }),
                glass,
                "j_campfires",
                "facing=south,lit=true,signal_fire=false".into(),
            ),
            (
                campfire(Campfire { soul: true, lit: false, signal: false, wet: false, facing: Facing::West }),
                glass,
                "j_campfires",
                "facing=west,lit=false,signal_fire=false".into(),
            ),
            (Block::BREWING_STAND, glass, "j_brewing_stands", "bottles=000".into()),
            (stem_block(Fruit::Pumpkin, 3), farmland, "j_stems", "age=3".into()),
            (attached(Fruit::Melon, Facing::North), farmland, "j_attached_stems", "facing=north".into()),
            (Block::crop(Crop::Carrot, 2), farmland, "j_crops", "age=0".into()),
            (crate::world::utilities::FLOWER_POT, glass, "j_flower_pots", "".into()),
            (crate::world::utilities::potted(Block::POPPY).unwrap(), glass, "j_potted_crosses", "".into()),
            (piston(1, false, false), Block::AIR, "j_pistons", "extended=false,facing=north".into()),
            (piston(4, true, true), Block::AIR, "j_pistons", "extended=true,facing=up".into()),
            (piston_head(2, false), Block::AIR, "j_piston_heads", "facing=east,short=false,type=normal".into()),
            (observer(5, false), Block::AIR, "j_observers", "facing=down,powered=false".into()),
        ];
        let mut cases = cases;
        for n in 1..=4u8 {
            cases.push((
                crate::world::colour_blocks::candle::candle(3, n, n == 2, false),
                glass,
                "j_candles",
                format!("candles={n},lit=false,waterlogged=false"),
            ));
        }
        cases.push((crate::world::colour_blocks::candle::cake(0, true), glass, "j_candle_cakes", "lit=false".into()));
        // v1.0 second gap round R6b: anvils' four facings, brewing stands'
        // bottles, and UX-01's explicit-UV families.
        let names = ["south", "north", "east", "west"];
        for wear in 0..3u8 {
            for (fi, facing) in [Facing::South, Facing::North, Facing::East, Facing::West].into_iter().enumerate() {
                let b = crate::world::model_states::anvil_block(wear, facing);
                cases.push((b, glass, "j_anvils", format!("facing={}", names[fi])));
            }
        }
        for bits in 0..8u8 {
            let b = crate::world::model_states::brewing_stand(bits);
            cases.push((b, glass, "j_brewing_stands", format!("bottles={bits:03b}")));
        }
        let name = |f: Facing| ["south", "north", "east", "west"][java_uv::facing_index(f)];
        for id in [141, 146] {
            let b = Block(id);
            let Some(crate::world::block::Shaped::Gate { facing, open }) = b.shaped() else { panic!("{id} a gate") };
            let label = format!("facing={},in_wall=false,open={open}", name(facing.opposite()));
            cases.push((b, Block::AIR, "j_fence_gates", label));
        }
        for (mount, on) in [(0u8, false), (2, true), (5, false), (7, false), (10, true)] {
            use crate::world::mount_states::{AttachFace, mount_attach};
            let (face, facing) = mount_attach(mount);
            let face = match face {
                AttachFace::Floor => "floor",
                AttachFace::Wall => "wall",
                AttachFace::Ceiling => "ceiling",
            };
            let label = format!("face={face},facing={},powered={on}", name(facing));
            cases.push((
                crate::world::redstone_blocks::button(mount, on, true),
                Block::AIR,
                "j_buttons",
                label.clone(),
            ));
            cases.push((crate::world::redstone_blocks::lever(mount, on), Block::AIR, "j_levers", label));
        }
        // v1.2 Track 6 (BLD-01c): copper and redstone wall torches, tilted.
        for facing in [Facing::South, Facing::North, Facing::East, Facing::West] {
            let copper = (0..crate::world::block::STATE_CAPACITY as u16)
                .map(Block)
                .find(|&b| crate::world::copper::wall_torch_facing(b) == Some(facing))
                .expect("a copper wall torch");
            cases.push((copper, Block::AIR, "j_wall_torches", format!("facing={}", name(facing))));
            for lit in [false, true] {
                let mount = Facing::ALL.iter().position(|&f| f == facing).unwrap() as u8 + 1;
                let b = crate::world::redstone_blocks::torch(mount, lit);
                cases.push((b, Block::AIR, "j_redstone_wall_torches", format!("facing={},lit={lit}", name(facing))));
            }
        }
        for (b, below, family, label) in cases {
            let mut blocks = vec![([5, 5, 5], b)];
            if below != Block::AIR {
                blocks.insert(0, ([5, 4, 5], below));
            }
            let what = format!("{} {label}", b.name());
            let (mesh, placed) = mesh_placed(&blocks);
            assert_eq!(placed.last(), Some(&b), "{what}: placed as asked");
            let drawn = check_java_faces(&mesh, &fixture[family][&label], &what);
            assert!(!drawn.is_empty(), "{what}");
            assert!(drawn.iter().all(|&(_, l)| l != 0 || family == "j_bells"), "{what}: a layer for every face");
        }
    }

    /// v1.0 second gap round R6b: UX-01's explicit-UV families mesh their
    /// jar models' faces, each standing where it survives (a hook or vine
    /// on glass, dripleaves on dirt, a hanging propagule under leaves: none
    /// of them opaque where a face would be culled).
    #[test]
    fn ux01_families_mesh_their_baked_faces() {
        use crate::world::overworld_blocks as ob;
        use crate::world::utilities::{Tilt, big_dripleaf};
        let fixture = baked_fixture();
        let more: [(Block, &str, &str); 24] = [
            (crate::world::scaffolding::state(0, false, false), "j_scaffolding", "bottom=false"),
            (crate::world::scaffolding::state(3, true, false), "j_scaffolding", "bottom=true"),
            (Block(202), "j_end_portal_frames", "eye=false,facing=east"),
            (Block(205), "j_end_portal_frames", "eye=true,facing=north"),
            (crate::world::redstone_blocks::daylight(0, true), "j_daylight_detectors", "inverted=true"),
            (crate::world::redstone_blocks::daylight(3, false), "j_daylight_detectors", "inverted=false"),
            (Block::DRAGON_EGG, "j_dragon_eggs", ""),
            (crate::world::heavy_core::HEAVY_CORE, "j_heavy_cores", ""),
            (crate::world::composter::state(5), "j_composters", "level=5"),
            (crate::world::composter::state(8), "j_composters", "level=8"),
            (
                crate::world::gadgets::hook(Facing::West, true, false),
                "j_tripwire_hooks",
                "attached=true,facing=west,powered=false",
            ),
            (
                crate::world::gadgets::tripwire(false, true, false),
                "j_tripwires",
                "attached=true,east=false,north=false,south=false,west=false",
            ),
            (big_dripleaf(Facing::East, Tilt::Partial, false), "j_big_dripleaves", "facing=east,tilt=partial"),
            (ob::BIG_DRIPLEAF_STEM, "j_dripleaf_stems", "facing=north"),
            (ob::SMALL_DRIPLEAF, "j_small_dripleaves", "facing=north,half=lower"),
            (ob::SMALL_DRIPLEAF_TOP, "j_small_dripleaves", "facing=north,half=upper"),
            (ob::MANGROVE_PROPAGULE, "j_propagules", "age=0,hanging=false"),
            (ob::hanging_propagule(3), "j_propagules", "age=3,hanging=true"),
            (crate::world::sniffer_egg::EGG, "j_sniffer_eggs", "hatch=0"),
            (ob::vine(Facing::East), "j_vines", "north=false,east=true,south=false,west=false,up=false"),
            (ob::vine(Facing::North), "j_vines", "north=true,east=false,south=false,west=false,up=false"),
            (
                crate::world::crafter::encode(crate::world::crafter::State {
                    orientation: 2,
                    triggered: true,
                    crafting: false,
                }),
                "j_crafters",
                "crafting=false,orientation=down_south,triggered=true",
            ),
            (crate::world::trial::VAULT, "j_vaults", "facing=south,ominous=false,vault_state=inactive"),
            (
                Block(crate::world::trial::VAULT_FIRST + 16 + 3 * 4 + 2),
                "j_vaults",
                "facing=east,ominous=true,vault_state=ejecting",
            ),
        ];
        for (b, family, label) in more {
            let hook = crate::world::gadgets::hook_state(b).is_some();
            let support: Option<([usize; 3], Block)> = if hook || b == ob::vine(Facing::East) {
                Some(([6, 5, 5], Block::GLASS))
            } else if b == ob::vine(Facing::North) {
                Some(([5, 5, 4], Block::GLASS))
            } else if b == ob::SMALL_DRIPLEAF_TOP {
                Some(([5, 4, 5], ob::SMALL_DRIPLEAF))
            } else if ob::propagule_age(b).is_some() {
                Some(([5, 6, 5], ob::MANGROVE_LEAVES))
            } else if crate::world::utilities::dripleaf_of(b).is_some()
                || [ob::BIG_DRIPLEAF_STEM, ob::SMALL_DRIPLEAF, ob::MANGROVE_PROPAGULE].contains(&b)
            {
                Some(([5, 4, 5], Block::DIRT))
            } else {
                None
            };
            // The support first, so the block survives its own placement.
            let mut blocks: Vec<([usize; 3], Block)> = support.into_iter().collect();
            blocks.push(([5, 5, 5], b));
            let what = format!("{} {label}", b.name());
            let (mesh, placed) = mesh_placed(&blocks);
            assert_eq!(placed.last(), Some(&b), "{what}: placed as asked");
            let drawn = check_java_faces(&mesh, &fixture[family][label], &what);
            assert!(!drawn.is_empty() && drawn.iter().all(|&(_, l)| l != 0), "{what}");
        }
        // v1.0 second gap round R6c: stems and small dripleaves of every
        // facing, dry and holding water, draw their facing's rows.
        use crate::world::model_states::{dripleaf_stem, small_dripleaf};
        for facing in Facing::ALL {
            let name = match facing {
                Facing::North => "north",
                Facing::East => "east",
                Facing::South => "south",
                Facing::West => "west",
            };
            for wet in [false, true] {
                let lower = small_dripleaf(facing, false, wet);
                for (b, support, family, label) in [
                    (dripleaf_stem(facing, wet), Block::DIRT, "j_dripleaf_stems", format!("facing={name}")),
                    (lower, Block::DIRT, "j_small_dripleaves", format!("facing={name},half=lower")),
                    (
                        small_dripleaf(facing, true, wet),
                        lower,
                        "j_small_dripleaves",
                        format!("facing={name},half=upper"),
                    ),
                ] {
                    let what = format!("{} {label} wet={wet}", b.name());
                    let (mesh, placed) = mesh_placed(&[([5, 4, 5], support), ([5, 5, 5], b)]);
                    assert_eq!(placed.last(), Some(&b), "{what}: placed as asked");
                    let drawn = check_java_faces(&mesh, &fixture[family][&label], &what);
                    assert!(!drawn.is_empty() && drawn.iter().all(|&(_, l)| l != 0), "{what}");
                }
            }
        }
        // v1.2 Track 8: vines on several faces draw Java's multipart with
        // those faces (each against glass, so it keeps them).
        use crate::world::vines::{UP, bit, vine};
        for (mask, label) in [
            (bit(Facing::North) | bit(Facing::East), "north=true,east=true,south=false,west=false,up=false"),
            (bit(Facing::South) | UP, "north=false,east=false,south=true,west=false,up=true"),
            (
                bit(Facing::North) | bit(Facing::East) | bit(Facing::South) | bit(Facing::West) | UP,
                "north=true,east=true,south=true,west=true,up=true",
            ),
        ] {
            let b = vine(mask).unwrap();
            let mut blocks: Vec<([usize; 3], Block)> = Vec::new();
            for f in Facing::ALL {
                if mask & bit(f) != 0 {
                    let o = f.offset();
                    blocks.push(([(5 + o.x) as usize, 5, (5 + o.z) as usize], Block::GLASS));
                }
            }
            if mask & UP != 0 {
                blocks.push(([5, 6, 5], Block::GLASS));
            }
            blocks.push(([5, 5, 5], b));
            let what = format!("vine {label}");
            let (mesh, placed) = mesh_placed(&blocks);
            assert_eq!(placed.last(), Some(&b), "{what}: placed as asked");
            let drawn = check_java_faces(&mesh, &fixture["j_vine_states"][label], &what);
            assert!(!drawn.is_empty(), "{what}");
        }
    }

    /// v1.0 second gap round R6b: a rail's underside takes Java's UVs (the
    /// models' `down` face `uv [0, 16, 16, 0]`: the planar UVs mirrored in
    /// v), its top the planar default, flat, sloped and curved alike.
    #[test]
    fn rail_undersides_mirror_v_as_javas_models() {
        for b in [Block::rail(crate::world::block::RailShape::ALL[0]), Block(506), Block(503)] {
            // R15c: placement runs Java's `onPlace`, so the rail needs a
            // block to stand on and, sloped, one to climb onto
            // (`BaseRailBlock.shouldBeRemoved`).
            let stone = |p: [usize; 3]| (p, Block::STONE);
            let support = [stone([5, 4, 5]), stone([4, 5, 5]), stone([6, 5, 5]), stone([5, 5, 4]), stone([5, 5, 6])];
            let (m, placed) = mesh_placed(&[&support[..], &[([5, 5, 5], b)]].concat());
            assert_eq!(placed.last(), Some(&b), "{b:?} stays as placed");
            let rails: Vec<_> = m.quads.iter().filter(|q| q[1] & DETAIL != 0 && (q[0] >> 18 & 7) >= 2).collect();
            assert!(rails.iter().any(|q| q[0] >> 18 & 7 == 3) && rails.iter().any(|q| q[0] >> 18 & 7 == 2), "{b:?}");
            for q in rails {
                let down = q[0] >> 18 & 7 == 3;
                assert_eq!(q[1] >> 20 & 1 == 1, down, "{b:?} face {}", q[0] >> 18 & 7);
                assert_eq!(q[1] >> 16 & 15, 0, "{b:?}: the bounds stay the cell's");
            }
        }
    }

    /// v1.0 second gap round R6b: sea pickles (dead out of water) and turtle
    /// eggs draw the jar's model of their count, stage and water, turned
    /// as Java's random variant for the cell; tripwire joins the string or
    /// hook beside it.
    #[test]
    fn pickles_eggs_and_string_are_javas_baked_models() {
        use crate::world::overworld_blocks as ob;
        let fixture = baked_fixture();
        // `mesh_placed` puts [5, 5, 5] at world (5, 69, 5).
        let turn = super::variants::pick(5, 69, 5, 4);
        for n in 1..=4u8 {
            for wet in [false, true] {
                let b = ob::sea_pickles(n).with_water(wet);
                let label = format!("pickles={n},waterlogged={wet} #{turn}");
                check_java_faces(&mesh_blocks(&[([5, 5, 5], b)]), &fixture["j_sea_pickles"][&label], &label);
            }
            for stage in 0..3u8 {
                let b = ob::turtle_eggs_stage(n, stage);
                let label = format!("eggs={n},hatch={stage} #{turn}");
                let drawn =
                    check_java_faces(&mesh_blocks(&[([5, 5, 5], b)]), &fixture["j_turtle_eggs"][&label], &label);
                let layer = u32::from(crate::content::model_art::TURTLE_EGG) + u32::from(stage);
                assert!(drawn.iter().all(|&(_, l)| l == layer), "{label}");
            }
        }
        // A string between a hook to its north and more string to its east.
        let wire = crate::world::gadgets::tripwire(false, true, false);
        let hook = crate::world::gadgets::hook(Facing::South, true, false);
        let (mesh, placed) =
            mesh_placed(&[([5, 5, 3], Block::GLASS), ([5, 5, 4], hook), ([5, 5, 5], wire), ([6, 5, 5], wire)]);
        // Placing may change the string's `attached` (the hook's own update).
        let (_, attached, _) = crate::world::gadgets::wire_state(placed[2]).unwrap();
        let label = format!("attached={attached},east=true,north=true,south=false,west=false");
        check_java_faces(&mesh, &fixture["j_tripwires"][&label], &label);
    }

    /// v1.1 Track 7 (FOO-04b): Java 26.3 has one `tripwire` texture, and its
    /// detached string models (`tripwire_n` and the rest) sample rows 4-6
    /// of it while the attached ones (`tripwire_attached_*`) sample rows
    /// 6-8; every string state draws its own rows, and the texture's two
    /// strings differ (R6b's art: loose, then taut).
    #[test]
    fn tripwire_strings_sample_their_attached_or_detached_rows() {
        for attached in [false, true] {
            let rows = if attached { 6.0..=8.0 } else { 4.0..=6.0 };
            for bits in 0..16 {
                let row = super::java_uv::J_TRIPWIRES[usize::from(attached) * 16 + bits];
                assert!(!row.is_empty());
                for &id in row {
                    let face = super::java_uv::jface(id);
                    for k in 0..4 {
                        let v = face.tex_uv(k)[1] * 16.0;
                        assert!(rows.contains(&v), "attached={attached} bits {bits}: v {v}");
                    }
                }
            }
        }
        let tex = crate::content::model_art::TRIPWIRE;
        let row = |y: usize| (0..16).map(|x| crate::content::model_art::pixel(tex, x, y)).collect::<Vec<_>>();
        for y in [4, 5, 6, 7] {
            assert!(row(y).iter().all(|p| p[3] == 255), "row {y} is drawn");
        }
        assert_ne!((row(4), row(5)), (row(6), row(7)), "the loose and taut strings differ");
    }

    /// v1.0 second gap round R6: the item models that are Java's unturned
    /// block models take the baked faces: the anvil's, grindstone's,
    /// lectern's, stonecutter's, lightning rod's, piston's and observer's.
    #[test]
    fn java_item_models_are_the_unturned_rows() {
        let fixture = baked_fixture();
        for (b, family, label) in [
            (Block::ANVIL, "j_anvils", "facing=south"),
            (Block::GRINDSTONE, "j_grindstones", "face=floor,facing=north"),
            (Block::LECTERN, "j_lecterns", "facing=north,has_book=false,powered=false"),
            (Block::STONECUTTER, "j_stonecutters", "facing=north"),
            (crate::world::redstone_blocks::observer(0, false), "j_observers", "facing=north,powered=false"),
        ] {
            let faces = java_item_faces(b).unwrap_or_else(|| panic!("{} has a baked item model", b.name()));
            let java = &fixture[family][label];
            assert_eq!(faces.len(), java.len(), "{}", b.name());
            for (f, (_, _, _, verts)) in faces.iter().zip(java) {
                for (c, (p, _)) in f.corners.iter().zip(verts) {
                    assert!((0..3).all(|a| (c[a] - p[a]).abs() < 1e-3), "{}: {c:?} vs {p:?}", b.name());
                }
            }
        }
        assert!(java_item_faces(Block::STONE).is_none());
    }

    fn model_fixture() -> ModelFixture {
        serde_json::from_str(include_str!("../tests/fixtures/java/26.3/block_model_uvs.json")).unwrap()
    }

    /// v1.0 gap track 6f: checks that every quad of the cell `[5, 5, 5]` in
    /// `m` is a model face (plane code 29) matching a face of Java's model
    /// `faces`, corner by corner with the jar's UVs, and that every one of
    /// Java's faces is drawn (none culled: no opaque neighbours). Returns
    /// each quad's face, lower corner and layer.
    fn check_model_faces(m: &MeshData, faces: &[FixtureFace], what: &str) -> Vec<(usize, [f32; 3], u16)> {
        let near_uv = |a: [f32; 2], b: [f32; 2]| {
            let d = |x: f32, y: f32| ((x - y).rem_euclid(16.0)).min((y - x).rem_euclid(16.0));
            d(a[0], b[0]) < 1e-3 && d(a[1], b[1]) < 1e-3
        };
        // Positions in sixteenths; a plane drawn on the edge for Java's
        // 0.001 facing out is within 0.01.
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 0.01);
        let mut seen = vec![false; faces.len()];
        let mut out = Vec::new();
        // v1.0 second gap round R6: baked faces (code 30) have their own
        // check ([`check_java_faces`]).
        for &q in m.quads.iter().filter(|q| q[1] & DETAIL != 0 && q[1] >> 26 & 31 != PLANE_JAVA_FACE) {
            if [q[0] & 31, q[0] >> 6 & 31, q[0] >> 12 & 31] != [5, 5, 5] {
                continue;
            }
            assert_eq!(q[1] >> 26 & 31, PLANE_MODEL, "{what}: a model face");
            let face = (q[0] >> 18 & 7) as usize;
            let corners: Vec<[f32; 3]> = (0..4).map(|c| detail_position(q, c).map(|x| x * 16.0)).collect();
            // Java's faces with these corners (the models repeat some).
            let mut matched = false;
            for (k, (_, _, _, verts)) in faces.iter().enumerate().filter(|(_, f)| f.0 == face) {
                let javas: Option<Vec<[f32; 2]>> =
                    corners.iter().map(|p| verts.iter().find(|(vp, _)| near(*vp, *p)).map(|(_, t)| *t)).collect();
                let Some(javas) = javas else { continue };
                for (c, java) in javas.iter().enumerate() {
                    let ours = detail_uv(q, c as u32);
                    assert!(near_uv(ours, *java), "{what} face {face} corner {c}: {ours:?} vs {java:?}");
                }
                seen[k] = true;
                matched = true;
            }
            assert!(matched, "{what}: face {face} {:?}-{:?} isn't Java's", corners[0], corners[2]);
            out.push((face, corners[0], quad_layer(q)));
        }
        assert!(seen.iter().all(|&s| s), "{what}: Java faces not drawn {seen:?}");
        assert!(out.len() <= faces.len(), "{what}: {} quads", out.len());
        out
    }

    /// v1.0 gap track 6f: end rods are Java's `end_rod` model in each of
    /// the six facings, every face with the jar's UVs on the rod's one
    /// texture and lit flat (Java draws a light-emitting block without
    /// ambient occlusion); the item takes the same UVs (facing up).
    #[test]
    fn end_rods_are_javas_model_layout() {
        use crate::world::end_blocks::{Dir, end_rod};
        let fixture = model_fixture();
        for dir in Dir::ALL {
            let name = ["down", "up", "north", "south", "west", "east"][dir as usize];
            let faces = &fixture["end_rods"][&format!("facing={name}")];
            let drawn =
                check_model_faces(&mesh_blocks(&[([5, 5, 5], end_rod(dir))]), faces, &format!("end rod {name}"));
            assert_eq!(drawn.len(), 11, "end rod {name}");
            assert!(drawn.iter().all(|d| d.2 == crate::world::end_blocks::ROD_LAYER), "end rod {name}");
        }
        // The item: the facing-up model's faces, corner by corner.
        let item = crate::world::end_blocks::END_ROD.item_facing();
        let faces = &fixture["end_rods"]["facing=up"];
        let mut matched = 0;
        for bx in shape::item_boxes(item).as_slice() {
            for face in 0..6 {
                let (d, positive) = (face / 2, face % 2 == 0);
                let (u, v) = ((d + 1) % 3, (d + 2) % 3);
                let corner = |a: bool, bb: bool| {
                    let mut p = [0u8; 3];
                    p[d] = if positive { bx.max[d] } else { bx.min[d] };
                    p[u] = if a { bx.max[u] } else { bx.min[u] };
                    p[v] = if bb { bx.max[v] } else { bx.min[v] };
                    p.map(f32::from)
                };
                let c = [corner(false, false), corner(true, false), corner(true, true), corner(false, true)];
                let Some((_, _, _, verts)) =
                    faces.iter().find(|f| f.0 == face && c.iter().all(|p| f.3.iter().any(|(vp, _)| vp == p)))
                else {
                    continue;
                };
                let uv = item_face_uvs(item, face, bx.min, bx.max, c.map(|p| face_uv(face, p.map(|x| x / 16.0))));
                for (p, t) in c.iter().zip(uv) {
                    let (_, java) = verts.iter().find(|(vp, _)| vp == p).unwrap();
                    let ours = t.map(|x| x * 16.0);
                    let d = |x: f32, y: f32| ((x - y).rem_euclid(16.0)).min((y - x).rem_euclid(16.0));
                    assert!(
                        d(ours[0], java[0]) < 1e-3 && d(ours[1], java[1]) < 1e-3,
                        "item face {face}: {ours:?} vs {java:?}"
                    );
                }
                matched += 1;
            }
        }
        assert_eq!(matched, 11, "every face of the item but the rod's underside is Java's");
    }

    /// v1.0 final F10: repeaters (every delay, facing and power, and
    /// locked by a powered repeater beside it), comparators (every facing,
    /// mode and power) and cocoa (every age and facing) are Java's models,
    /// every face with the jar's UVs and the layers the model's texture
    /// variables name.
    #[test]
    fn diodes_and_cocoa_are_javas_model_layout() {
        use crate::world::redstone_blocks::{Component, component};
        let fixture = model_fixture();
        let java_name = |f: Facing| match f {
            Facing::North => "north",
            Facing::South => "south",
            Facing::East => "east",
            Facing::West => "west",
        };
        let (mut repeaters, mut comparators) = (0, 0);
        for id in 1162..=1209u16 {
            let b = Block(id);
            match component(b) {
                Some(Component::Repeater { facing, delay, on }) => {
                    let java = java_name(facing.clockwise().clockwise());
                    for locked in [false, true] {
                        let label = format!("delay={delay},facing={java},locked={locked},powered={on}");
                        let mut blocks = vec![([5, 5, 5], b)];
                        let mut faces = fixture["repeaters"][&label].clone();
                        if locked {
                            // Both on stone (a placed diode needs it), so the
                            // plate's underside is culled.
                            faces.retain(|f| !(f.0 == 3 && f.1[1] == 0.0));
                            // A powered repeater to the side, its output
                            // pointing into this one.
                            let side = facing.clockwise();
                            let o = side.offset();
                            let at = [(5 + o.x) as usize, 5, (5 + o.z) as usize];
                            let into = side.clockwise().clockwise();
                            let id = (1162..=1193u16)
                                .find(|&i| {
                                    matches!(component(Block(i)), Some(Component::Repeater { facing, delay: 1, on: true }) if facing == into)
                                })
                                .unwrap();
                            blocks.push((at, Block(id)));
                            blocks.insert(0, ([5, 4, 5], Block::STONE));
                            blocks.insert(0, ([at[0], 4, at[2]], Block::STONE));
                        }
                        let drawn = check_model_faces(&mesh_blocks(&blocks), &faces, &label);
                        let torch = if on { 1116 } else { 1117 };
                        let top = if on {
                            crate::content::item_models::REPEATER_TOP_ON
                        } else {
                            crate::content::item_models::REPEATER_TOP
                        };
                        // The plate's top, its smooth stone sides and
                        // underside, the torches and (locked) the bedrock bar.
                        let allowed = [tex::SMOOTH_STONE, top, torch, if locked { tex::BEDROCK } else { torch }];
                        assert!(drawn.iter().all(|d| allowed.contains(&d.2)), "{label}: {drawn:?}");
                        assert!(drawn.iter().any(|d| d.0 == 2 && d.2 == top), "{label}: the top");
                        assert_eq!(locked, drawn.iter().any(|d| d.2 == tex::BEDROCK), "{label}: the lock");
                        repeaters += 1;
                    }
                }
                Some(Component::Comparator { facing, subtract, on }) => {
                    let java = java_name(facing.clockwise().clockwise());
                    let mode = if subtract { "subtract" } else { "compare" };
                    let label = format!("facing={java},mode={mode},powered={on}");
                    check_model_faces(&mesh_blocks(&[([5, 5, 5], b)]), &fixture["comparators"][&label], &label);
                    comparators += 1;
                }
                _ => {}
            }
        }
        assert_eq!((repeaters, comparators), (64, 16));
        for log in Facing::ALL {
            for age in 0..3 {
                let b = crate::world::overworld_blocks::cocoa(age, log);
                let label = format!("age={age},facing={}", java_name(log));
                let drawn = check_model_faces(&mesh_blocks(&[([5, 5, 5], b)]), &fixture["cocoa"][&label], &label);
                assert_eq!(drawn.len(), 8, "{label}");
                assert!(drawn.iter().all(|d| d.2 == b.info().tex[0]), "{label}");
            }
        }
    }

    /// v1.0 final F10: a cauldron's body is Java's `cauldron` model (its
    /// L-shaped legs and inside faces), lit flat as its `ambientocclusion:
    /// false`; a filled cauldron adds only its contents' top. v1.0 second
    /// gap round R6: drawn from the baked faces, the inside faces on Java's
    /// `cauldron_inner` (original art).
    #[test]
    fn cauldrons_are_javas_model_layout() {
        use crate::world::utilities::{Contents, cauldron, t as u};
        let fixture = baked_fixture();
        let faces = &fixture["j_cauldrons"][""];
        let drawn = check_java_faces(&mesh_blocks(&[([5, 5, 5], cauldron(Contents::Empty))]), faces, "cauldron");
        assert_eq!(drawn.len(), faces.len());
        let layers = [u::CAULDRON_SIDE, u::CAULDRON_TOP, u::CAULDRON_BOTTOM, crate::content::model_art::CAULDRON_INNER]
            .map(u32::from);
        assert!(drawn.iter().all(|d| layers.contains(&d.1)), "{drawn:?}");
        for (f, l) in &drawn {
            let inside = faces.iter().any(|(dir, tex, _, verts)| {
                tex == "inside"
                    && *dir == usize::from(f.dir)
                    && verts.iter().enumerate().all(|(k, (p, _))| (0..3).all(|a| (p[a] - f.vertex(k)[a]).abs() < 1e-3))
            });
            assert_eq!(inside, *l == u32::from(crate::content::model_art::CAULDRON_INNER), "{f:?}");
        }
        for contents in [Contents::Water(1), Contents::Water(3), Contents::Lava, Contents::PowderSnow(2)] {
            let m = mesh_blocks(&[([5, 5, 5], cauldron(contents))]);
            let at_cell = |q: &&[u32; 4]| [q[0] & 31, q[0] >> 6 & 31, q[0] >> 12 & 31] == [5, 5, 5];
            let others: Vec<_> = m
                .quads
                .iter()
                .filter(at_cell)
                .filter(|q| q[1] & DETAIL == 0 || q[1] >> 26 & 31 != PLANE_JAVA_FACE)
                .collect();
            assert_eq!(others.len(), 1, "{contents:?}: the contents' top only");
            assert_eq!(others[0][0] >> 18 & 7, 2, "{contents:?}: a top face");
            let model =
                m.quads.iter().filter(at_cell).filter(|q| q[1] & DETAIL != 0 && q[1] >> 26 & 31 == PLANE_JAVA_FACE);
            assert_eq!(model.count(), faces.len(), "{contents:?}");
        }
    }

    /// v1.0 gap track 6f: lanterns (iron, soul and every copper state,
    /// standing and hanging) are Java's `template_lantern` and
    /// `template_hanging_lantern` without the handle's turned planes, on
    /// their own layer, lit flat as Java draws a light-emitting block.
    #[test]
    fn lanterns_are_javas_model_layout() {
        let fixture = model_fixture();
        let mut checked = 0;
        for id in 0..crate::world::block::STATE_CAPACITY as u16 {
            let b = Block(id);
            if b.canonical() != b || !b.name().contains("lantern") || b.is_waterlogged() {
                continue;
            }
            let Some(hanging) = java_uv::lantern_hanging(b) else { continue };
            let faces = &fixture["lanterns"][&format!("hanging={hanging}")];
            let what = format!("{} hanging={hanging}", b.name());
            let drawn = check_model_faces(&mesh_blocks(&[([5, 5, 5], b)]), faces, &what);
            assert_eq!(drawn.len(), if hanging { 12 } else { 11 }, "{what}");
            assert!(drawn.iter().all(|d| u32::from(d.2) == u32::from(b.info().tex[0])), "{what}");
            checked += 1;
        }
        // Iron and soul lanterns and four copper stages, waxed or not, each
        // standing and hanging.
        assert!(checked >= 2 * (2 + 8), "{checked} lanterns");
    }

    /// v1.0 gap track 6f: iron and copper bars are Java's `template_bars_*`
    /// layout: for each of the 16 sets of connections, every quad of the
    /// cell is a face of the jar's multipart model (planes at 0.001 and
    /// 15.999 included), every face of the model is drawn, and each corner
    /// takes the jar's UV.
    #[test]
    fn bars_are_javas_model_layout() {
        let fixture = model_fixture();
        let copper = (0..crate::world::block::STATE_CAPACITY as u16)
            .map(Block)
            .find(|b| b.name() == "copper bars")
            .expect("copper bars");
        for bits in 0..16usize {
            let label: String =
                ["n", "e", "s", "w"].iter().enumerate().filter(|(i, _)| bits >> i & 1 == 1).map(|(_, s)| *s).collect();
            let faces = &fixture["bars"][if label.is_empty() { "-" } else { &label }];
            for bars in [Block::IRON_BARS, copper] {
                let mut blocks = vec![([5, 5, 5], bars)];
                for (i, at) in [[5, 5, 4], [6, 5, 5], [5, 5, 6], [4, 5, 5]].into_iter().enumerate() {
                    if bits >> i & 1 == 1 {
                        blocks.push((at, Block::GLASS));
                    }
                }
                let drawn = check_model_faces(&mesh_blocks(&blocks), faces, &format!("{} {label}", bars.name()));
                let layer = bars.info().tex[0];
                assert!(drawn.iter().all(|d| d.2 == layer), "{} {label}: the bars texture", bars.name());
            }
        }
    }

    /// v1.14: what a minecart shows of them is Java's model too: every face
    /// where the jar has it, with its UVs, a hopper's rim and inside in their
    /// own textures.
    #[test]
    fn layouts_shown_by_entities_are_javas() {
        use crate::content::item_models::{HOPPER_INSIDE, HOPPER_TOP};
        let fixture = model_fixture();
        let rods = [("up", crate::world::end_blocks::END_ROD)];
        let hoppers = [("down", crate::world::redstone_blocks::HOPPER)];
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 0.02);
        let off = |x: f32, y: f32| ((x - y).rem_euclid(16.0)).min((y - x).rem_euclid(16.0));
        for (group, cases) in [("hoppers", hoppers), ("end_rods", rods)] {
            for (facing, b) in cases {
                let java = &fixture[group][&format!("facing={facing}")];
                let ours = java_layout_faces(b).unwrap();
                assert_eq!(ours.len(), java.len(), "{group} {facing}");
                for f in &ours {
                    let corners = f.corners.map(|c| c.map(|x| x * 16.0));
                    let same = java
                        .iter()
                        .find(|j| j.0 == f.shade && corners.iter().all(|c| j.3.iter().any(|(at, _)| near(*at, *c))));
                    let (_, _, _, verts) = same.unwrap_or_else(|| panic!("{group} {facing}: {corners:?} isn't Java's"));
                    for (c, t) in corners.iter().zip(f.uv) {
                        let (_, want) = verts.iter().find(|(at, _)| near(*at, *c)).unwrap();
                        assert!(off(t[0] * 16.0, want[0]) < 1e-2 && off(t[1] * 16.0, want[1]) < 1e-2, "{t:?} {want:?}");
                    }
                }
            }
        }
        let layer_up = |y: f32| {
            let faces = java_layout_faces(crate::world::redstone_blocks::HOPPER).unwrap();
            faces.iter().find(|f| f.shade == 2 && f.corners[0][1] == y / 16.0).unwrap().layer
        };
        assert_eq!((layer_up(16.0), layer_up(11.0)), (HOPPER_TOP, HOPPER_INSIDE));
        assert!(java_layout_faces(Block::STONE).is_none());
    }

    /// v1.0 gap track 6f: hoppers are Java's `hopper` and `hopper_side`
    /// models in each facing, with the rim's top, the inside and the outside
    /// textures where the jar puts them; the rim's inner faces and the
    /// plate inside cull against an opaque block above (`cullface: up`).
    #[test]
    fn hoppers_are_javas_model_layout() {
        let fixture = model_fixture();
        let mut checked = 0;
        for id in 1389..=1398u16 {
            let b = Block(id);
            let Some(crate::world::redstone_blocks::Component::Hopper { facing, .. }) =
                crate::world::redstone_blocks::component(b)
            else {
                panic!("{id} is a hopper");
            };
            let name = match facing {
                4 => "down",
                f => ["south", "north", "east", "west"][usize::from(f)],
            };
            let faces = &fixture["hoppers"][&format!("facing={name}")];
            let drawn = check_model_faces(&mesh_blocks(&[([5, 5, 5], b)]), faces, &format!("hopper {name}"));
            // The rim's top at 16 is the top texture; the plate at 11 the inside.
            for (face, corner, layer) in &drawn {
                if *face == 2 && corner[1] == 16.0 {
                    assert_eq!(*layer, crate::content::item_models::HOPPER_TOP, "{name}");
                }
                if *face == 2 && corner[1] == 11.0 {
                    assert_eq!(*layer, crate::content::item_models::HOPPER_INSIDE, "{name}");
                }
                if *face == 3 && corner[1] == 10.0 {
                    assert_eq!(*layer, crate::content::item_models::HOPPER_INSIDE, "{name}");
                }
            }
            // A stone block above hides every face whose cullface is up.
            let covered = mesh_blocks(&[([5, 5, 5], b), ([5, 6, 5], Block::STONE)]);
            let ups = covered
                .quads
                .iter()
                .filter(|q| q[1] & DETAIL != 0 && [q[0] & 31, q[0] >> 6 & 31, q[0] >> 12 & 31] == [5, 5, 5])
                .count();
            assert_eq!(drawn.len() - ups, 9, "hopper {name}: the up-culled faces");
            checked += 1;
        }
        assert_eq!(checked, 10);
    }

    /// v1.0 gap track 6d: Java's default face UVs, every face's texture
    /// unmirrored seen from outside: texture right (u) cross texture down
    /// (v) points into the block.
    #[test]
    fn face_uvs_are_javas_unmirrored_from_outside() {
        let normals = [[1., 0., 0.], [-1., 0., 0.], [0., 1., 0.], [0., -1., 0.], [0., 0., 1.], [0., 0., -1.]];
        for (face, n) in normals.iter().enumerate() {
            let at = |p: [f32; 3]| face_uv(face, p);
            let o = at([0.25, 0.25, 0.25]);
            let du = |axis: usize| {
                let mut p = [0.25f32; 3];
                p[axis] += 0.5;
                let q = at(p);
                [q[0] - o[0], q[1] - o[1]]
            };
            // The surface direction of +u and +v.
            let (mut right, mut down) = ([0f32; 3], [0f32; 3]);
            for axis in 0..3 {
                let d = du(axis);
                right[axis] = d[0] * 2.0;
                down[axis] = d[1] * 2.0;
            }
            let cross = [
                right[1] * down[2] - right[2] * down[1],
                right[2] * down[0] - right[0] * down[2],
                right[0] * down[1] - right[1] * down[0],
            ];
            assert_eq!(cross.map(|c| c.round()), n.map(|c: f32| -c), "face {face}");
        }
        // The south face is Java's (x, 1 - y); the north mirrors it.
        assert_eq!(face_uv(4, [0.25, 0.75, 1.0]), [0.25, 0.25]);
        assert_eq!(face_uv(5, [0.25, 0.75, 0.0]), [0.75, 0.25]);
    }

    /// v1.0 gap Track 7: leafy bamboo draws its leaves on two crossed planes
    /// beside a bare-stalk post (Java's `bamboo_*_leaves` models), in the
    /// alpha-tested pass; bare bamboo has no planes. The potted bamboo
    /// draws its single leaf on a plane of its own layer.
    #[test]
    fn leafy_bamboo_crosses_its_leaves_beside_the_post() {
        use crate::world::overworld_blocks::{BAMBOO, BAMBOO_LARGE_LEAVES, BAMBOO_SMALL_LEAVES, t};
        let layers = |b: Block| {
            let m = mesh_blocks(&[([5, 5, 5], b)]);
            let cutout = m.quads_of(CUTOUT);
            (m.pass_quads(OPAQUE), cutout.quads.iter().map(|&q| quad_layer(q)).collect::<Vec<_>>())
        };
        for (b, leaves) in
            [(BAMBOO_SMALL_LEAVES, t::BAMBOO_SMALL_LEAVES), (BAMBOO_LARGE_LEAVES, t::BAMBOO_LARGE_LEAVES)]
        {
            let (opaque, cutout) = layers(b);
            assert_eq!(opaque, 0);
            // Both faces of both planes; the post's four sides and its ends.
            assert_eq!(cutout.iter().filter(|&&l| l == leaves).count(), 4, "{cutout:?}");
            assert_eq!(cutout.iter().filter(|&&l| l == t::BAMBOO).count(), 6, "{cutout:?}");
        }
        let (_, cutout) = layers(BAMBOO);
        assert!(!cutout.contains(&t::BAMBOO_SMALL_LEAVES) && !cutout.contains(&t::BAMBOO_LARGE_LEAVES));
        let potted = crate::world::utilities::potted(BAMBOO).expect("bamboo pots");
        let (_, cutout) = layers(potted);
        assert_eq!(cutout.iter().filter(|&&l| l == crate::world::utilities::POTTED_BAMBOO_LEAF).count(), 2);
        // The planes are drawn only: the post is still all that collides.
        let shape = crate::world::shape::collision(BAMBOO_LARGE_LEAVES, |_| Block::AIR, Block::AIR);
        assert_eq!(shape.as_slice().len(), 1);
    }

    /// v1.0 gap track 6c: a fine quad's corners in its cell (sixteenths),
    /// decoded as `chunk.wgsl` decodes them (before the offset), with its
    /// real face and whether it is a leaf plane.
    fn fine_corners(q: [u32; 4]) -> (u32, bool, [[f32; 3]; 4]) {
        const CODES: [f32; 9] = [0.0, 0.8, 6.5, 7.0, 9.0, 9.5, 15.2, 16.0, 8.0];
        assert_eq!(q[1] & DETAIL, DETAIL);
        assert!(q[0] >> 18 & 7 >= 6, "not a fine quad");
        let face = q[0] >> 21 & 7;
        let d = (face / 2) as usize;
        let (u, v) = ((d + 1) % 3, (d + 2) % 3);
        let code = |shift: u32| CODES[(q[1] >> shift & 7) as usize];
        let (lo, hi) = ([code(16), code(22)], [code(19), code(25)]);
        let corners = std::array::from_fn(|c| {
            let mut p = [0.0; 3];
            p[d] = CODES[(q[0] >> 24 & 15) as usize];
            p[u] = if c == 1 || c == 2 { hi[0] } else { lo[0] };
            p[v] = if c >= 2 { hi[1] } else { lo[1] };
            p
        });
        (face, q[0] >> 28 & 1 == 1, corners)
    }

    /// v1.0 gap track 6c: bamboo is Java's models in fine quads: the stalk
    /// 3 texels across (6.5 to 9.5) at `age=1`, 2 (7 to 9) at `age=0`, and
    /// the leaf planes through the middle from 0.8 to 15.2, both faces of
    /// each, flagged to be lit flat and shaded as a face up.
    #[test]
    fn bamboo_draws_javas_stalk_widths_and_leaf_planes() {
        use crate::world::overworld_blocks::{THIN_BAMBOO, THIN_BAMBOO_LARGE_LEAVES, bamboo};
        for (b, (lo, hi), leaves) in [
            (bamboo(1, 0), (6.5, 9.5), false),
            (THIN_BAMBOO, (7.0, 9.0), false),
            (bamboo(1, 2), (6.5, 9.5), true),
            (THIN_BAMBOO_LARGE_LEAVES, (7.0, 9.0), true),
        ] {
            let m = mesh_blocks(&[([5, 5, 5], b)]);
            let fine: Vec<_> = m.quads.iter().map(|&q| fine_corners(q)).collect();
            let stalk: Vec<_> = fine.iter().filter(|f| !f.1).collect();
            assert_eq!(stalk.len(), 6, "{}", b.name());
            for (face, _, c) in &stalk {
                let d = (face / 2) as usize;
                for p in c {
                    for axis in [0, 2] {
                        let expect: &[f32] =
                            if axis == d { if face % 2 == 0 { &[hi] } else { &[lo] } } else { &[lo, hi] };
                        assert!(expect.iter().any(|&e| (p[axis] - e).abs() < 1e-6), "{} face {face}: {p:?}", b.name());
                    }
                }
            }
            let planes: Vec<_> = fine.iter().filter(|f| f.1).collect();
            assert_eq!(planes.len(), if leaves { 4 } else { 0 }, "{}", b.name());
            for (face, _, c) in planes {
                let across = if face / 2 == 0 { 2 } else { 0 };
                let (min, max) = c.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[across]), b.max(p[across])));
                assert_eq!((min, max), (0.8, 15.2));
                assert!(c.iter().all(|p| p[2 - across] == 8.0));
            }
            if leaves {
                assert_eq!(m.pass_quads(OPAQUE), 0, "leafy bamboo is cut out");
            }
        }
    }

    /// v1.0 gap track 6c: plants Java offsets name their offset kind in their
    /// cross quads (bits 24-26); others, and crosses on their side, none.
    #[test]
    fn offset_plants_name_their_offset_kind() {
        use crate::world::offset::Kind;
        let kind = |b: Block| {
            let m = mesh_blocks(&[([5, 5, 5], b)]);
            let cross = m.quads_of(CROSS);
            assert_eq!(cross.quads.len(), 2, "{}", b.name());
            cross.quads[0][0] >> 24 & 7
        };
        assert_eq!(kind(Block::POPPY), Kind::Xz as u32);
        assert_eq!(kind(Block::TALL_GRASS), Kind::Xyz as u32);
        let tip =
            crate::world::overworld_blocks::pointed_dripstone(false, crate::world::overworld_blocks::Thickness::Tip);
        assert_eq!(kind(tip), Kind::XzSpeleothem as u32);
        assert_eq!(kind(crate::world::overworld_blocks::BAMBOO_SAPLING), Kind::Xz as u32);
        assert_eq!(kind(Block::DEAD_BUSH), 0);
    }

    #[test]
    fn slabs_block_skylight_but_stay_lit() {
        // A slab roof over a stone floor: the floor under it is darker than
        // open sky, but the slab's own top is fully lit.
        let mut blocks = Vec::new();
        for x in 4..9 {
            for z in 4..9 {
                blocks.push(([x, 4, z], Block::STONE));
                blocks.push(([x, 8, z], Block::slab_of(Block::STONE).unwrap()));
            }
        }
        let m = mesh_blocks(&blocks);
        let floor = all_corners(&m).filter(|c| c.face == 2 && c.pos == [6.0, 5.0, 6.0]).map(|c| c.sky).max().unwrap();
        assert!(floor < 15, "floor sky {floor}");
        let roof = all_corners(&m).filter(|c| c.face == 2 && c.pos[1] == 8.5).map(|c| c.sky).min().unwrap();
        assert_eq!(roof, 15);
    }

    #[test]
    fn packed_reference_block_light_matches_mesh_lighting() {
        assert!(mesh_blocks(&[([5, 5, 5], Block::STONE)]).block_light.is_none());
        let m = mesh_blocks(&[([5, 5, 5], Block::TORCH)]);
        let light = m.block_light.expect("a torch lights its chunk");
        assert_eq!(light.get(5, 5, 5), 14);
        assert_eq!(light.get(6, 5, 5), 13);
        assert_eq!(light.get(5, 8, 7), 9);
        assert_eq!(light.get(30, 30, 30), 0);
    }

    /// The baked Java faces `m` draws, each with its quad.
    fn java_faces(m: &MeshData) -> Vec<(&'static java_uv::JFace, [u32; 4])> {
        m.quads
            .iter()
            .filter(|q| q[1] & DETAIL != 0 && (q[1] >> 26 & 31) == PLANE_JAVA_FACE)
            .map(|q| (java_uv::jface(((q[0] >> 21 & 511) | (q[1] >> 16 & 511) << 9) as u16), *q))
            .collect()
    }

    /// `block/cactus.json`: a top and a bottom as wide as the block, whose
    /// rim the picture leaves clear, between four sides a pixel in, each as
    /// wide and as high as the block, all cut out and lit from its own cell.
    #[test]
    fn a_cactus_of_any_age_has_its_sides_a_pixel_in() {
        use crate::world::{cactus::BOTTOM_TEX, growth_states::cactus};
        let m = mesh_blocks(&[([5, 5, 5], Block::CACTUS)]);
        assert_eq!((m.quads.len(), m.pass_quads(CUTOUT)), (6, 6));
        let mut dirs: Vec<u8> = Vec::new();
        for (f, q) in java_faces(&m) {
            let d = usize::from(f.dir / 2);
            let plane = [15.0, 1.0, 16.0, 0.0, 15.0, 1.0][usize::from(f.dir)] / 16.0;
            let layer = [tex::CACTUS_SIDE, tex::CACTUS_SIDE, tex::CACTUS_TOP, BOTTOM_TEX][usize::from(f.dir.min(3))];
            let layer = if f.dir > 3 { tex::CACTUS_SIDE } else { layer };
            assert_eq!(quad_layer(q), layer, "face {}", f.dir);
            let at: [[f32; 3]; 4] = std::array::from_fn(|k| f.vertex(k));
            assert!(at.iter().all(|p| p[d] == plane), "face {}: {at:?}", f.dir);
            for a in (0..3).filter(|&a| a != d) {
                let (lo, hi) = at.iter().fold((9.0f32, -9.0f32), |(lo, hi), p| (lo.min(p[a]), hi.max(p[a])));
                assert_eq!((lo, hi), (0.0, 1.0), "face {}", f.dir);
            }
            // Open sky at every corner, none of them darkened.
            assert!((0..4).all(|c| q[2] >> (c * 8) & 15 == 15), "face {}: {:#x}", f.dir, q[2]);
            assert_eq!(q[1] >> 8 & 0xFF, 0xFF, "face {}", f.dir);
            dirs.push(f.dir);
        }
        dirs.sort_unstable();
        assert_eq!(dirs, [0, 1, 2, 3, 4, 5]);
        for age in 1..16 {
            assert_eq!(mesh_blocks(&[([5, 5, 5], cactus(age))]).quads, m.quads, "age {age}");
        }
        // The item in the hand and the inventory, one in an enderman's arms.
        for faces in [java_item_faces(Block::CACTUS), java_block_faces(cactus(7), false)] {
            let faces = faces.expect("the block's own model");
            let mut wide: Vec<f32> = faces.iter().filter(|f| f.shade < 2).map(|f| f.corners[0][0]).collect();
            wide.sort_by(f32::total_cmp);
            assert_eq!((faces.len(), wide), (6, vec![1.0 / 16.0, 15.0 / 16.0]));
        }
    }

    /// `Block.shouldRenderFace`: in a stack only the topmost top shows, on
    /// sand no bottom; a cactus, not filling its cell, hides nothing of what
    /// it stands on or beside.
    #[test]
    fn a_cactus_hides_no_neighbours_face_and_a_stack_has_one_top() {
        let count = |blocks: &[([usize; 3], Block)]| {
            let m = mesh_blocks(blocks);
            let faces = java_faces(&m);
            let of = |dir: u8| faces.iter().filter(|(f, _)| f.dir == dir).count();
            (of(2), of(3), faces.len(), m.quads.len() - faces.len())
        };
        let (cactus, sand) = (Block::CACTUS, Block::SAND);
        let old = crate::world::growth_states::cactus(9);
        assert_eq!(count(&[([5, 5, 5], cactus), ([5, 6, 5], old), ([5, 7, 5], cactus)]), (1, 1, 14, 0));
        assert_eq!(count(&[([5, 5, 5], sand)]), (0, 0, 0, 6));
        assert_eq!(count(&[([5, 5, 5], sand), ([5, 6, 5], cactus)]), (1, 0, 5, 6));
        assert_eq!(count(&[([5, 5, 5], sand), ([6, 5, 5], cactus)]), (1, 1, 6, 6), "and its sides are inside its cell");
        // Under a block, and a cactus beside a cactus.
        assert_eq!(count(&[([5, 5, 5], cactus), ([5, 6, 5], sand)]), (0, 1, 5, 6));
        assert_eq!(count(&[([5, 5, 5], cactus), ([6, 5, 5], old)]), (2, 2, 12, 0));
    }

    /// A resource pack's `cactus.json` of Java's own shape draws as the
    /// game's does, with a stack's inner tops and bottoms left out.
    #[test]
    fn a_packs_cactus_stacks_as_the_games_does() {
        use crate::resource_pack::models::tests::MemoryPack;
        use serde_json::json;
        let side = json!({"uv": [0, 0, 16, 16], "texture": "#side"});
        let pack = MemoryPack::default().with(
            "minecraft/models/block/cactus.json",
            json!({"parent": "block/block",
                "textures": {"particle": "block/cactus_side", "bottom": "block/cactus_bottom",
                    "top": "block/cactus_top", "side": "block/cactus_side"},
                "elements": [
                    {"from": [0, 0, 0], "to": [16, 16, 16], "faces": {
                        "down": {"texture": "#bottom", "cullface": "down"},
                        "up": {"texture": "#top", "cullface": "up"}}},
                    {"from": [0, 0, 1], "to": [16, 16, 15], "faces": {"north": side, "south": side}},
                    {"from": [1, 0, 0], "to": [15, 16, 16], "faces": {"west": side, "east": side}}]}),
        );
        let baked = Arc::new(crate::resource_pack::models::bake_all(&pack));
        let columns = (-1..=1).flat_map(|z| (-1..=1).map(move |x| glam::IVec2::new(x, z)));
        let mut world = crate::world::lighting::flat_test_world(columns, -64);
        for y in 70..73 {
            world.edit(glam::IVec3::new(4, y, 4), Block::CACTUS, false);
        }
        let mut input = world.mesh_input(glam::IVec3::new(0, 2, 0));
        let own = build(&input, &mut Region::default());
        input.pack = Some(baked.clone());
        let packed = build(&input, &mut Region::default());
        let faces = pack_faces(&packed, &baked);
        assert_eq!((faces.len(), packed.quads.len(), own.quads.len()), (14, 14, 14));
        let mut layers: Vec<u16> = faces.iter().map(|(f, _)| f.layer).collect();
        let mut owns: Vec<u16> = own.quads.iter().map(|q| quad_layer(*q)).collect();
        layers.sort_unstable();
        owns.sort_unstable();
        assert_eq!(layers, owns, "the same three pictures");
        // The rim of its top is clear, so it is cut out, never blended.
        assert_eq!(packed.pass_quads(CUTOUT) + packed.pass_quads(OPAQUE), 14);
    }

    /// `cube_all_inner_faces` and `cube_bottom_top_inner_faces`: a cage's
    /// bars are drawn again just inside them, turned inward, so its far ones
    /// show behind its mob. A block beside it hides both of that side; the
    /// cage, one beside it too, hides nothing.
    #[test]
    fn a_cages_far_bars_show_from_inside() {
        use crate::world::trial::{SPAWNER_FIRST, TRIAL_SPAWNER};
        let fixture = baked_fixture();
        let trial = "ominous=false,trial_spawner_state=inactive";
        for (b, java) in [
            (Block::SPAWNER, &fixture["j_spawners"][""]),
            (TRIAL_SPAWNER, &fixture["j_trial_spawners"][trial]),
            (Block(SPAWNER_FIRST + 8), &fixture["j_trial_spawners"][trial]),
        ] {
            let m = mesh_blocks(&[([5, 5, 5], b)]);
            assert_eq!(check_java_faces(&m, java, b.name()).len(), 12);
            assert_eq!((m.quads.len(), m.pass_quads(CUTOUT)), (12, 12));
            let t = b.info().tex;
            for (f, q) in java_faces(&m) {
                // The inner top is the outer one's picture seen from below.
                let layer = if f.dir / 2 == 1 { t[if f.pos[0][1] > 2048 { 2 } else { 3 }] } else { t[0] };
                assert_eq!(quad_layer(q), layer, "{} face {}", b.name(), f.dir);
                // The cell below is in its shade. A face is lit from the cell
                // it faces, but where the block shines from the one whose
                // block would hide it (`tesselateFlat`).
                let low = f.pos.iter().all(|p| p[1] < 2048);
                let shaded = if b.emission() > 0 { low } else { f.dir == 3 };
                let sky = if shaded { 14 } else { 15 };
                assert!((0..4).all(|c| q[2] >> (c * 8) & 15 == sky), "face {}: {:#x}", f.dir, q[2]);
            }
            let count = |others: &[([usize; 3], Block)]| {
                let m = mesh_blocks(&[others, &[([5, 5, 5], b)]].concat());
                let cage = java_faces(&m).len();
                (cage, m.quads.len() - cage)
            };
            assert_eq!(count(&[([5, 4, 5], Block::STONE)]), (10, 6), "{}", b.name());
            assert_eq!(count(&[([6, 5, 5], Block::STONE), ([5, 6, 5], Block::STONE)]), (8, 12));
            assert_eq!(count(&[([6, 5, 5], b)]), (24, 0));
            // The item too.
            assert_eq!(java_item_faces(b).expect("the block's own model").len(), 12);
        }
    }
}
