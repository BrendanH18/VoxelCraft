//! A structure block and `/place template` share the server's template
//! source. Successful pack reloads replace that source for every level.

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::IVec3;
use rustc_hash::FxHashMap;

use super::preflight::{Budget, Missing};
use super::{BlockInfo, HERE, Server, State, Target, Template, TemplateCmd, entities, files, full_block};
use crate::agent::PermissionLevel;
use crate::commands::{block_nbt, blocks};
use crate::entity::custom::full_id;
use crate::nbt::{Compound, Tag, binary};
use crate::rules::GameMode;
use crate::world::World;
use crate::world::block::Block;
use crate::world::chunk::chunk_of;
use crate::world::structure_block::{Action, Entity, LIMIT, Mode, TEXT_LIMIT, template_id};
use crate::world::terrain::Dimension;

const DATA_VERSION: i32 = 5141; // 26.4.1 version.json
const MAX_ENTITIES: usize = 4096;
const MAX_BLOCKS: usize = 48 * 48 * 48;
// A unit charges one tag or sixteen bytes of a string/array. Account for
// the *expanded* palettes, including each copy of a block's data.
const MAX_WEIGHT: u64 = 2_000_000;

#[derive(Clone, Copy)]
enum Source {
    Generated,
    Pack,
}

impl Source {
    fn limits(self) -> (usize, u64) {
        match self {
            Self::Generated => (MAX_BLOCKS, MAX_WEIGHT),
            Self::Pack => (64 * 64 * 64, 2 * MAX_WEIGHT),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redstone_saves_reclaim_misses_and_files_but_keep_the_only_copy() {
        let saved = |memory_only, weight| {
            Some(Arc::new(Stored {
                template: Template::load(&Compound::new()),
                weight,
                author: "Ada".into(),
                memory_only,
            }))
        };
        let mut cache = Templates::default();
        assert!(cache.remember("demo:disk", saved(false, 2 * MAX_WEIGHT)));
        for i in 1..1024 {
            assert!(cache.remember(&format!("demo:missing_{i}"), None));
        }
        assert!(cache.remember("demo:first", saved(true, MAX_WEIGHT)));
        assert!(cache.entries.contains_key("demo:disk"));
        assert!(cache.remember("demo:second", saved(true, MAX_WEIGHT - 1)));
        // Growing an existing capture under weight pressure can release
        // the disk-backed template, without losing the other capture.
        assert!(cache.remember("demo:third", saved(true, 1)));
        assert!(cache.remember("demo:second", saved(true, MAX_WEIGHT)));
        assert!(!cache.entries.contains_key("demo:disk"));
        assert_eq!(cache.weight, 2 * MAX_WEIGHT + 1);
        assert!(cache.remember("demo:fourth", saved(true, MAX_WEIGHT)));
        assert!(cache.remember("demo:fifth", saved(true, MAX_WEIGHT - 1)));
        let before = cache.entries["demo:third"].clone().unwrap();
        assert!(!cache.remember("demo:third", saved(true, 2)));
        assert!(Arc::ptr_eq(&before, cache.entries["demo:third"].as_ref().unwrap()));
        assert_eq!(cache.weight, 4 * MAX_WEIGHT);
        cache.forget("demo:first");
        assert!(cache.remember("demo:third", saved(true, MAX_WEIGHT)));
        assert_eq!(cache.weight, 4 * MAX_WEIGHT - 1);
    }

    #[test]
    fn a_pack_can_exceed_the_editor_limit_without_enlarging_generated_files() {
        // A full 64³ pack template crosses both the 48³ block count
        // and the generated-file reader's 1.5 million tags.
        let mut tag = Compound::new();
        tag.put("size", vec_tag(IVec3::splat(64)));
        let mut state = Compound::new();
        state.put("Name", Tag::string("minecraft:stone"));
        tag.put("palette", Tag::List(vec![Tag::Compound(state)]));
        // Build the binary list directly to avoid retaining another
        // complete copy of this large template while decoding it.
        let mut bytes = binary::write_uncompressed(&tag);
        assert_eq!(bytes.pop(), Some(0));
        bytes.extend_from_slice(b"\x09\x00\x06blocks\x0a");
        bytes.extend_from_slice(&(64i32 * 64 * 64).to_be_bytes());
        for i in 0..64i32.pow(3) {
            bytes.extend_from_slice(b"\x03\x00\x05state\x00\x00\x00\x00\x09\x00\x03pos\x03\x00\x00\x00\x03");
            for n in [i / 64 % 64, i / 4096, i % 64] {
                bytes.extend_from_slice(&n.to_be_bytes());
            }
            bytes.push(0);
        }
        bytes.push(0);
        let saved = decode("test:cube", &bytes, Source::Pack).unwrap();
        assert_eq!(saved.template.palettes[0].len(), 64 * 64 * 64);
        assert!(!saved.template.fits_block());
        assert_eq!(saved.template.palettes[0].last().unwrap().pos, IVec3::splat(63));
    }
}

#[derive(Debug)]
pub(super) struct Stored {
    pub(super) template: Template,
    author: String,
    weight: u64,
    memory_only: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Templates {
    generated: std::sync::OnceLock<Arc<[String]>>,
    entries: BTreeMap<String, Option<Arc<Stored>>>,
    weight: u64,
}

impl crate::datapack::PackManager {
    /// File names are local to this world's template source. A disk save
    /// invalidates the list. A successful reload rebuilds the source.
    pub fn generated_templates(&self) -> Arc<[String]> {
        self.templates.generated.get_or_init(|| files::list(self).into()).clone()
    }
}

impl Templates {
    fn forget(&mut self, name: &str) {
        if let Some(Some(old)) = self.entries.remove(name) {
            self.weight -= old.weight;
        }
    }

    // Misses and re-readable files can give way to a redstone save. Never
    // discard an existing capture until its replacement is known to fit.
    fn remember(&mut self, name: &str, entry: Option<Arc<Stored>>) -> bool {
        let old = self.entries.get(name);
        let mut count = self.entries.len() + usize::from(old.is_none());
        let old_weight = old.and_then(Option::as_ref).map_or(0, |s| s.weight);
        let mut total = self.weight - old_weight + entry.as_ref().map_or(0, |s| s.weight);
        let full = |n, w| n > 1024 || w > 4 * MAX_WEIGHT;
        if full(count, total) && entry.as_ref().is_some_and(|s| s.memory_only) {
            if count > 1024 {
                self.entries.retain(|id, item| {
                    if count > 1024 && id != name && item.is_none() {
                        count -= 1;
                        return false;
                    }
                    true
                });
            }
            if full(count, total) {
                self.entries.retain(|id, item| {
                    if full(count, total)
                        && id != name
                        && let Some(s) = item
                        && !s.memory_only
                    {
                        count -= 1;
                        total -= s.weight;
                        self.weight -= s.weight;
                        return false;
                    }
                    true
                });
            }
        }
        if full(count, total) {
            return false;
        }
        self.entries.insert(name.to_owned(), entry);
        self.weight = total;
        true
    }
}

/// Check the shape before the permissive data-pack loader can substitute
/// a zero position or an air state for a corrupt record. Charge each
/// block's NBT and palette state once per expanded palette, before cloning.
fn checked_weight(tag: &Compound, source: Source) -> Option<u64> {
    let (max_blocks, max_weight) = source.limits();
    let triple = |c: &Compound, k: &str| matches!(c.list(k), Some([Tag::Int(_), Tag::Int(_), Tag::Int(_)]));
    let blocks = tag.list("blocks")?;
    let entities = if tag.contains("entities") { tag.list("entities")? } else { &[] };
    if !triple(tag, "size") || blocks.len() > max_blocks || entities.len() > MAX_ENTITIES {
        return None;
    }
    for entity in entities {
        let e = entity.as_compound()?;
        if !e.vec3("pos")?.into_iter().all(f64::is_finite)
            || e.compound("nbt")?.string("id")?.is_empty()
            || e.contains("blockPos") && !triple(e, "blockPos")
        {
            return None;
        }
    }
    let mut weight = tag.weight();
    if weight > max_weight {
        return None;
    }
    let mut indices = Vec::with_capacity(blocks.len());
    let mut block_weight = 0;
    for block in blocks {
        let c = block.as_compound()?;
        if !triple(c, "pos") || c.contains("nbt") && c.compound("nbt").is_none() {
            return None;
        }
        let Tag::Int(i) = c.get("state")? else { return None };
        indices.push(usize::try_from(*i).ok()?);
        block_weight += c.weight();
    }
    weight -= block_weight;
    let mut charge = |palette: &[Tag]| {
        weight += block_weight;
        if weight > max_weight || palette.len() > max_blocks {
            return None;
        }
        let mut states = Vec::with_capacity(palette.len());
        for entry in palette {
            let c = entry.as_compound()?;
            if c.string("Name")?.is_empty()
                || (c.contains("Properties")
                    && c.compound("Properties")?.iter().any(|(_, value)| !matches!(value, Tag::String(_))))
            {
                return None;
            }
            states.push(c.weight());
        }
        for &i in &indices {
            weight += *states.get(i)?;
            if weight > max_weight {
                return None;
            }
        }
        Some(())
    };
    if tag.contains("palettes") {
        let palettes = tag.list("palettes")?;
        if palettes.is_empty() || palettes.len() > 64 {
            return None;
        }
        for palette in palettes {
            let Tag::List(entries) = palette else { return None };
            charge(entries)?;
        }
    } else {
        charge(tag.list("palette")?)?;
    }
    Some(weight)
}

fn decode(id: &str, bytes: &[u8], source: Source) -> Option<Arc<Stored>> {
    let read = match source {
        Source::Generated => binary::read_structure,
        Source::Pack => binary::read_pack_template,
    };
    let tag = read(bytes).inspect_err(|err| log::warn!("Could not read template {id}: {err}")).ok()?;
    let Some(weight) = checked_weight(&tag, source) else {
        log::warn!("Invalid template {id} or template exceeds its block, palette, entity or expanded data limit");
        return None;
    };
    let template = Template::load(&tag);
    // The template format omits author. Like Java, an author is known
    // while a captured template is cached, and '?' on reading a file.
    Some(Arc::new(Stored { template, weight, author: "?".into(), memory_only: false }))
}

fn vec_tag(p: IVec3) -> Tag {
    Tag::List(p.to_array().map(Tag::Int).into())
}

impl Template {
    /// One palette, numbered by first use in placement order. Compound
    /// tags inside a block carry the type, never the source coordinates.
    fn encode(&self) -> Compound {
        let mut root = Compound::new();
        root.put("DataVersion", Tag::Int(DATA_VERSION));
        root.put("size", vec_tag(self.size));
        let mut indices = FxHashMap::default();
        let mut palette = Vec::new();
        let mut blocks = Vec::new();
        for b in &self.palettes[0] {
            let index = *indices.entry(&b.state).or_insert_with(|| {
                let mut state = Compound::new();
                state.put("Name", Tag::string(&b.state.name));
                if !b.state.props.is_empty() {
                    let mut props = Compound::new();
                    for (k, v) in &b.state.props {
                        props.put(k, Tag::string(v));
                    }
                    state.put("Properties", Tag::Compound(props));
                }
                palette.push(Tag::Compound(state));
                palette.len() as i32 - 1
            });
            let mut info = Compound::new();
            info.put("pos", vec_tag(b.pos));
            info.put("state", Tag::Int(index));
            if let Some(data) = &b.nbt {
                info.put("nbt", Tag::Compound(data.clone()));
            }
            blocks.push(Tag::Compound(info));
        }
        root.put("blocks", Tag::List(blocks));
        root.put("palette", Tag::List(palette));
        let mut entities = Vec::new();
        for e in &self.entities {
            let mut info = Compound::new();
            info.put("pos", Tag::doubles(e.pos.to_array()));
            info.put("blockPos", vec_tag(e.block_pos));
            info.put("nbt", Tag::Compound(e.nbt.clone()));
            entities.push(Tag::Compound(info));
        }
        root.put("entities", Tag::List(entities));
        root
    }

    /// Check declared bounds and actual positions before allowing a file
    /// to drive world edits. Entity boxes can straddle the edge.
    fn fits_block(&self) -> bool {
        let size = self.size;
        size.min_element() >= 1
            && size.max_element() <= LIMIT
            && self.palettes.iter().flatten().all(|b| b.pos.min_element() >= 0 && b.pos.cmplt(size).all())
            && self.entities.iter().all(|e| {
                e.pos.is_finite()
                    && e.pos.min_element() >= -16.0
                    && e.pos.cmple(size.as_dvec3() + 16.0).all()
                    && e.block_pos.min_element() >= -16
                    && e.block_pos.cmple(size + 16).all()
            })
    }
}

/// Load only the touched chunks. A newly generated chunk is installed by
/// the normal level path, including its stored block entities, if any.
fn box_chunks(world: &World, lo: IVec3, hi: IVec3) -> Option<Missing> {
    if outside_world(lo, hi) {
        return None;
    }
    let mut missing = Missing::default();
    // Java's BlockScanUtils treats the parts above and below the
    // world as air. Keep the full size and load only existing sections.
    let lo = lo.with_y(lo.y.max(world.min_y()));
    let hi = hi.with_y(hi.y.min(world.max_y() - 1));
    if lo.y > hi.y {
        return Some(missing);
    }
    let (a, b) = (chunk_of(lo), chunk_of(hi));
    for z in a.z..=b.z {
        for y in a.y..=b.y {
            for x in a.x..=b.x {
                missing.require(world, IVec3::new(x, y, z)).ok()?;
            }
        }
    }
    Some(missing)
}

fn outside_world(lo: IVec3, hi: IVec3) -> bool {
    [lo, hi].iter().any(|p| p.x.unsigned_abs().max(p.z.unsigned_abs()) >= 30_000_000)
}

impl Server<'_> {
    pub(super) fn lookup_structure(&mut self, id: &str) -> Option<Arc<Stored>> {
        let Some(manager) = self.packs.as_deref_mut() else {
            return decode(id, crate::datapack::active::active()?.packs.file("structure", id)?, Source::Pack);
        };
        if let Some(hit) = manager.templates.entries.get(id) {
            return hit.clone();
        }
        let entry = files::read(manager, id)
            .as_deref()
            .and_then(|bytes| decode(id, bytes, Source::Generated))
            .filter(|s| s.template.fits_block())
            .or_else(|| manager.packs().file("structure", id).and_then(|bytes| decode(id, bytes, Source::Pack)));
        manager.templates.remember(id, entry.clone());
        entry
    }

    fn capture_structure(&mut self, l: usize, origin: IVec3, e: &Entity, budget: &mut Budget) -> Option<Stored> {
        let size = e.size;
        if size.min_element() < 1 || size.max_element() > LIMIT {
            return None;
        }
        let chunks = box_chunks(self.levels[l].world, origin, origin + size - IVec3::ONE)?;
        chunks.load_within(self, l, budget).ok()?;
        let world = &mut *self.levels[l].world;
        let mut weight = 1;
        let mut full_states = FxHashMap::default();
        let (mut full, mut other, mut with_data) = (Vec::new(), Vec::new(), Vec::new());
        for y in 0..size.y {
            for x in 0..size.x {
                for z in 0..size.z {
                    let pos = IVec3::new(x, y, z);
                    let p = origin + pos;
                    let block = world.block_or_void(p)?;
                    if block == Block::STRUCTURE_VOID {
                        continue;
                    }
                    let name = full_id(blocks::state_java_id(block)?);
                    let props = blocks::properties_at(block, &|d| world.block_or_void(p + d).unwrap_or(Block::AIR))
                        .into_iter()
                        .map(|(k, v)| (k.to_owned(), v))
                        .collect::<Vec<_>>();
                    let mut nbt = block_nbt::accepts_input(block).then(|| block_nbt::block_data(world, p)).flatten();
                    if let Some(c) = &mut nbt {
                        for key in ["x", "y", "z"] {
                            c.remove(key);
                        }
                        weight += c.weight();
                    }
                    weight += 6 + (name.len() / 16) as u64 + props.len() as u64 * 2;
                    if weight > MAX_WEIGHT {
                        return None;
                    }
                    let info = BlockInfo { pos, state: State { name, props }, nbt };
                    if info.nbt.is_some() {
                        with_data.push(info);
                    } else if *full_states.entry(block).or_insert_with(|| full_block(&info.state)) {
                        full.push(info);
                    } else {
                        other.push(info);
                    }
                }
            }
        }
        full.extend(other);
        full.extend(with_data);
        let mut entities = Vec::new();
        if !e.ignore_entities {
            // Loading blocks above can have queued entity records that
            // wouldn't otherwise become visible until the next tick.
            let level = &mut self.levels[l];
            level.entities.load_command_entities(level.world);
            let all = &*self.levels[l].entities;
            let (min, max) = (origin.as_dvec3(), (origin + size).as_dvec3());
            for key in all.command_targets(self.levels[l].world.falling_blocks().len()) {
                let at = self.placement(Target::Entity(l, key));
                if !at.aabb.1.cmpgt(min).all() || !at.aabb.0.cmplt(max).all() || !all.target_alive(key) {
                    continue;
                }
                let Some(entry) = entities::capture(self, l, key, origin, at.pos - min) else { continue };
                weight += entry.nbt.weight();
                if entities.len() == MAX_ENTITIES || weight > MAX_WEIGHT {
                    return None;
                }
                entities.push(entry);
            }
        }
        let template = Template { size, palettes: vec![full], entities };
        template.fits_block().then(|| Stored { template, weight, author: e.author.clone(), memory_only: true })
    }

    fn save_structure(&mut self, l: usize, p: IVec3, e: &Entity, disk: bool, budget: &mut Budget) -> bool {
        let Some(mut saved) = self.capture_structure(l, p + e.offset, e, budget) else { return false };
        let Some(manager) = self.packs.as_deref_mut() else { return false };
        if disk {
            let root = saved.template.encode();
            if checked_weight(&root, Source::Generated).is_none() {
                return false;
            }
            let bytes = binary::write_compressed(&root);
            // A written save must be usable after a reload under the same
            // reader limits, including Java's modified UTF-8 length limit.
            if binary::read_structure(&bytes).ok().as_ref() != Some(&root) {
                log::warn!("Structure {} cannot be read back within the template limits", e.name);
                return false;
            }
            if let Err(err) = files::write(manager, &e.name, &bytes) {
                log::warn!("Could not save structure {}: {err}", e.name);
                return false;
            }
            manager.templates.generated.take();
            manager.templates.forget(&e.name);
            saved.memory_only = false;
        }
        manager.templates.remember(&e.name, Some(Arc::new(saved))) || disk
    }

    fn load_structure(
        &mut self,
        l: usize,
        p: IVec3,
        mut e: Entity,
        manual: bool,
        budget: &mut Budget,
    ) -> Result<bool, String> {
        let unavailable = || format!("Structure '{}' is not available", full_id(&e.name));
        let saved = self.lookup_structure(&e.name).ok_or_else(unavailable)?;
        let t = &saved.template;
        if !t.fits_block() {
            return Err(unavailable());
        }
        let world = &mut *self.levels[l].world;
        // A short pulse may have ended already. Respect its falling edge
        // and don't overwrite a subsequent edit with the old settings.
        let current = world.structure_block(p).ok_or_else(unavailable)?;
        e.powered = current.powered;
        let update = current == &e;
        let prepare = manual && e.size != t.size;
        e.size = t.size;
        e.author.clone_from(&saved.author);
        let (lo, hi) = e.bounds(p).ok_or_else(unavailable)?;
        if outside_world(lo, hi) {
            return Err(unavailable());
        }
        let cmd = TemplateCmd {
            id: e.name.clone(),
            pos: HERE,
            rotation: e.rotation,
            mirror: e.mirror,
            integrity: e.integrity,
            seed: 0,
            strict: e.strict,
        };
        // Validate the actual palette, transformed blocks and entities
        // together. In particular a sparse template can leave most of its
        // bounding box untouched. Preparing a preview needs no chunks.
        let origin = p + e.offset;
        let (placement, chunks) = self.plan_template(l, origin, t, &cmd, e.seed, e.ignore_entities)?;
        if !prepare {
            chunks.load_within(self, l, budget)?;
        }
        if update {
            self.levels[l].world.set_structure_block(p, e);
        }
        if prepare {
            return Ok(false);
        }
        self.put_prepared(l, origin, &cmd, placement);
        Ok(true)
    }

    /// Recheck the editor on the host. Only the server decides the
    /// author, power state, permission level and destination world.
    pub fn edit_structure(
        &mut self,
        player: usize,
        permission: PermissionLevel,
        dimension: Dimension,
        p: IVec3,
        action: Action,
        mut edit: Entity,
    ) -> Option<String> {
        let session = &*self.players.get(player)?.session;
        if permission < PermissionLevel::Gamemasters || session.mode != GameMode::Creative {
            return Some("Must be an opped player in creative mode".into());
        }
        if !self.in_level(Target::Player(player), dimension)
            || session.vitals.is_dead()
            || session.sleeping.is_some()
            || !session.can_keep_using_block(p)
            || edit.name.encode_utf16().count() > TEXT_LIMIT
            || edit.metadata.encode_utf16().count() > TEXT_LIMIT
        {
            return None;
        }
        let l = self.level_of(dimension)?;
        let world = &mut *self.levels[l].world;
        let valid_mode = match action {
            Action::Update => true,
            Action::Save | Action::Scan => edit.mode == Mode::Save,
            Action::Load => edit.mode == Mode::Load,
        };
        if !valid_mode || !world.border.contains_block(p) {
            return None;
        }
        let old = world.structure_block(p)?;
        edit.author.clone_from(&old.author);
        edit.powered = old.powered;
        let raw = edit.name.clone();
        world.set_structure_block(p, edit);
        let e = world.structure_block(p)?.clone();
        let Some(id) = template_id(&e.name) else { return Some(format!("Invalid structure name '{raw}'")) };
        Some(match action {
            Action::Update => return None,
            Action::Save => {
                if self.save_structure(l, p, &e, true, &mut Budget::default()) {
                    format!("Structure saved as '{id}'")
                } else {
                    format!("Unable to save structure '{id}'")
                }
            }
            Action::Load => match self.load_structure(l, p, e, true, &mut Budget::default()) {
                Ok(true) => format!("Structure loaded from '{id}'"),
                Ok(false) => format!("Structure '{id}' position prepared"),
                Err(error) => error,
            },
            Action::Scan => {
                if world.detect_structure(p) {
                    format!("Size successfully detected for '{id}'")
                } else {
                    "Unable to detect structure size. Add corners with matching structure names".into()
                }
            }
        })
    }

    pub(crate) fn run_structure_edges(&mut self, l: usize) {
        let mut budget = Budget::default();
        for pulse in self.levels[l].world.structure_edges() {
            let (p, serial, e) = (pulse.cell, pulse.serial, &pulse.settings);
            let world = &*self.levels[l].world;
            if !world.structure_serial(p).is_some_and(|s| s.is(serial)) {
                continue;
            }
            match e.mode {
                Mode::Save => {
                    if !self.save_structure(l, p, e, false, &mut budget) && !budget.deferred {
                        log::debug!("Could not save structure '{}' at {p}", e.name);
                    }
                }
                Mode::Load => {
                    if let Err(error) = self.load_structure(l, p, e.clone(), false, &mut budget)
                        && !budget.deferred
                    {
                        log::debug!("Could not load structure at {p}: {error}");
                    }
                }
                Mode::Corner => {
                    if let Some(packs) = self.packs.as_deref_mut() {
                        packs.templates.forget(&e.name);
                    }
                }
                Mode::Data => {}
            }
            if budget.deferred {
                break;
            }
            self.levels[l].world.finish_structure_edge(&pulse);
        }
    }
}
