//! Java 26.4.1 structure blocks. The block state selects the mode. The
//! per-position record stores the rest, including the last power level.
//! A rising edge is consumed in the server pass, where templates, entities
//! and the other dimensions are all available.

use std::collections::{BTreeMap, VecDeque};

use glam::{DVec3, IVec3};
use serde_json::{Value, json};

use super::World;
use super::block::Block;
use super::chunk::chunk_of;
use super::command_block::Serial;
use crate::commands::block_nbt::BlockEntityNbt;
use crate::commands::template::{Mirror, Rotation};
use crate::nbt::{Compound, Tag};

pub const LIMIT: i32 = 48;
pub const TEXT_LIMIT: usize = 128;
pub const RANGE: i32 = 96;
const MAX_BOXES: usize = 128;

/// Coordinates only. A spectator never needs the block's private text
/// or a copy of the template to see its outline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preview {
    pub cell: IVec3,
    pub lo: IVec3,
    pub hi: IVec3,
    pub show_air: bool,
}

impl Preview {
    fn visible(self, eye: DVec3) -> bool {
        (self.cell.as_dvec3() + 0.5).distance_squared(eye) <= f64::from(RANGE * RANGE)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Mode {
    Save,
    #[default]
    Load,
    Corner,
    Data,
}

impl Mode {
    pub fn block(self) -> Block {
        Block(Block::STRUCTURE_BLOCK.0 - 1 + self as u16)
    }

    fn of(b: Block) -> Self {
        match b.0 - (Block::STRUCTURE_BLOCK.0 - 1) {
            0 => Self::Save,
            1 => Self::Load,
            2 => Self::Corner,
            _ => Self::Data,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Save => "SAVE",
            Self::Load => "LOAD",
            Self::Corner => "CORNER",
            Self::Data => "DATA",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Update,
    Save,
    Load,
    Scan,
}

/// Canonical identifier. Validate *all* components, including the namespace
/// and final stem, before ever joining one to a path.
pub fn template_id(name: &str) -> Option<String> {
    if name.len() > 255 {
        return None;
    }
    let (ns, path) = name.split_once(':').unwrap_or(("minecraft", name));
    let ns = if ns.is_empty() { "minecraft" } else { ns };
    let safe = |s: &str| {
        crate::datapack::valid_segment(s)
            && crate::datapack::portable(s)
            && !matches!(s.split('.').next(), Some("com0" | "lpt0"))
    };
    (ns.len() + 1 + path.len() <= 255 && safe(ns) && path.split('/').all(safe) && path.len() <= 251)
        .then(|| format!("{ns}:{path}"))
}

fn limit_text(text: &mut String) {
    let mut left = TEXT_LIMIT;
    for (end, c) in text.char_indices() {
        let Some(next) = left.checked_sub(c.len_utf16()) else {
            text.truncate(end);
            return;
        };
        left = next;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    pub name: String,
    pub author: String,
    pub metadata: String,
    pub offset: IVec3,
    pub size: IVec3,
    pub rotation: Rotation,
    pub mirror: Mirror,
    pub mode: Mode,
    pub ignore_entities: bool,
    pub strict: bool,
    pub powered: bool,
    pub show_air: bool,
    pub show_box: bool,
    pub integrity: f32,
    pub seed: i64,
}

impl Default for Entity {
    fn default() -> Self {
        Self {
            name: String::new(),
            author: String::new(),
            metadata: String::new(),
            offset: IVec3::Y,
            size: IVec3::ZERO,
            rotation: Rotation::None,
            mirror: Mirror::None,
            mode: Mode::Load,
            ignore_entities: true,
            strict: false,
            powered: false,
            show_air: false,
            show_box: true,
            integrity: 1.0,
            seed: 0,
        }
    }
}

impl Entity {
    pub fn save(&self) -> Compound {
        let mut out = Compound::new();
        let rotation = match self.rotation {
            Rotation::None => "NONE",
            Rotation::Clockwise90 => "CLOCKWISE_90",
            Rotation::Clockwise180 => "CLOCKWISE_180",
            Rotation::Counterclockwise90 => "COUNTERCLOCKWISE_90",
        };
        let mirror = match self.mirror {
            Mirror::None => "NONE",
            Mirror::FrontBack => "FRONT_BACK",
            Mirror::LeftRight => "LEFT_RIGHT",
        };
        for (field, text) in [
            ("name", self.name.as_str()),
            ("author", &self.author),
            ("metadata", &self.metadata),
            ("rotation", rotation),
            ("mirror", mirror),
            ("mode", self.mode.name()),
        ] {
            out.put(field, Tag::string(text));
        }
        for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
            out.put(format!("pos{axis}"), Tag::Int(self.offset[i]));
            out.put(format!("size{axis}"), Tag::Int(self.size[i]));
        }
        for (field, flag) in [
            ("ignoreEntities", self.ignore_entities),
            ("strict", self.strict),
            ("powered", self.powered),
            ("showair", self.show_air),
            ("showboundingbox", self.show_box),
        ] {
            out.put(field, Tag::bool(flag));
        }
        out.put("integrity", Tag::Float(self.integrity));
        out.put("seed", Tag::Long(self.seed));
        out
    }

    pub fn load(data: &Compound) -> Self {
        let text = |field: &str| data.string(field).unwrap_or_default().chars().take(TEXT_LIMIT).collect();
        let vector = |prefix: &str, default: IVec3| {
            IVec3::from_array(std::array::from_fn(|i| {
                let key = format!("{prefix}{}", ["X", "Y", "Z"][i]);
                data.int(&key).unwrap_or(default[i])
            }))
        };
        let mut entity = Entity {
            name: data.string("name").unwrap_or_default().to_string(),
            author: text("author"),
            metadata: text("metadata"),
            offset: vector("pos", IVec3::Y),
            size: vector("size", IVec3::ZERO),
            rotation: match data.string("rotation") {
                Some("CLOCKWISE_90") => Rotation::Clockwise90,
                Some("CLOCKWISE_180") => Rotation::Clockwise180,
                Some("COUNTERCLOCKWISE_90") => Rotation::Counterclockwise90,
                _ => Rotation::None,
            },
            mirror: match data.string("mirror") {
                Some("FRONT_BACK") => Mirror::FrontBack,
                Some("LEFT_RIGHT") => Mirror::LeftRight,
                _ => Mirror::None,
            },
            mode: match data.string("mode") {
                Some("SAVE") => Mode::Save,
                Some("LOAD") => Mode::Load,
                Some("CORNER") => Mode::Corner,
                _ => Mode::Data,
            },
            ignore_entities: data.boolean("ignoreEntities").unwrap_or(true),
            strict: data.boolean("strict").unwrap_or(false),
            powered: data.boolean("powered").unwrap_or(false),
            show_air: data.boolean("showair").unwrap_or(false),
            show_box: data.boolean("showboundingbox").unwrap_or(true),
            integrity: data.number("integrity").unwrap_or(1.0) as f32,
            seed: data.get("seed").and_then(Tag::as_i64).unwrap_or(0),
        };
        entity.normalize();
        entity
    }

    fn normalize(&mut self) {
        self.name = template_id(&self.name).unwrap_or_default();
        limit_text(&mut self.metadata);
        limit_text(&mut self.author);
        self.offset = self.offset.clamp(IVec3::splat(-LIMIT), IVec3::splat(LIMIT));
        self.size = self.size.clamp(IVec3::ZERO, IVec3::splat(LIMIT));
        self.integrity = if self.integrity.is_finite() { self.integrity.clamp(0.0, 1.0) } else { 1.0 };
    }

    pub fn to_snbt(&self) -> String {
        Tag::Compound(self.save()).to_snbt()
    }

    pub fn from_snbt(s: &str) -> Option<Self> {
        let tag = crate::nbt::parse_saved(s, 4).ok()?;
        Some(Self::load(tag.as_compound()?))
    }

    /// Inclusive block bounds, including the origin after reflection.
    pub fn bounds(&self, cell: IVec3) -> Option<(IVec3, IVec3)> {
        if self.size.min_element() < 1 || self.size.max_element() > LIMIT {
            return None;
        }
        let first = cell.wrapping_add(self.offset);
        let last = first.wrapping_add(crate::commands::template::transform(
            self.size - IVec3::ONE,
            self.mirror,
            self.rotation,
        ));
        Some((first.min(last), first.max(last)))
    }
}

pub struct Nbt;

impl BlockEntityNbt for Nbt {
    fn id(&self, world: &World, p: IVec3) -> Option<&'static str> {
        world.structure_block(p).map(|_| "minecraft:structure_block")
    }

    fn save(&self, world: &World, p: IVec3) -> Compound {
        world.structure_block(p).map(Entity::save).unwrap_or_default()
    }

    fn load(&self, world: &mut World, p: IVec3, data: &Compound) {
        world.set_structure_block(p, Entity::load(data));
    }
}

#[derive(Debug)]
pub(super) struct Record {
    entity: Entity,
    /// An evicted chunk can have newer settings than the level file
    /// even if the block itself has not moved.
    changed: u64,
    serial: Serial,
}

#[derive(Default, Debug)]
pub(super) struct StructureBlocks {
    pub(super) map: BTreeMap<[i32; 3], Record>,
    edges: VecDeque<(IVec3, Serial, Entity)>,
    remote: Vec<Preview>,
}

impl World {
    fn structure_record_mut(&mut self, p: IVec3) -> Option<&mut Record> {
        let generation = self.save_generation().saturating_add(1);
        let record = self.structure_blocks.map.get_mut(&p.to_array())?;
        record.changed = generation;
        Some(record)
    }

    pub(super) fn track_structure_block(&mut self, p: IVec3, old: Block, new: Block) {
        if new.is_structure_block() {
            let mode = Mode::of(new);
            if old.is_structure_block()
                && let Some(record) = self.structure_record_mut(p)
            {
                record.entity.mode = mode;
                return;
            }
            let changed = self.save_generation().saturating_add(1);
            let entity = Entity { mode, ..Entity::default() };
            self.structure_blocks.map.insert(p.to_array(), Record { entity, changed, serial: Serial::default() });
        } else if old.is_structure_block() {
            self.structure_blocks.map.remove(&p.to_array());
        }
    }

    pub fn structure_block(&self, p: IVec3) -> Option<&Entity> {
        self.get_block(p).filter(|b| b.is_structure_block())?;
        Some(&self.structure_blocks.map.get(&p.to_array())?.entity)
    }

    pub fn structure_serial(&self, p: IVec3) -> Option<Serial> {
        self.structure_block(p)?;
        Some(self.structure_blocks.map.get(&p.to_array())?.serial)
    }

    pub fn set_structure_block(&mut self, p: IVec3, mut entity: Entity) -> bool {
        let Some(block) = self.get_block(p).filter(|b| b.is_structure_block()) else { return false };
        entity.normalize();
        if block != entity.mode.block() {
            self.set_block_flags(p, entity.mode.block(), super::redstone_order::flags::UPDATE_CLIENTS);
        }
        let Some(record) = self.structure_record_mut(p) else { return false };
        record.entity = entity;
        true
    }

    pub fn structure_author(&mut self, p: IVec3, name: &str) {
        if let Some(record) = self.structure_record_mut(p) {
            record.entity.author = name.chars().take(TEXT_LIMIT).collect();
            limit_text(&mut record.entity.author);
        }
    }

    /// A clone replaces the block entity even when both cells have the
    /// same mode. Invalidate outstanding edits and fired edges to the old one.
    pub(super) fn clone_structure_block(&mut self, p: IVec3, entity: Entity) {
        if self.set_structure_block(p, entity)
            && let Some(record) = self.structure_blocks.map.get_mut(&p.to_array())
        {
            record.serial = Serial::default();
        }
    }

    pub(super) fn structure_neighbor_changed(&mut self, p: IVec3) {
        if self.remote {
            return;
        }
        let power = self.redstone_power(p) > 0;
        let room = self.structure_blocks.edges.len() < 4096;
        let Some(record) = self.structure_record_mut(p) else { return };
        if power == record.entity.powered {
            return;
        }
        record.entity.powered = power;
        if power && room && record.entity.mode != Mode::Data && !record.entity.name.is_empty() {
            // A command can change the mode or name before the server
            // processes this pulse. Run the action the rising edge saw.
            let fired = (p, record.serial, record.entity.clone());
            self.structure_blocks.edges.push_back(fired);
        }
    }

    pub fn has_structure_edges(&self) -> bool {
        !self.structure_blocks.edges.is_empty()
    }

    pub(crate) fn take_structure_edges(&mut self) -> Vec<(IVec3, Serial, Entity)> {
        // Edges caused by loading a template wait for the next pass. Limit
        // the work of a clock triggering many large structures at once.
        let count = self.structure_blocks.edges.len().min(8);
        self.structure_blocks.edges.drain(..count).collect()
    }

    pub fn has_structure_blocks(&self) -> bool {
        !self.structure_blocks.map.is_empty()
    }

    pub fn structure_previews(&self, eye: DVec3) -> Vec<Preview> {
        if self.remote {
            return self.structure_blocks.remote.iter().copied().filter(|b| b.visible(eye)).collect();
        }
        let x = eye.x.floor() as i32;
        let from = [x.saturating_sub(RANGE), i32::MIN, i32::MIN];
        let to = [x.saturating_add(RANGE), i32::MAX, i32::MAX];
        self.structure_blocks
            .map
            .range(from..=to)
            .filter_map(|(p, r)| {
                let cell = IVec3::from_array(*p);
                let e = &r.entity;
                let show_air = match e.mode {
                    Mode::Save => e.show_air,
                    Mode::Load if e.show_box => false,
                    _ => return None,
                };
                let (lo, hi) = e.bounds(cell)?;
                let preview = Preview { cell, lo, hi, show_air };
                (preview.visible(eye) && self.get_block(cell) == Some(e.mode.block())).then_some(preview)
            })
            .take(MAX_BOXES)
            .collect()
    }

    pub fn structure_boxes_json(&self, eye: DVec3) -> Value {
        Value::Array(
            self.structure_previews(eye)
                .into_iter()
                .map(|b| json!([b.cell.to_array(), b.lo.to_array(), b.hi.to_array(), b.show_air]))
                .collect(),
        )
    }

    pub fn receive_structure_boxes(&mut self, data: &Value) {
        if !self.remote {
            return;
        }
        self.structure_blocks.remote = data
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_BOXES)
            .filter_map(|v| {
                let point = |i: usize| serde_json::from_value::<[i32; 3]>(v[i].clone()).ok().map(IVec3::from_array);
                let (cell, lo, hi) = (point(0)?, point(1)?, point(2)?);
                let span = hi.as_i64vec3() - lo.as_i64vec3();
                if span.min_element() < 0
                    || span.max_element() >= i64::from(LIMIT)
                    || [cell, lo, hi].iter().any(|p| p.as_i64vec3().abs().max_element() > 30_000_128)
                {
                    return None;
                }
                Some(Preview { cell, lo, hi, show_air: v[3].as_bool()? })
            })
            .collect();
    }

    pub fn structure_blocks_to_string(&self) -> String {
        let blocks: Vec<_> =
            self.structure_blocks.map.iter().map(|(p, r)| (p, r.entity.to_snbt(), r.changed)).collect();
        json!({"version": 1, "blocks": blocks}).to_string()
    }

    pub fn load_structure_blocks(&mut self, text: &str) {
        self.load_structures_after(text, 0);
    }

    pub(super) fn load_structures_after(&mut self, text: &str, after: u64) {
        let Ok(data) = serde_json::from_str::<Value>(text) else { return };
        if data["version"] != 1 {
            return;
        }
        for row in data["blocks"].as_array().into_iter().flatten() {
            let Ok(p) = serde_json::from_value::<[i32; 3]>(row[0].clone()) else { continue };
            let Some(changed) = row[2].as_u64() else { continue };
            if changed <= after || self.structure_blocks.map.get(&p).is_some_and(|r| r.changed > changed) {
                continue;
            }
            if let Some(entity) = row[1].as_str().and_then(Entity::from_snbt) {
                self.structure_blocks.map.insert(p, Record { entity, changed, serial: Serial::default() });
            }
        }
    }

    /// Only a saved chunk can hold an unloaded corner. Avoid generating
    /// hundreds of untouched chunks just to find two markers.
    fn load_corner_chunks(&mut self, cell: IVec3) {
        let low = chunk_of(IVec3::new(cell.x - 80, self.min_y(), cell.z - 80));
        let high = chunk_of(IVec3::new(cell.x + 80, self.max_y() - 1, cell.z + 80));
        for x in low.x..=high.x {
            for z in low.z..=high.z {
                for y in low.y..=high.y {
                    let c = IVec3::new(x, y, z);
                    if self.chunk_loaded(c) {
                        continue;
                    }
                    let corner = Mode::Corner.block();
                    if self.saved.get(&c).is_some_and(|d| d.contains(corner))
                        || self
                            .regions()
                            .and_then(|s| s.read(c))
                            .and_then(|r| r.blocks)
                            .is_some_and(|d| d.contains(corner))
                    {
                        self.load_chunk_now(c);
                    }
                }
            }
        }
    }

    pub(crate) fn detect_structure(&mut self, cell: IVec3) -> bool {
        let Some(mut save) = self.structure_block(cell).filter(|e| e.mode == Mode::Save).cloned() else { return false };
        self.load_corner_chunks(cell);
        let mut corners = self.structure_blocks.map.iter().filter_map(|(p, r)| {
            let p = IVec3::from_array(*p);
            (r.entity.mode == Mode::Corner
                && r.entity.name == save.name
                && cell.x.abs_diff(p.x) <= 80
                && cell.z.abs_diff(p.z) <= 80
                && self.get_block(p) == Some(Mode::Corner.block()))
            .then_some(p)
        });
        let Some(first) = corners.next() else { return false };
        let second = corners.next().unwrap_or(cell);
        let (lo, hi) = corners.fold((first.min(second), first.max(second)), |(lo, hi), p| (lo.min(p), hi.max(p)));
        save.offset = lo - cell + IVec3::ONE;
        save.size = hi - lo - IVec3::ONE;
        if save.size.min_element() < 1 || save.size.max_element() > LIMIT || save.offset.abs().max_element() > LIMIT {
            return false;
        }
        self.set_structure_block(cell, save)
    }
}
