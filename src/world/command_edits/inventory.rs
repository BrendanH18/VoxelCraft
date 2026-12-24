//! The parts of an inventory outside the chest table. Both block NBT and
//! /clone take these snapshots without opening a menu, drawing loot or
//! treating a replacement as a player taking items.

use glam::IVec3;

use crate::inventory::Stack;
use crate::inventory::components::PotDecorations;
use crate::world::World;
use crate::world::block::Block;
use crate::world::brewing::BrewingStand;
use crate::world::crafter::{self, Crafter};
use crate::world::furnace::{self, Furnace, FurnaceKind};
use crate::world::jukebox::{self, Jukebox};
use crate::world::redstone_blocks::{self, Component};
use crate::world::utilities::{self, campfire::Slots};
use crate::world::wood::{bookshelf, entities::Bookshelf, shelves};

#[derive(Clone, Copy)]
pub(crate) enum InventoryKind {
    Furnace(FurnaceKind),
    Brewing,
    Jukebox,
    Shelf,
    Bookshelf,
    Campfire,
    Pot,
    Hopper,
    Crafter,
}

impl InventoryKind {
    /// Use the block itself. An empty pot, campfire or unloaded record
    /// need not have an entry in any of the sparse tables.
    pub(crate) fn of(block: Block) -> Option<Self> {
        if furnace::is_furnace(block) {
            Some(Self::Furnace(FurnaceKind::of(block)))
        } else if block.is_brewing_stand() {
            Some(Self::Brewing)
        } else if jukebox::is_jukebox(block) {
            Some(Self::Jukebox)
        } else if shelves::shelf(block).is_some() {
            Some(Self::Shelf)
        } else if bookshelf::shelf(block).is_some() {
            Some(Self::Bookshelf)
        } else if utilities::campfire_of(block).is_some() {
            Some(Self::Campfire)
        } else if utilities::decorated_pot_of(block).is_some() {
            Some(Self::Pot)
        } else if crafter::owns(block.0) {
            Some(Self::Crafter)
        } else if matches!(redstone_blocks::component(block), Some(Component::Hopper { .. })) {
            Some(Self::Hopper)
        } else {
            None
        }
    }
}

#[derive(Clone, PartialEq)]
pub(crate) enum Inventory {
    Furnace(Furnace),
    Brewing(BrewingStand),
    Jukebox(Jukebox),
    Shelf([Option<Stack>; 3]),
    Bookshelf(Bookshelf),
    Campfire(Slots),
    Pot(PotDecorations, Option<Stack>),
    // These two keep their items in the chest table.
    Hopper(u64),
    Crafter(Crafter),
}

impl Inventory {
    pub(crate) fn capture(world: &World, p: IVec3) -> Option<Self> {
        let block = world.get_block(p)?;
        Some(match InventoryKind::of(block)? {
            InventoryKind::Furnace(kind) => {
                let mut f = world.furnace(p).cloned().unwrap_or_default();
                f.kind = kind;
                f.carry = 0.0;
                Self::Furnace(f)
            }
            InventoryKind::Brewing => {
                let b = world.brewing_stand(p).copied().unwrap_or_default();
                Self::Brewing(BrewingStand::from_inventory(b.slots(), b.brew_ticks, b.fuel_left))
            }
            InventoryKind::Jukebox => Self::Jukebox(Jukebox {
                listed: jukebox::playlist_mode(block),
                ..world.jukebox(p).copied().unwrap_or_default()
            }),
            InventoryKind::Shelf => Self::Shelf(world.wood.shelf(p).copied().unwrap_or_default()),
            InventoryKind::Bookshelf => Self::Bookshelf(world.wood.bookshelf(p).copied().unwrap_or_default()),
            InventoryKind::Campfire => Self::Campfire(world.campfire_slots(p).copied().unwrap_or_default()),
            InventoryKind::Pot => Self::Pot(world.pot_decorations(p)?, world.decorated_pot_item(p)),
            InventoryKind::Hopper => Self::Hopper(world.automation.cooldown.get(&p).copied().unwrap_or(0)),
            InventoryKind::Crafter => Self::Crafter(world.crafter(p)?),
        })
    }

    /// Replace the whole inventory, including an empty one, in a single
    /// operation. The destination's facing and other state come from the
    /// placed block, which a template may have rotated or mirrored.
    pub(crate) fn restore(&self, world: &mut World, p: IVec3) {
        let Some(kind) = world.get_block(p).and_then(InventoryKind::of) else { return };
        match (self, kind) {
            (Self::Furnace(f), InventoryKind::Furnace(kind)) if f.kind == kind => {
                world.furnaces.insert(p, f.clone());
            }
            (Self::Brewing(b), InventoryKind::Brewing) => {
                world.brewing_stands.insert(p, *b);
            }
            (Self::Jukebox(j), InventoryKind::Jukebox) => world.load_jukebox(p, *j),
            (Self::Shelf(items), InventoryKind::Shelf) => world.load_shelf(p, *items),
            (Self::Bookshelf(books), InventoryKind::Bookshelf) => world.load_bookshelf(p, *books),
            (Self::Campfire(slots), InventoryKind::Campfire) => {
                if slots.is_empty() {
                    world.utilities.campfires.remove(&p);
                } else {
                    world.utilities.campfires.insert(p, *slots);
                }
            }
            (Self::Pot(sides, item), InventoryKind::Pot) => {
                world.set_pot_decorations(p, *sides);
                if let Some(stack) = item {
                    world.utilities.decorated.insert(p, *stack);
                } else {
                    world.utilities.decorated.remove(&p);
                }
            }
            (Self::Hopper(0), InventoryKind::Hopper) => {
                world.automation.cooldown.remove(&p);
            }
            (Self::Hopper(ticks), InventoryKind::Hopper) => {
                world.automation.cooldown.insert(p, *ticks);
            }
            (Self::Crafter(c), InventoryKind::Crafter) => world.load_crafter(p, *c),
            _ => return,
        }
        world.container_changed(p);
    }

    pub(super) fn saved_bytes(&self) -> usize {
        let slots = |items: &[Option<Stack>]| {
            items.iter().flatten().map(|s| crate::inventory::stack_to_string(Some(*s)).len()).sum::<usize>()
        };
        match self {
            Self::Furnace(f) => f.serialize().len(),
            Self::Brewing(b) => b.serialize().len(),
            Self::Jukebox(j) => slots(&[j.record]),
            Self::Shelf(items) => slots(items),
            Self::Bookshelf(b) => slots(&b.books),
            Self::Campfire(s) => slots(&s.items),
            Self::Pot(sides, item) => slots(&sides.sides) + slots(&[*item]),
            Self::Hopper(_) | Self::Crafter(_) => 0,
        }
    }
}
