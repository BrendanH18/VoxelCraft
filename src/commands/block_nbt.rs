//! v1.5 Track 3: block entities as NBT, for `/data … block`, `/execute
//! store … block` and `/execute if data block`
//! (`BlockEntity.saveWithFullMetadata` and `loadWithComponents`).
//!
//! Each kind of block entity is a [`BlockEntityNbt`] in [`PROVIDERS`]; the
//! first that claims a position answers for it. Another kind joins by
//! implementing the trait and adding itself to the list (command blocks:
//! `Command`, `auto`, `powered`, `conditionMet`, `SuccessCount`,
//! `LastOutput`, `TrackOutput`).
//!
//! Chest-backed containers keep `Items` or a waiting `LootTable` and
//! `LootTableSeed`. They share `CustomName` and `lock` with furnaces and
//! brewing stands. Inventories also cover jukeboxes, shelves,
//! chiseled bookshelves, campfires and decorated pots.
//! Other supported fields include
//! signs' `front_text`, `back_text`, `is_waxed` and `allow_op_features`, and command blocks'
//! `Command`, `CustomName`, `SuccessCount`, `TrackOutput`, `LastOutput`,
//! `UpdateLastExecution`, `LastExecution`, `powered`, `auto` and
//! `conditionMet` (v1.5 integration), lecterns' `Book` and `Page`, and
//! (v1.13 Track 6) monster spawners' `SpawnData`. Banners, heads and
//! hives have providers even when their saved fields are empty.
//! Other block entities
//! answer "The target block is not a block entity".

use glam::IVec3;

use crate::color::DyeColor;
use crate::inventory::StackName;
use crate::inventory::extra::{Extra, ItemPredicate};
use crate::nbt::{Compound, Tag};
use crate::world::block::Block;
use crate::world::command_edits::{Inventory, InventoryKind};
use crate::world::wood::entities::SignText;
use crate::world::{self, World};

mod decorations;
mod hives;
mod inventory;

/// One kind of block entity, as `/data` sees it.
pub trait BlockEntityNbt: Sync {
    /// The block entity type's id (`minecraft:chest`) when this kind keeps
    /// the block entity at `p`.
    fn id(&self, world: &World, p: IVec3) -> Option<&'static str>;
    /// `saveWithoutMetadata`: the keys of this kind (no `id` or position).
    fn save(&self, world: &World, p: IVec3) -> Compound;
    /// `loadWithComponents` with the merged data; keys it doesn't know are
    /// ignored.
    fn load(&self, world: &mut World, p: IVec3, data: &Compound);
}

/// Every kind, in the order they are asked.
pub static PROVIDERS: &[&dyn BlockEntityNbt] = &[
    &Containers,
    &decorations::Banners,
    &decorations::Heads,
    &hives::Hives,
    &Signs,
    &CommandBlocks,
    &world::structure_block::Nbt,
    &world::jigsaw_block::Nbt,
    &super::books::Lecterns,
    &super::spawner_nbt::Spawners,
];

/// Only admit inline data for a block whose provider can load it. Keep
/// rejecting data on unsupported blocks before changing the world.
pub(super) fn accepts_input(block: Block) -> bool {
    Containers::accepts(block)
        || world::colour_blocks::banner::decode(block.0).is_some()
        || world::skulls::owns(block.0)
        || world::bees::hive(block).is_some()
        || world::wood::signs::sign(block).is_some()
        || world::command_block::owns(block.0)
        || block.is_structure_block()
        || world::workstations::is_lectern(block)
        || block == Block::SPAWNER
        || block.is_jigsaw()
}

/// Reject an unsupported lock before the command changes a block or
/// clears its contents. An invalid predicate must never become no lock.
pub(super) fn check_input(block: Block, data: &Compound) -> Result<(), String> {
    if world::kept::holder(block) == Some(world::kept::Holder::Container) {
        Containers::lock(data)?;
    }
    if block == Block::SPAWNER {
        super::spawner_nbt::wanted(data)?;
    }
    Ok(())
}

fn provider(world: &World, p: IVec3) -> Option<(&'static dyn BlockEntityNbt, &'static str)> {
    PROVIDERS.iter().find_map(|k| k.id(world, p).map(|id| (*k, id)))
}

/// `saveWithFullMetadata`: `id`, `x`, `y`, `z` and the kind's keys. `None`
/// where there is no block entity the game keeps.
pub fn block_data(world: &World, p: IVec3) -> Option<Compound> {
    let (kind, id) = provider(world, p)?;
    let mut out = kind.save(world, p);
    out.put("id", Tag::string(id));
    out.put("x", Tag::Int(p.x));
    out.put("y", Tag::Int(p.y));
    out.put("z", Tag::Int(p.z));
    Some(out)
}

/// Loads `data` into the block entity at `p`; `false` where there is none.
pub fn set_block_data(world: &mut World, p: IVec3, data: &Compound) -> bool {
    let Some((kind, _)) = provider(world, p) else { return false };
    kind.load(world, p, data);
    true
}

/// FallingBlockEntity loads TileEntityData over the block entity it just
/// placed. Each supplied field replaces the whole value, including lists.
pub(crate) fn load_fallen(world: &mut World, p: IVec3, data: &Compound) {
    let Some((kind, _)) = provider(world, p) else { return };
    let mut merged = kind.save(world, p);
    for (name, value) in data.iter() {
        merged.put(name, value.clone());
    }
    let before = world.lectern_at(p).copied();
    kind.load(world, p, &merged);
    if world.chest(p).is_some() || before != world.lectern_at(p).copied() {
        world.container_changed(p);
    }
}

impl super::Server<'_> {
    /// Command and template writes have the whole server available as
    /// the block entity loads. A following command must see frozen pages.
    pub(super) fn load_block_data(&mut self, level: usize, p: IVec3, data: &Compound) -> bool {
        let l = &mut self.levels[level];
        let before = l.world.lectern_at(p).copied();
        if !set_block_data(l.world, p, data) {
            return false;
        }
        if l.world.lectern_at(p).is_some() {
            let dimension = l.dimension;
            self.resolve_lectern_book(dimension, p);
        }
        let world = &mut *self.levels[level].world;
        if before != world.lectern_at(p).copied() {
            world.container_changed(p);
        }
        true
    }

    /// BlockInput.place compares the loaded data with the old contents,
    /// even for an identical block state. The container path compares its
    /// stored slots and pending table directly, without unpacking loot or
    /// serialising possibly large nested stacks.
    pub(super) fn place_block_data(&mut self, level: usize, p: IVec3, data: &Compound) -> bool {
        let world = &mut *self.levels[level].world;
        if world.get_block(p).is_some_and(Containers::accepts) {
            return Containers::replace(world, p, data);
        }
        let Some((kind, _)) = provider(world, p) else { return false };
        let before = kind.save(world, p);
        self.load_block_data(level, p, data);
        before != kind.save(self.levels[level].world, p)
    }
}

/// Inventories kept by the block, including machines with separate state.
pub struct Containers;

impl Containers {
    fn accepts(block: Block) -> bool {
        world::chest::is_chest(block) || InventoryKind::of(block).is_some()
    }
}

impl BlockEntityNbt for Containers {
    fn id(&self, world: &World, p: IVec3) -> Option<&'static str> {
        let block = world.get_block(p)?;
        if let Some(kind) = InventoryKind::of(block) {
            return Some(inventory::id(kind));
        }
        if !world::chest::is_chest(block) {
            return None;
        }
        let name = super::blocks::java_id(block);
        Some(match name {
            n if n.ends_with("shulker_box") => "minecraft:shulker_box",
            // Copper chests are `ChestBlockEntity`s.
            n if n.ends_with("copper_chest") || n == "chest" => "minecraft:chest",
            "trapped_chest" => "minecraft:trapped_chest",
            "barrel" => "minecraft:barrel",
            "dispenser" => "minecraft:dispenser",
            "dropper" => "minecraft:dropper",
            _ => "minecraft:chest",
        })
    }

    fn save(&self, world: &World, p: IVec3) -> Compound {
        let mut out = Compound::new();
        let Some(block) = world.get_block(p) else { return out };
        if let Some(inventory) = Inventory::capture(world, p) {
            inventory::save(&inventory, block, &mut out);
        }
        if world::kept::holder(block) != Some(world::kept::Holder::Container) {
            return out;
        }
        let kept = world.kept(p);
        if let Some(name) = kept.name.text() {
            out.put("CustomName", crate::text::to_tag(&name));
        }
        if let Some(lock) = kept.extra.and_then(|e| e.get().lock.as_ref()) {
            out.put("lock", super::stack_nbt::json_tag(&lock.to_json()));
        }
        if !world::chest::is_chest(block) {
            return out;
        }
        // v1.10 Track 7: `trySaveLootTable`: a table still to roll saves
        // as `LootTable` (and a seed other than 0 as `LootTableSeed`) in
        // place of the items.
        if let Some(loot) = world.container_loot(p) {
            out.put("LootTable", Tag::string(&loot.loot_table));
            if loot.seed != 0 {
                out.put("LootTableSeed", Tag::Long(loot.seed));
            }
            return out;
        }
        let n = world::chest::block_slots(block);
        let slots = world.block_chest(p).map_or(&[][..], |chest| &chest.slots[..n]);
        if !world::shulker_box::owns(block.0) || slots.iter().any(Option::is_some) {
            inventory::write_items(&mut out, slots);
        }
        out
    }

    fn load(&self, world: &mut World, p: IVec3, data: &Compound) {
        Self::replace(world, p, data);
    }
}

impl Containers {
    fn lock(data: &Compound) -> Result<Option<ItemPredicate>, String> {
        let Some(tag) = data.get("lock") else { return Ok(None) };
        let predicate = ItemPredicate::from_json(&super::stack_nbt::tag_json(tag))
            .map_err(|e| format!("Invalid container lock: {e}"))?;
        Ok((!predicate.is_empty()).then_some(predicate))
    }

    fn replace(world: &mut World, p: IVec3, data: &Compound) -> bool {
        let Some(block) = world.get_block(p) else { return false };
        let kind = InventoryKind::of(block);
        if world::kept::holder(block) != Some(world::kept::Holder::Container) {
            let Some(kind) = kind else { return false };
            return inventory::replace(world, p, kind, data, &[]);
        }
        let Ok(lock) = Self::lock(data) else { return false };
        let is_chest = world::chest::is_chest(block);
        // v1.10 Track 7: `tryLoadLootTable`: a `LootTable` replaces the
        // items, which stay empty until it rolls.
        let loot = data.string("LootTable").filter(|_| is_chest).and_then(|id| {
            let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
            crate::resource_pack::stack::valid_location(ns, path).then(|| crate::inventory::extra::ContainerLoot {
                loot_table: format!("{ns}:{path}"),
                seed: data.get("LootTableSeed").and_then(Tag::as_i64).unwrap_or(0),
            })
        });
        let name = data
            .get("CustomName")
            .and_then(crate::text::from_tag)
            .and_then(|name| StackName::styled(&name))
            .unwrap_or_default();
        let extra = Extra { lock, container_loot: loot, ..Extra::default() }.intern();
        let kept = world::kept::Kept { name, extra };
        let mut changed = world.kept(p) != kept;
        if changed {
            world.store_kept(p, kept);
            world.container_changed(p);
        }
        if !is_chest {
            return kind.is_some_and(|k| inventory::replace(world, p, k, data, &[])) || changed;
        }
        let mut slots = [None; world::chest::SLOTS];
        if !world.has_container_loot(p) {
            inventory::read_items(data, &mut slots[..world::chest::block_slots(block)]);
        }
        if let Some(kind) = kind {
            changed |= inventory::replace(world, p, kind, data, &slots);
        }
        if changed || world.block_chest(p).is_none_or(|old| old.slots != slots) {
            world.load_block_chest(p, slots);
            changed = true;
        }
        changed
    }
}

/// Signs and hanging signs.
pub struct Signs;

fn color_name(c: DyeColor) -> String {
    c.dye_name().trim_end_matches(" dye").replace(' ', "_")
}

fn text_tag(t: &SignText) -> Tag {
    let mut out = Compound::new();
    // Keep the authored component structure. A renderer's flattened runs
    // would turn root actions into inert children on the next /data merge.
    out.put("messages", Tag::List((0..4).map(|i| super::stack_nbt::json_tag(&t.message(i))).collect()));
    if let Some(filtered) = &t.filtered {
        out.put("filtered_messages", Tag::List(filtered.iter().map(super::stack_nbt::json_tag).collect()));
    }
    out.put("color", Tag::String(color_name(t.color)));
    out.put("has_glowing_text", Tag::bool(t.glowing));
    Tag::Compound(out)
}

/// Component flags are booleans in JSON and byte tags in NBT. Preserve
/// them across edits without changing numbers in arbitrary click payloads.
fn message_json(tag: &Tag) -> serde_json::Value {
    use serde_json::Value;
    fn flags(v: &mut Value) {
        match v {
            Value::Array(a) => a.iter_mut().for_each(flags),
            Value::Object(o) => {
                for key in ["bold", "italic", "underlined", "strikethrough", "obfuscated"] {
                    if let Some(n) = o.get(key).and_then(Value::as_i64) {
                        o.insert(key.into(), Value::Bool(n != 0));
                    }
                }
                for key in ["extra", "with", "separator"] {
                    if let Some(child) = o.get_mut(key) {
                        flags(child);
                    }
                }
            }
            _ => {}
        }
    }
    let mut value = super::stack_nbt::tag_json(tag);
    flags(&mut value);
    value
}

/// SignText.CODEC requires four messages. A malformed optional filtered
/// list is ignored independently of the raw messages.
fn text_from(tag: Option<&Compound>) -> SignText {
    let mut out = SignText::default();
    let Some(tag) = tag else { return out };
    let Some(messages) = tag.list("messages").filter(|list| list.len() == 4) else { return out };
    for (i, message) in messages.iter().enumerate() {
        if out.set_message(i, message_json(message)).is_none() {
            return SignText::default();
        }
    }
    if let Some(messages) = tag.list("filtered_messages").filter(|list| list.len() == 4) {
        out.set_filtered(std::array::from_fn(|i| message_json(&messages[i])));
    }
    if let Some(name) = tag.string("color")
        && let Some(c) = DyeColor::ALL.into_iter().find(|c| color_name(*c) == name)
    {
        out.color = c;
    }
    out.glowing = tag.boolean("has_glowing_text").unwrap_or(false);
    out
}

impl BlockEntityNbt for Signs {
    fn id(&self, world: &World, p: IVec3) -> Option<&'static str> {
        world.wood_entities().sign(p)?;
        let hanging = world.get_block(p).is_some_and(|b| super::blocks::java_id(b).contains("hanging_sign"));
        Some(if hanging { "minecraft:hanging_sign" } else { "minecraft:sign" })
    }

    fn save(&self, world: &World, p: IVec3) -> Compound {
        let mut out = Compound::new();
        if let Some(sign) = world.wood_entities().sign(p) {
            out.put("front_text", text_tag(&sign.front));
            out.put("back_text", text_tag(&sign.back));
            out.put("is_waxed", Tag::bool(sign.waxed));
            if sign.allow_op_features {
                out.put("allow_op_features", Tag::bool(true));
            }
        }
        out
    }

    fn load(&self, world: &mut World, p: IVec3, data: &Compound) {
        let Some(mut sign) = world.wood_entities().sign(p).cloned() else { return };
        sign.front = text_from(data.compound("front_text"));
        sign.back = text_from(data.compound("back_text"));
        sign.waxed = data.boolean("is_waxed").unwrap_or(false);
        sign.allow_op_features = data.boolean("allow_op_features").unwrap_or(false);
        if world.wood_entities().sign(p) != Some(&sign) {
            world.put_sign(p, sign);
        }
    }
}

/// v1.5 integration: command blocks (`CommandBlockEntity.saveAdditional`
/// and `loadAdditional`), through their saved form, which uses Java's tag
/// names. v1.6 Track 5: Java's `loadAdditional` sets `auto` through
/// `setAutomatic`, so turning it on schedules a run, and `setData`'s
/// `setChanged` tells comparators.
pub struct CommandBlocks;

impl BlockEntityNbt for CommandBlocks {
    fn id(&self, world: &World, p: IVec3) -> Option<&'static str> {
        world.command_block(p).map(|_| "minecraft:command_block")
    }

    fn save(&self, world: &World, p: IVec3) -> Compound {
        let Some(entity) = world.command_block(p) else { return Compound::new() };
        let serde_json::Value::Object(map) = entity.save() else { return Compound::new() };
        let mut out = Compound::new();
        Self::write_fields(&mut out, map);
        out
    }

    fn load(&self, world: &mut World, p: IVec3, data: &Compound) {
        let entity = crate::world::command_block::Entity::load(&Self::read_fields(data));
        world.load_command_block(p, &entity, false);
    }
}

impl CommandBlocks {
    /// Shared with the command block in a template's minecart.
    pub(super) fn write_fields(out: &mut Compound, map: serde_json::Map<String, serde_json::Value>) {
        for (key, value) in map {
            let tag = match value {
                serde_json::Value::Bool(b) => Tag::bool(b),
                serde_json::Value::String(s) => Tag::String(s),
                serde_json::Value::Number(n) if key == "LastExecution" => Tag::Long(n.as_i64().unwrap_or(-1)),
                serde_json::Value::Number(n) => Tag::Int(n.as_i64().and_then(|n| i32::try_from(n).ok()).unwrap_or(0)),
                _ if key == "CustomName" => super::stack_nbt::json_tag(&value),
                _ => continue,
            };
            out.put(key, tag);
        }
    }

    pub(super) fn read_fields(data: &Compound) -> serde_json::Value {
        let mut map = serde_json::Map::new();
        for (key, tag) in data.iter() {
            let value = match key {
                "CustomName" => super::stack_nbt::tag_json(tag),
                "Command" | "LastOutput" => match tag {
                    Tag::String(s) => serde_json::Value::from(s.clone()),
                    _ => continue,
                },
                "TrackOutput" | "UpdateLastExecution" | "powered" | "auto" | "conditionMet" => match tag.as_i64() {
                    Some(n) => serde_json::Value::from(n != 0),
                    None => continue,
                },
                "SuccessCount" | "LastExecution" => match tag.as_i64() {
                    Some(n) => serde_json::Value::from(n),
                    None => continue,
                },
                _ => continue,
            };
            map.insert(key.to_string(), value);
        }
        serde_json::Value::Object(map)
    }
}
