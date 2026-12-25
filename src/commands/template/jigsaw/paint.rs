//! The world-editing painter. Java's known-shape flag avoids a neighbour
//! update pass. Block entity data is applied after the state has turned.

use std::borrow::Cow;

use glam::DVec3;
use rustc_hash::FxHashMap;

use super::super::{EntityInfo, HERE, State, TemplateCmd, game_block, preflight::Missing, transform_vec};
use super::*;
use crate::commands::{blocks, reader::Reader};
use crate::nbt::{Compound, Tag};
use crate::world::{World, block::Block, chunk::chunk_of, redstone_order::flags, waterlog};

/// Load touched chunks before writing. A terrain-matching layer needs a
/// complete column to read the live surface, including buildings and water.
fn needed(world: &World, pieces: &[Piece]) -> Result<Missing, String> {
    let mut chunks = Missing::default();
    for piece in pieces {
        let mut bounds = piece.bounds;
        if !piece.model.terrain && (!world.contains_y(bounds.min.y) || !world.contains_y(bounds.max.y)) {
            return Err("That position is out of this world!".into());
        }
        for layer in &piece.model.layers {
            match layer {
                Layer::Builtin(entry) => {
                    let t = entry.template();
                    let mut margin = IVec3::splat(t.overhang);
                    if t.mobs.iter().any(|(_, m)| m.starts_with("abandoned_camp/trees/")) {
                        margin = margin.max(IVec3::new(5, 18, 5));
                    }
                    bounds.min = bounds.min.min(piece.bounds.min - margin);
                    bounds.max = bounds.max.max(piece.bounds.max + margin);
                }
                Layer::Feature(_) => {
                    // A placed feature has a one-block collision box, but
                    // a tree or patch can spread around it.
                    bounds.min = bounds.min.min(piece.origin - IVec3::splat(16));
                    bounds.max = bounds.max.max(piece.origin + IVec3::new(16, 32, 16));
                }
                Layer::Template(layer) => {
                    let t = &layer.template.template;
                    for info in palette(&t.palettes, piece.origin) {
                        info.check_input()?;
                    }
                    // A centre on a box face can turn into the next chunk,
                    // even when every block and attachment is inside.
                    for entity in &t.entities {
                        let at = piece.entity_at(entity.pos);
                        run::check_spawn_bounds(at)?;
                        chunks.require(world, world.entity_chunk(at))?;
                    }
                }
                Layer::Empty => {}
            }
        }
        if piece.model.terrain {
            bounds.min.y = world.min_y();
            bounds.max.y = world.max_y() - 1;
        } else {
            // Overhang margins don't need columns beyond the build height.
            bounds.min.y = bounds.min.y.max(world.min_y());
            bounds.max.y = bounds.max.y.min(world.max_y() - 1);
        }
        for p in [bounds.min, bounds.max] {
            if p.x.unsigned_abs().max(p.z.unsigned_abs()) >= 30_000_000 {
                return Err("That position is out of this world!".into());
            }
        }
        let (a, b) = (chunk_of(bounds.min), chunk_of(bounds.max));
        for z in a.z..=b.z {
            for y in a.y..=b.y {
                for x in a.x..=b.x {
                    chunks.require(world, IVec3::new(x, y, z))?;
                }
            }
        }
    }
    Ok(chunks)
}

/// Apply the pool element's processors and projection to a whole layer
/// before writing any of its blocks. A later layer sees the new surface.
pub(super) struct LayerProcessors<'a> {
    piece: &'a Piece,
    reference: IVec3,
    processor: Option<&'a Compiled>,
    legacy: bool,
    heights: FxHashMap<(i32, i32), i32>,
}

impl<'a> LayerProcessors<'a> {
    pub fn new(piece: &'a Piece, reference: IVec3, processor: Option<&'a Compiled>, legacy: bool) -> Self {
        Self { piece, reference, processor, legacy, heights: FxHashMap::default() }
    }

    pub fn apply(&mut self, world: &World, pos: IVec3, mut state: Block) -> Option<(IVec3, Block)> {
        let mut at = self.piece.at(pos);
        // SinglePoolElement appends gravity after the named processors.
        // Position seeds and world predicates use the unprojected cell.
        if let Some(processor) = self.processor {
            state = processor.apply_in(state, at, world.get_block(at).unwrap_or(Block::AIR), self.reference)?;
        }
        if self.piece.model.terrain {
            let height = self
                .heights
                .entry((at.x, at.z))
                .or_insert_with(|| world.world_surface_height(at.x, at.z).unwrap_or_else(|| world.min_y() - 1));
            at.y = *height + pos.y;
        }
        // LegacySinglePoolElement moves its ignore filter to the end.
        if self.legacy && (state == Block::AIR || state.is_structure_block()) {
            return None;
        }
        Some((at, state))
    }
}

/// The replacement processor takes only the state. Even a syntactically
/// valid trailing compound is discarded. A bad state or structure void
/// leaves the world cell untouched.
fn replacement(data: &Compound) -> Option<Block> {
    let text = data.string("final_state").unwrap_or("minecraft:air");
    let state = if let Some((state, tag)) = text.split_once('{') {
        let tail = &text[text.len() - tag.len() - 1..];
        let (_, used) = crate::nbt::parse_compound_prefix(tail).ok()?;
        if used != tail.len() {
            return None;
        }
        state
    } else {
        text
    };
    let mut reader = Reader::quiet(state);
    let b = blocks::BlockArg::parse(&mut reader).ok()?.0;
    if !reader.done() || b == Block::STRUCTURE_VOID {
        return None;
    }
    Some(b)
}

/// Rotate after processing, including properties omitted from the palette
/// which have a directional default, such as a jigsaw's north-facing front.
fn turn(b: Block, rotation: Rotation) -> Block {
    if rotation == Rotation::None {
        return b;
    }
    let state = State {
        name: blocks::java_id(b).to_owned(),
        props: blocks::properties(b).into_iter().map(|(k, v)| (k.into(), v.into())).collect(),
    };
    game_block(&state.rotated(rotation))
}

/// Flags 18 on placement. With saved block data, clear a prior entity
/// without spilling its contents before loading a fresh one.
pub(super) fn put(world: &mut World, at: IVec3, block: Block, has_data: bool, water: bool) -> bool {
    let Some(old) = world.get_block(at) else { return false };
    let block = if water && block != Block::AIR { waterlog::carried(old, block) } else { block };
    if has_data && old != Block::AIR {
        world.place_by_command(at, Block::AIR, true);
    } else if block == old {
        return false;
    }
    world.edit_exact_flags(at, block, flags::UPDATE_CLIENTS | flags::UPDATE_KNOWN_SHAPE)
}

impl Piece {
    /// StructureTemplate.placeEntities transforms the centre separately.
    /// GravityProcessor moves blocks only.
    fn entity_at(&self, pos: DVec3) -> DVec3 {
        transform_vec(pos, Mirror::None, self.rotation) + self.origin.as_dvec3()
    }

    /// A hanging entity's attachment cell can differ from its centre.
    /// Transform the local blockPos, never the old world's block_pos.
    pub(super) fn entity<'a>(&self, e: &'a EntityInfo) -> (DVec3, Cow<'a, Compound>) {
        let at = self.entity_at(e.pos);
        let mut data = Cow::Borrowed(&e.nbt);
        if data.contains("block_pos") {
            data.to_mut().put("block_pos", Tag::IntArray(self.at(e.block_pos).to_array().into()));
        }
        (at, data)
    }
}

impl Server<'_> {
    pub(super) fn paint_jigsaw(
        &mut self,
        level: usize,
        pieces: &[Piece],
        reference: IVec3,
        keep: bool,
    ) -> Result<(), String> {
        needed(self.levels[level].world, pieces)?.load(self, level)?;
        for piece in pieces {
            for layer in &piece.model.layers {
                match layer {
                    Layer::Template(t) => self.paint_layer(level, piece, t, reference, keep),
                    Layer::Feature(feature) => feature.place(self.levels[level].world, piece.origin),
                    Layer::Builtin(entry) => entry.paint(&mut self.levels[level], piece, reference, keep),
                    Layer::Empty => {}
                }
            }
        }
        Ok(())
    }

    fn paint_layer(
        &mut self,
        level: usize,
        piece: &Piece,
        layer: &TemplateLayer<Arc<Stored>>,
        reference: IVec3,
        keep: bool,
    ) {
        let t = &layer.template.template;
        let mut processors = LayerProcessors::new(piece, reference, layer.processor, layer.legacy);
        let mut states = FxHashMap::default();
        let mut turned = FxHashMap::default();
        let mut planned = Vec::new();
        for info in palette(&t.palettes, piece.origin) {
            let world = &*self.levels[level].world;
            let key = (&info.state.name, &info.state.props);
            let mut state = *states.entry(key).or_insert_with(|| game_block(&info.state));
            let mut data = info.nbt.as_ref();
            if !layer.legacy && state.is_structure_block() {
                continue;
            }
            if !keep
                && state.is_jigsaw()
                && let Some(nbt) = data
            {
                let Some(block) = replacement(nbt) else { continue };
                state = block;
                data = None;
            }
            let Some((p, state)) = processors.apply(world, info.pos, state) else { continue };
            let block = *turned.entry(state).or_insert_with(|| turn(state, piece.rotation));
            planned.push((p, block, data));
        }
        // Processors read the level as it was before this layer, including
        // when different blocks project onto the same surface cell.
        for (p, state, data) in planned {
            let world = &mut *self.levels[level].world;
            if put(world, p, state, data.is_some(), layer.waterlog)
                && let Some(data) = data
            {
                self.load_template_block_data(level, p, state, data, None);
            }
        }
        let cmd = TemplateCmd {
            id: String::new(),
            pos: HERE,
            rotation: piece.rotation,
            mirror: Mirror::None,
            integrity: 1.0,
            seed: 0,
            strict: true,
        };
        for e in &t.entities {
            let (at, data) = piece.entity(e);
            self.put_template_entity(level, at, &data, &cmd);
        }
    }
}
