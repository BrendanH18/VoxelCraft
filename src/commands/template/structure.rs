//! A structure block and `/place template` share the server's template
//! source. Successful pack reloads replace that source for every level.

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::IVec3;
use rustc_hash::FxHashMap;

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

#[derive(Debug)]
pub(super) struct Stored {
    pub(super) template: Template,
    author: String,
    weight: u64,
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

    // A full cache must not silently evict a redstone-only save. Refuse
    // new memory saves at the limit. Files still load without caching.
    fn remember(&mut self, name: &str, entry: Option<Arc<Stored>>) -> bool {
        let old = self.entries.get(name);
        let retained = self.weight - old.and_then(Option::as_ref).map_or(0, |s| s.weight);
        let total = retained + entry.as_ref().map_or(0, |s| s.weight);
        if total > 4 * MAX_WEIGHT || (old.is_none() && self.entries.len() >= 1024) {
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
fn checked_weight(tag: &Compound) -> Option<u64> {
    let triple = |c: &Compound, k: &str| matches!(c.list(k), Some([Tag::Int(_), Tag::Int(_), Tag::Int(_)]));
    let blocks = tag.list("blocks")?;
    let entities = if tag.contains("entities") { tag.list("entities")? } else { &[] };
    if !triple(tag, "size") || blocks.len() > MAX_BLOCKS || entities.len() > MAX_ENTITIES {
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
    if weight > MAX_WEIGHT {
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
        if weight > MAX_WEIGHT || palette.len() > MAX_BLOCKS {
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
            if weight > MAX_WEIGHT {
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

fn decode(bytes: &[u8]) -> Option<Arc<Stored>> {
    let tag = binary::read_structure(bytes).ok()?;
    let weight = checked_weight(&tag)?;
    let template = Template::load(&tag);
    // The template format omits author. Like Java, an author is known
    // while a captured template is cached, and '?' on reading a file.
    Some(Arc::new(Stored { template, weight, author: "?".into() }))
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
fn load_box(world: &mut World, lo: IVec3, hi: IVec3) -> bool {
    if !world.contains_y(lo.y)
        || !world.contains_y(hi.y)
        || [lo, hi].iter().any(|p| p.x.unsigned_abs().max(p.z.unsigned_abs()) >= 30_000_000)
    {
        return false;
    }
    let (a, b) = (chunk_of(lo), chunk_of(hi));
    for z in a.z..=b.z {
        for y in a.y..=b.y {
            for x in a.x..=b.x {
                if !world.load_chunk_now(IVec3::new(x, y, z)) {
                    return false;
                }
            }
        }
    }
    true
}

impl Server<'_> {
    pub(super) fn lookup_structure(&mut self, id: &str) -> Option<Arc<Stored>> {
        let Some(manager) = self.packs.as_deref_mut() else {
            return decode(crate::datapack::active::active()?.packs.file("structure", id)?);
        };
        if let Some(hit) = manager.templates.entries.get(id) {
            return hit.clone();
        }
        let entry = files::read(manager, id)
            .as_deref()
            .and_then(decode)
            .filter(|s| s.template.fits_block())
            .or_else(|| manager.packs().file("structure", id).and_then(decode));
        manager.templates.remember(id, entry.clone());
        entry
    }

    fn capture_structure(&mut self, l: usize, origin: IVec3, e: &Entity) -> Option<Stored> {
        let size = e.size;
        if size.min_element() < 1 || size.max_element() > LIMIT {
            return None;
        }
        let world = &mut *self.levels[l].world;
        if !load_box(world, origin, origin + size - IVec3::ONE) {
            return None;
        }
        let mut weight = 1;
        let mut full_states = FxHashMap::default();
        let (mut full, mut other, mut with_data) = (Vec::new(), Vec::new(), Vec::new());
        for y in 0..size.y {
            for x in 0..size.x {
                for z in 0..size.z {
                    let pos = IVec3::new(x, y, z);
                    let p = origin + pos;
                    let block = world.get_block(p)?;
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
            let all = &*self.levels[l].entities;
            let (min, max) = (origin.as_dvec3(), (origin + size).as_dvec3());
            for key in all.targets() {
                let Some(at) = all.target_placement(key) else { continue };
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
        template.fits_block().then(|| Stored { template, weight, author: e.author.clone() })
    }

    fn save_structure(&mut self, l: usize, p: IVec3, e: &Entity, disk: bool) -> bool {
        let Some(saved) = self.capture_structure(l, p + e.offset, e) else { return false };
        let Some(manager) = self.packs.as_deref_mut() else { return false };
        if disk {
            let root = saved.template.encode();
            if checked_weight(&root).is_none() {
                return false;
            }
            let bytes = binary::write_compressed(&root);
            // A written save must be usable after a reload under the same
            // reader limits, including Java's modified UTF-8 length limit.
            if binary::read_structure(&bytes).ok().as_ref() != Some(&root)
                || files::write(manager, &e.name, &bytes).is_err()
            {
                return false;
            }
            manager.templates.generated.take();
            manager.templates.forget(&e.name);
        }
        manager.templates.remember(&e.name, Some(Arc::new(saved))) || disk
    }

    fn load_structure(&mut self, l: usize, p: IVec3, mut e: Entity, manual: bool) -> Option<bool> {
        let saved = self.lookup_structure(&e.name)?;
        let t = &saved.template;
        if !t.fits_block() {
            return None;
        }
        let world = &mut *self.levels[l].world;
        // A short pulse may have ended already. Respect its falling edge
        // and don't overwrite a subsequent edit with the old settings.
        let current = world.structure_block(p)?;
        e.powered = current.powered;
        let update = current == &e;
        let prepare = manual && e.size != t.size;
        e.size = t.size;
        e.author.clone_from(&saved.author);
        if update {
            world.set_structure_block(p, e.clone());
        }
        if prepare {
            return Some(false);
        }
        let (lo, hi) = e.bounds(p)?;
        if !load_box(world, lo, hi) {
            return None;
        }
        let cmd = TemplateCmd {
            id: e.name,
            pos: HERE,
            rotation: e.rotation,
            mirror: e.mirror,
            integrity: e.integrity,
            seed: 0,
            strict: e.strict,
        };
        self.put_with(l, p + e.offset, t, &cmd, e.seed, e.ignore_entities);
        Some(true)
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
                if self.save_structure(l, p, &e, true) {
                    format!("Structure saved as '{id}'")
                } else {
                    format!("Unable to save structure '{id}'")
                }
            }
            Action::Load => match self.load_structure(l, p, e, true) {
                Some(true) => format!("Structure loaded from '{id}'"),
                Some(false) => format!("Structure '{id}' position prepared"),
                None => format!("Structure '{id}' is not available"),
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
        for (p, serial, e) in self.levels[l].world.take_structure_edges() {
            let world = &*self.levels[l].world;
            if !world.structure_serial(p).is_some_and(|s| s.is(serial)) {
                continue;
            }
            match e.mode {
                Mode::Save => {
                    self.save_structure(l, p, &e, false);
                }
                Mode::Load => {
                    self.load_structure(l, p, e, false);
                }
                Mode::Corner => {
                    if let Some(packs) = self.packs.as_deref_mut() {
                        packs.templates.forget(&e.name);
                    }
                }
                Mode::Data => {}
            }
        }
    }
}
