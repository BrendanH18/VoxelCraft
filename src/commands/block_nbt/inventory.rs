//! Java 26.4.1 inventory fields shared by block commands and templates.

use glam::IVec3;

use crate::commands::entity_nbt::{stack_from_tag, stack_tag};
use crate::inventory::Stack;
use crate::inventory::components::PotDecorations;
use crate::nbt::{Compound, Tag};
use crate::world::World;
use crate::world::block::Block;
use crate::world::brewing::{BREW_TICKS, BrewingStand, FUEL_USES};
use crate::world::command_edits::{Inventory, InventoryKind};
use crate::world::crafter::{self, Crafter};
use crate::world::furnace::{Furnace, FurnaceKind};
use crate::world::jukebox::{self, Jukebox};
use crate::world::utilities::campfire::Slots;
use crate::world::wood::entities::Bookshelf;

mod recipes;

pub(super) fn id(kind: InventoryKind) -> &'static str {
    match kind {
        InventoryKind::Furnace(FurnaceKind::Normal) => "minecraft:furnace",
        InventoryKind::Furnace(FurnaceKind::Blast) => "minecraft:blast_furnace",
        InventoryKind::Furnace(FurnaceKind::Smoker) => "minecraft:smoker",
        InventoryKind::Brewing => "minecraft:brewing_stand",
        InventoryKind::Jukebox => "minecraft:jukebox",
        InventoryKind::Shelf => "minecraft:shelf",
        InventoryKind::Bookshelf => "minecraft:chiseled_bookshelf",
        InventoryKind::Campfire => "minecraft:campfire",
        InventoryKind::Pot => "minecraft:decorated_pot",
        InventoryKind::Hopper => "minecraft:hopper",
        InventoryKind::Crafter => "minecraft:crafter",
    }
}

pub(super) fn write_items(out: &mut Compound, slots: &[Option<Stack>]) {
    let items = slots.iter().enumerate().filter_map(|(i, s)| {
        let mut tag = stack_tag(s.as_ref()?);
        tag.put("Slot", Tag::Byte(i as i8));
        Some(Tag::Compound(tag))
    });
    out.put("Items", Tag::List(items.collect()));
}

/// ContainerHelper.loadAllItems writes only valid entries into a fresh
/// list. ItemStackWithSlot defaults a missing Slot to zero. Never use the
/// slot number to grow the inventory or address the other half of a chest.
pub(super) fn read_items(data: &Compound, slots: &mut [Option<Stack>]) {
    for entry in data.list("Items").unwrap_or_default().iter().filter_map(Tag::as_compound) {
        let i = match entry.get("Slot") {
            None => 0,
            Some(tag) => match tag.as_i64().and_then(|n| usize::try_from(n).ok()) {
                Some(i) => i,
                None => continue,
            },
        };
        if let Some(slot) = slots.get_mut(i)
            && let Some(item) = stack_from_tag(entry)
        {
            *slot = Some(item);
        }
    }
}

fn items<const N: usize>(data: &Compound) -> [Option<Stack>; N] {
    let mut slots = [None; N];
    read_items(data, &mut slots);
    slots
}

const SIDES: [&str; 4] = ["back", "left", "right", "front"];

pub(super) fn save(inventory: &Inventory, block: Block, out: &mut Compound) {
    match inventory {
        Inventory::Furnace(f) => {
            write_items(out, &[f.input, f.fuel, f.output]);
            out.put("cooking_time_spent", Tag::Int(f.cook as i32));
            out.put("cooking_total_time", Tag::Int(f.cook_total as i32));
            out.put("lit_time_remaining", Tag::Int(f.lit as i32));
            out.put("lit_total_time", Tag::Int(f.lit_total as i32));
            out.put("speed_multiplier", Tag::Float(f.speed));
            out.put("RecipesUsed", Tag::Compound(recipes::save(f)));
        }
        Inventory::Brewing(b) => {
            write_items(out, &b.slots());
            out.put("BrewTime", Tag::Int(i32::from(b.brew_ticks)));
            out.put("Fuel", Tag::Int(i32::from(b.fuel_left)));
            out.put("total_brew_time", Tag::Int(i32::from(BREW_TICKS)));
            out.put("total_fuel", Tag::Int(i32::from(FUEL_USES)));
            out.put("speed_multiplier", Tag::Float(1.0));
        }
        Inventory::Jukebox(j) => {
            if let Some(record) = &j.record {
                out.put("RecordItem", Tag::Compound(stack_tag(record)));
            }
            if let Some(ticks) = j.playing {
                out.put("ticks_since_song_started", Tag::Long(ticks as i64));
            }
            if let Some(slot) = j.playlist {
                out.put("playlist_position", Tag::Int(slot));
            }
        }
        Inventory::Shelf(slots) => {
            write_items(out, slots);
            out.put("align_items_to_bottom", Tag::bool(false));
        }
        Inventory::Bookshelf(b) => {
            write_items(out, &b.books);
            out.put("last_interacted_slot", Tag::Int(b.last_slot.map_or(-1, i32::from)));
        }
        Inventory::Campfire(s) => {
            write_items(out, &s.items);
            out.put("CookingTimes", Tag::IntArray(s.progress.map(|t| t as i32).into()));
            out.put("CookingTotalTimes", Tag::IntArray(s.total.map(|t| t as i32).into()));
        }
        Inventory::Pot(sides, item) => {
            if let Some(item) = item {
                out.put("item", Tag::Compound(stack_tag(item)));
            }
            if *sides != PotDecorations::EMPTY {
                let mut sherds = Compound::new();
                for (key, side) in SIDES.into_iter().zip(&sides.sides) {
                    if let Some(s) = side {
                        let mut template = stack_tag(s);
                        template.remove("count");
                        sherds.put(key, Tag::Compound(template));
                    }
                }
                out.put("sherds", Tag::Compound(sherds));
            }
        }
        Inventory::Hopper(ticks) => {
            out.put("TransferCooldown", Tag::Int(*ticks as i32));
        }
        Inventory::Crafter(c) => {
            let disabled = (0..crafter::SLOTS).filter(|&i| c.disabled(i)).map(|i| i as i32);
            out.put("disabled_slots", Tag::IntArray(disabled.collect()));
            out.put("crafting_ticks_remaining", Tag::Int(i32::from(c.crafting_ticks)));
            // VoxelCraft keeps the trigger on the block state.
            out.put("triggered", Tag::Int(i32::from(crafter::decode(block).is_some_and(|s| s.triggered))));
        }
    }
}

fn nonnegative(data: &Compound, key: &str) -> u32 {
    data.int(key).unwrap_or(0).max(0) as u32
}

/// Mod operations also accept a JSON list for a native NBT int array.
fn numbers<'a>(data: &'a Compound, key: &str) -> impl Iterator<Item = i32> + 'a {
    let (ints, list): (&[i32], &[Tag]) = match data.get(key) {
        Some(Tag::IntArray(ints)) => (ints, &[]),
        Some(Tag::List(list)) => (&[], list),
        _ => (&[], &[]),
    };
    ints.iter().copied().chain(list.iter().map(|v| v.as_i32().unwrap_or(-1)))
}

fn sherds(data: &Compound) -> PotDecorations {
    let mut sides = PotDecorations::EMPTY;
    let Some(sherds) = data.compound("sherds") else { return sides };
    for (key, side) in SIDES.into_iter().zip(&mut sides.sides) {
        *side = match sherds.get(key) {
            Some(Tag::Compound(c)) => stack_from_tag(c).map(|s| Stack { count: 1, ..s }),
            Some(Tag::String(id)) => {
                crate::java_registry::item(id.trim_start_matches("minecraft:"), "").map(|item| Stack::new(item, 1))
            }
            _ => None,
        };
    }
    sides
}

pub(super) fn replace(
    world: &mut World,
    p: IVec3,
    kind: InventoryKind,
    data: &Compound,
    chest: &[Option<Stack>],
) -> bool {
    let next = match kind {
        InventoryKind::Furnace(kind) => {
            let [input, fuel, output] = items(data);
            Inventory::Furnace(Furnace {
                kind,
                input,
                fuel,
                output,
                cook: nonnegative(data, "cooking_time_spent"),
                cook_total: nonnegative(data, "cooking_total_time"),
                lit: nonnegative(data, "lit_time_remaining"),
                lit_total: nonnegative(data, "lit_total_time"),
                speed: data
                    .number("speed_multiplier")
                    .map(|v| v as f32)
                    .filter(|s| s.is_finite() && *s >= 0.0)
                    .unwrap_or(1.0),
                recipes_used: recipes::load(data, kind),
                carry: 0.0,
            })
        }
        InventoryKind::Brewing => {
            let ticks = nonnegative(data, "BrewTime").min(u32::from(BREW_TICKS)) as u16;
            let fuel = nonnegative(data, "Fuel").min(u32::from(FUEL_USES)) as u8;
            Inventory::Brewing(BrewingStand::from_inventory(items(data), ticks, fuel))
        }
        InventoryKind::Jukebox => {
            let record = data.compound("RecordItem").and_then(stack_from_tag);
            let playing =
                data.get("ticks_since_song_started").and_then(Tag::as_i64).and_then(|n| u64::try_from(n).ok()).filter(
                    |&ticks| record.and_then(|r| jukebox::song_of(r.item)).is_some_and(|(_, s)| !s.finished(ticks)),
                );
            return world.load_jukebox(
                p,
                Jukebox {
                    record,
                    playing,
                    playlist: data.int("playlist_position"),
                    listed: world.get_block(p).is_some_and(jukebox::playlist_mode),
                },
            );
        }
        InventoryKind::Shelf => Inventory::Shelf(items(data)),
        InventoryKind::Bookshelf => {
            let last_slot = data.int("last_interacted_slot").filter(|i| (0..6).contains(i)).map(|i| i as u8);
            Inventory::Bookshelf(Bookshelf { books: items(data), last_slot })
        }
        InventoryKind::Campfire => {
            let mut s = Slots { items: items(data), ..Slots::default() };
            for (key, slots) in [("CookingTimes", &mut s.progress), ("CookingTotalTimes", &mut s.total)] {
                for (slot, ticks) in slots.iter_mut().zip(numbers(data, key)) {
                    *slot = ticks.max(0) as u32;
                }
            }
            Inventory::Campfire(s)
        }
        InventoryKind::Pot => Inventory::Pot(sherds(data), data.compound("item").and_then(stack_from_tag)),
        InventoryKind::Hopper => Inventory::Hopper(u64::from(nonnegative(data, "TransferCooldown"))),
        InventoryKind::Crafter => {
            let mut c = Crafter {
                crafting_ticks: nonnegative(data, "crafting_ticks_remaining")
                    .min(u32::from(crafter::MAX_CRAFTING_TICKS)) as u8,
                disabled: 0,
            };
            for i in numbers(data, "disabled_slots") {
                if (0..crafter::SLOTS as i32).contains(&i) && chest.get(i as usize).is_some_and(Option::is_none) {
                    c.disabled |= 1 << i;
                }
            }
            Inventory::Crafter(c)
        }
    };
    if Inventory::capture(world, p).as_ref() == Some(&next) {
        return false;
    }
    next.restore(world, p);
    true
}
