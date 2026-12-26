//! Editable connectors, separate from the terrain generator's jigsaw libraries.
//! A new block starts rollable. Old template NBT without a joint instead
//! derives one from the facing (`StructureTemplate.getDefaultJointType`).

use std::collections::BTreeMap;

use glam::IVec3;
use serde_json::{Value, json};

use super::{World, block::Block, command_block::Serial, crafter};
use crate::nbt::{Compound, Tag};

pub const EMPTY: &str = "minecraft:empty";
pub const MAX_LEVELS: u8 = 20;
pub const ID_LENGTH: usize = 128;
pub const STATE_LENGTH: usize = 256;

/// Only trusted, already compiled-in feature definitions reach the live
/// feature interpreter. Inline pack references may name a configured
/// feature with an empty placement list, e.g. an oak with no modifiers.
#[derive(Clone, Copy)]
pub(crate) enum Feature {
    Placed(&'static [Value], &'static Value),
    Configured(&'static str),
}

impl Feature {
    pub fn read(value: &Value) -> Option<Self> {
        use super::java_feature;
        if let Some(name) = value.as_str() {
            let (steps, cfg) = java_feature::placed_named(crate::datapack::bare(name))?;
            if steps.iter().any(|m| {
                !matches!(
                    m["type"].as_str().map(crate::datapack::bare),
                    Some(
                        "block_predicate_filter"
                            | "random_chance"
                            | "rarity_filter"
                            | "offset"
                            | "environment_scan"
                            | "in_square"
                    )
                )
            }) {
                return None;
            }
            return Some(Self::Placed(steps, cfg));
        }
        if !value["placement"].as_array()?.is_empty() {
            return None;
        }
        let id = crate::datapack::bare(value["feature"].as_str()?);
        let (name, _) = java_feature::data().configured.get_key_value(id)?;
        Some(Self::Configured(name))
    }

    pub fn place(self, world: &mut World, at: IVec3) {
        match self {
            Self::Configured(name) => {
                world.place_feature(name, at);
            }
            Self::Placed(steps, cfg) => {
                let mut rng = super::structure::Rng(world.roll());
                world.growing_leaves(|world| {
                    let mut level = super::java_growth::Growing { world };
                    super::java_feature::run(steps, cfg, &mut level, &mut rng, at)
                });
            }
        }
    }
}

/// Identifiers used in the editor, saved NBT and pool files. Reject directory
/// components which could escape a world's generated-structure folder.
pub fn identifier(id: &str) -> Option<String> {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let ns = if ns.is_empty() { "minecraft" } else { ns };
    (!matches!(ns, "." | "..") && crate::resource_pack::stack::valid_location(ns, path)).then(|| format!("{ns}:{path}"))
}

const FIRST: u16 = Block::JIGSAW.0 - crafter::NORTH_UP as u16;

/// Jigsaws and crafters use the same FrontAndTop enumeration.
pub fn axes(block: Block) -> Option<(IVec3, IVec3)> {
    block.is_jigsaw().then(|| crafter::front_and_top((block.0 - FIRST) as u8))
}

pub(crate) fn oriented(front: IVec3, top: IVec3) -> Option<Block> {
    Some(Block(FIRST + u16::from(crafter::orientation_of(front, top)?)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joint {
    Rollable,
    Aligned,
}

impl Joint {
    pub fn name(self) -> &'static str {
        match self {
            Self::Rollable => "rollable",
            Self::Aligned => "aligned",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "rollable" => Some(Self::Rollable),
            "aligned" => Some(Self::Aligned),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entity {
    pub name: String,
    pub target: String,
    pub pool: String,
    pub final_state: String,
    pub joint: Joint,
    pub selection_priority: i32,
    pub placement_priority: i32,
}

impl Default for Entity {
    fn default() -> Self {
        Self {
            name: EMPTY.into(),
            target: EMPTY.into(),
            pool: EMPTY.into(),
            final_state: "minecraft:air".into(),
            joint: Joint::Rollable,
            selection_priority: 0,
            placement_priority: 0,
        }
    }
}

impl Entity {
    pub(crate) fn saved_bytes(&self) -> usize {
        self.name.len() + self.target.len() + self.pool.len() + self.final_state.len() + 32
    }

    pub fn load(data: &Compound, vertical: bool) -> Self {
        let id = |key| data.string(key).and_then(identifier).unwrap_or_else(|| EMPTY.into());
        Self {
            name: id("name"),
            target: id("target"),
            pool: id("pool"),
            final_state: data.string("final_state").unwrap_or("minecraft:air").into(),
            joint: data.string("joint").and_then(Joint::parse).unwrap_or(if vertical {
                Joint::Rollable
            } else {
                Joint::Aligned
            }),
            selection_priority: data.int("selection_priority").unwrap_or_default(),
            placement_priority: data.int("placement_priority").unwrap_or_default(),
        }
    }

    pub fn nbt(&self) -> Compound {
        let mut out = Compound::new();
        out.put("name", Tag::string(&self.name));
        out.put("target", Tag::string(&self.target));
        out.put("pool", Tag::string(&self.pool));
        out.put("final_state", Tag::string(&self.final_state));
        out.put("joint", Tag::string(self.joint.name()));
        out.put("selection_priority", Tag::Int(self.selection_priority));
        out.put("placement_priority", Tag::Int(self.placement_priority));
        out
    }

    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name, "target": self.target, "pool": self.pool,
            "final_state": self.final_state, "joint": self.joint.name(),
            "selection_priority": self.selection_priority, "placement_priority": self.placement_priority,
        })
    }

    /// A complete record, also used for edits. Reject malformed edits rather
    /// than applying defaults like the lenient NBT importer.
    pub fn from_json(data: &Value) -> Option<Self> {
        Some(Self {
            name: identifier(data["name"].as_str()?)?,
            target: identifier(data["target"].as_str()?)?,
            pool: identifier(data["pool"].as_str()?)?,
            final_state: data["final_state"].as_str()?.into(),
            joint: Joint::parse(data["joint"].as_str()?)?,
            selection_priority: i32::try_from(data["selection_priority"].as_i64()?).ok()?,
            placement_priority: i32::try_from(data["placement_priority"].as_i64()?).ok()?,
        })
    }
}

pub(crate) struct Nbt;

impl crate::commands::block_nbt::BlockEntityNbt for Nbt {
    fn id(&self, world: &World, p: IVec3) -> Option<&'static str> {
        world.get_block(p)?.is_jigsaw().then_some("minecraft:jigsaw")
    }

    fn save(&self, world: &World, p: IVec3) -> Compound {
        world.jigsaw_block(p).map_or_else(|| Entity::default().nbt(), Entity::nbt)
    }

    fn load(&self, world: &mut World, p: IVec3, data: &Compound) {
        if let Some((front, _)) = world.get_block(p).and_then(axes) {
            world.set_jigsaw(p, Entity::load(data, front.y != 0));
        }
    }
}

/// The generation of the next level save at placement or edit time. A
/// newer chunk record after a crash supersedes settings from the last
/// level save, even for a block that stayed in place.
#[derive(Debug)]
pub(super) struct Record {
    changed: u64,
    entity: Entity,
    // Session-local identity, distinct even for two placements in one tick.
    serial: Serial,
}

pub(super) type Blocks = BTreeMap<[i32; 3], Record>;

impl World {
    pub(super) fn track_jigsaw(&mut self, p: IVec3, old: Block, new: Block) {
        if old.is_jigsaw() != new.is_jigsaw() {
            if new.is_jigsaw() {
                let changed = self.save_generation().saturating_add(1);
                self.jigsaws
                    .insert(p.to_array(), Record { changed, entity: Entity::default(), serial: Serial::default() });
            } else {
                self.jigsaws.remove(&p.to_array());
            }
        }
    }

    pub fn jigsaw_block(&self, p: IVec3) -> Option<&Entity> {
        let record = self.jigsaws.get(&p.to_array())?;
        self.get_block(p)?.is_jigsaw().then_some(&record.entity)
    }

    pub fn jigsaw_serial(&self, p: IVec3) -> Option<Serial> {
        self.jigsaw_block(p)?;
        Some(self.jigsaws.get(&p.to_array())?.serial)
    }

    pub(super) fn clone_jigsaw(&mut self, p: IVec3, data: Entity) {
        if self.set_jigsaw(p, data)
            && let Some(record) = self.jigsaws.get_mut(&p.to_array())
        {
            record.serial = Serial::default();
        }
    }

    pub fn set_jigsaw(&mut self, p: IVec3, data: Entity) -> bool {
        if !self.get_block(p).is_some_and(Block::is_jigsaw) {
            return false;
        }
        let changed = self.save_generation().saturating_add(1);
        let serial = self.jigsaws.get(&p.to_array()).map(|r| r.serial).unwrap_or_default();
        self.jigsaws.insert(p.to_array(), Record { changed, entity: data, serial });
        true
    }

    pub fn has_jigsaws(&self) -> bool {
        !self.jigsaws.is_empty()
    }

    pub fn jigsaws_to_string(&self) -> String {
        let items: Vec<_> = self.jigsaws.iter().map(|(p, r)| json!([p, r.changed, r.entity.to_json()])).collect();
        Value::Array(items).to_string()
    }

    pub fn load_jigsaws(&mut self, text: &str) {
        self.load_jigsaws_after(text, None);
    }

    pub(super) fn load_jigsaws_after(&mut self, text: &str, after: Option<u64>) {
        let Ok(Value::Array(items)) = serde_json::from_str(text) else { return };
        for item in items {
            let Ok(p) = serde_json::from_value::<[i32; 3]>(item[0].clone()) else { continue };
            let Some(g) = item[1].as_u64() else { continue };
            if after.is_some_and(|old| g <= old) || self.jigsaws.get(&p).is_some_and(|r| r.changed > g) {
                continue;
            }
            if let Some(data) = Entity::from_json(&item[2]) {
                self.jigsaws.insert(p, Record { changed: g, entity: data, serial: Serial::default() });
            }
        }
    }
}

impl World {
    /// The unedited WORLD_SURFACE_WG first free height. Terrain-matching
    /// joins use this even when the player has built over the surface.
    pub(crate) fn jigsaw_surface(&self, x: i32, z: i32) -> i32 {
        if self.generator.end().is_some() {
            self.generator.column(x, z).height + 1
        } else {
            self.generator.structure_column(x, z).top(false) + 1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jigsaw_missing_nbt_joint_depends_on_the_front_but_new_blocks_are_rollable() {
        let mut data = Compound::new();
        data.put("name", Tag::string("exit"));
        data.put("target", Tag::string("demo:doorway"));
        data.put("pool", Tag::string("Bad ID"));
        let parsed = Entity::load(&data, false);
        assert_eq!(parsed.name, "minecraft:exit");
        assert_eq!(parsed.target, "demo:doorway");
        assert_eq!(parsed.pool, EMPTY);
        assert_eq!(parsed.joint, Joint::Aligned);
        assert_eq!(Entity::load(&data, true).joint, Joint::Rollable);
        assert_eq!(Entity::default().joint, Joint::Rollable);
        assert_eq!(Entity::load(&parsed.nbt(), true), parsed);
        assert_eq!(Entity::from_json(&parsed.to_json()), Some(parsed));
    }

    #[test]
    fn jigsaw_axes_match_the_registry_for_all_orientations() {
        let dir = |v| match v {
            IVec3::X => "east",
            IVec3::NEG_X => "west",
            IVec3::Y => "up",
            IVec3::NEG_Y => "down",
            IVec3::Z => "south",
            IVec3::NEG_Z => "north",
            _ => unreachable!(),
        };
        for id in FIRST..FIRST + crafter::ORIENTATIONS.len() as u16 {
            let block = Block(id);
            let (front, top) = axes(block).unwrap();
            assert_eq!(oriented(front, top), Some(block));
            let orientation = format!("{}_{}", dir(front), dir(top));
            assert_eq!(crate::commands::blocks::properties(block), [("orientation", orientation.as_str())]);
        }
        assert_eq!(axes(Block::AIR), None);
    }
}
