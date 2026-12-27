//! Right-clicking this module's blocks (each block's `useItemOn` and
//! `useWithoutItem`), shared by every input path through
//! `session::interact`.

use glam::{DVec3, IVec3};

use super::{
    Campfire, Contents, anchor_charges, campfire, campfire_of, cauldron, cauldron_of, is_pot, potted, potted_plant,
    respawn_anchor,
};
use crate::entity::Entities;
use crate::inventory::{Inventory, Stack};
use crate::item::{Item, ToolKind};
use crate::player::Player;
use crate::rules::GameMode;
use crate::world::{World, block::Block};

/// What a use did, for adapters' sounds and the host's follow-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The block took the click but nothing changed (Java's `CONSUME`).
    Consumed,
    PotPlanted,
    PotEmptied,
    /// An item went into a decorated pot (`DECORATED_POT_INSERT`), which now
    /// holds this share of a full stack in hundredths (`pitchBend`).
    PotFilled {
        bend: u8,
    },
    /// A bucket or bottle traded with a cauldron (`fill`: into the cauldron).
    Cauldron {
        fill: bool,
        lava: bool,
        snow: bool,
        bottle: bool,
    },
    FoodPlaced,
    /// A campfire lit (v1.0 second gap round R16: by a fire charge when
    /// `charge`, else flint and steel).
    Lit {
        charge: bool,
    },
    Doused,
    AnchorCharged,
    /// An ender chest with room above it opens the player's ender inventory.
    EnderChest,
    /// A charged anchor in the Nether: the host sets the player's spawn.
    AnchorSpawn,
    /// A charged anchor outside the Nether: the block is gone and the host
    /// makes Java's power-5 fiery explosion there ([`World::take_anchor_blasts`]),
    /// whoever used it.
    AnchorExploded,
    /// A water cauldron removed dye or one banner pattern.
    Washed,
}

/// `RespawnAnchorBlock.isRespawnFuel`.
fn anchor_fuel(item: Option<Item>) -> bool {
    item == Some(Block::GLOWSTONE.into())
}

/// Whether the block at `pos` acts for `held` before the item's own use
/// (so buckets fill cauldrons instead of scooping the water inside).
pub fn takes_use(world: &World, pos: IVec3, held: Option<Item>) -> bool {
    let Some(b) = world.get_block(pos) else { return false };
    is_pot(b)
        || super::decorated_pot_of(b).is_some()
        || super::ender_chest_of(b).is_some()
        || super::cauldron::takes(b, held)
        || campfire_of(b).is_some_and(|c| {
            held.is_some_and(|i| {
                super::campfire::recipe(i).is_some()
                    || (c.lit
                        && crate::datapack::game_tags::item(crate::datapack::game_tags::ItemTag::DousesCampfires, i)
                            == Some(true))
            })
        })
        || anchor_charges(b).is_some_and(|c| (anchor_fuel(held) && c < 4) || c > 0)
}

/// Runs the block use at `pos` for the item in `slot`; `None` when the
/// block doesn't take it (placement and other item uses follow).
#[allow(clippy::too_many_arguments)]
pub fn use_block(
    world: &mut World,
    entities: &mut Entities,
    player: &Player,
    inventory: &mut Inventory,
    slot: usize,
    mode: GameMode,
    pos: IVec3,
    face: IVec3,
) -> Option<Effect> {
    use_block_in_hand(world, entities, player, inventory, slot, false, mode, pos, face)
}

/// The session swaps the hands while trying an off-hand use. The held
/// item is always in `slot`, but a separate result goes into the real grid.
#[allow(clippy::too_many_arguments)]
pub(crate) fn use_block_in_hand(
    world: &mut World,
    entities: &mut Entities,
    player: &Player,
    inventory: &mut Inventory,
    slot: usize,
    hands_swapped: bool,
    mode: GameMode,
    pos: IVec3,
    face: IVec3,
) -> Option<Effect> {
    let b = world.get_block(pos)?;
    let held = inventory.get(slot).map(|s| s.item);
    let creative = mode.is_creative();
    let take = |inventory: &mut Inventory| {
        if !creative {
            inventory.take_one(slot);
        }
    };
    if is_pot(b) {
        // `FlowerPotBlock.useItemOn`: a pottable plant goes into an empty
        // pot (a full one takes the click); anything else, or nothing,
        // takes the plant out (`useWithoutItem`).
        let planted = held.and_then(Item::block).and_then(potted);
        if let Some(full) = planted {
            if b != super::FLOWER_POT {
                return Some(Effect::Consumed);
            }
            world.set_block(pos, full);
            take(inventory);
            return Some(Effect::PotPlanted);
        }
        let plant = potted_plant(b)?;
        world.set_block(pos, super::FLOWER_POT);
        if inventory.add(plant, 1) != 0 {
            entities.throw(Stack::new(plant, 1), player.eye(), player.forward().as_dvec3());
        }
        return Some(Effect::PotEmptied);
    }
    if super::ender_chest_of(b).is_some() {
        return Some(if super::ender_chest_opens(world, pos) { Effect::EnderChest } else { Effect::Consumed });
    }
    if super::decorated_pot_of(b).is_some() {
        // `DecoratedPotBlock.useItemOn`: one of the held item goes in when
        // the pot is empty or holds less than a stack of the same; otherwise
        // (or empty-handed) it only wobbles.
        if let Some(stack) = inventory.get(slot)
            && world.decorated_pot_insert(pos, stack)
        {
            take(inventory);
            // v1.14 Track 8: the dust plume out of its neck.
            use crate::particles::{Burst, Kind, Request};
            let neck = pos.as_dvec3() + DVec3::new(0.5, 1.2, 0.5);
            world.particles.push(Request::Burst(Burst::sent(Kind::DustPlume, neck, 7, DVec3::ZERO, 0.0)));
            // v1.2 Track 6 (BLD-05b): `wobble(POSITIVE)`.
            world.wobble_pot(pos, super::pots::WOBBLE_POSITIVE);
            let bend = world
                .decorated_pot_item(pos)
                .map_or(0, |s| (u32::from(s.count) * 100 / u32::from(s.max().max(1))) as u8);
            return Some(Effect::PotFilled { bend });
        }
        // R16c: `useWithoutItem`'s `DECORATED_POT_INSERT_FAIL` (1, 1).
        world.block_cue_sound(pos, crate::event_cues::Cue::DecoratedPotInsertFail);
        // v1.2 Track 6 (BLD-05b): `wobble(NEGATIVE)`.
        world.wobble_pot(pos, super::pots::WOBBLE_NEGATIVE);
        return Some(Effect::Consumed);
    }
    if let Some(contents) = cauldron_of(b) {
        if let Some((next, stack)) = inventory.get(slot).and_then(|s| super::cauldron::wash_dyed(contents, s)) {
            world.set_block(pos, cauldron(next));
            inventory.slots[slot] = Some(stack);
            return Some(Effect::Washed);
        }
        if let Some(held) = inventory.get(slot)
            && let Some((next, cleaned)) = super::cauldron::wash_banner(contents, held)
        {
            // `ItemUtils.createFilledResult(held, player, cleaned, false)`.
            world.set_block(pos, cauldron(next));
            take(inventory);
            if inventory.get(slot).is_none() {
                *inventory.slot_mut(slot) = Some(cleaned);
            } else if let Some(other) = &mut inventory.offhand
                && other.stacks_with(&cleaned)
                && other.count < other.max()
            {
                // The other hand precedes the grid in `getSlotWithRemainingSpace`.
                other.count += 1;
            } else {
                // The selected hotbar slot can be the first (or only) free
                // slot. Creative adds a copy every time and discards overflow.
                if hands_swapped {
                    inventory.swap_offhand(slot);
                }
                let left = inventory.add_stack(cleaned);
                if hands_swapped {
                    inventory.swap_offhand(slot);
                }
                if left != 0 && !creative {
                    entities.throw(cleaned, player.eye(), player.forward().as_dvec3());
                }
            }
            return Some(Effect::Washed);
        }
        let item = held?;
        let (next, result) = super::cauldron::exchange(contents, item)?;
        world.set_block(pos, cauldron(next));
        crate::survival_items::exchange(inventory, slot, result, creative, entities, player);
        let fill = matches!(item, Item::WATER_BUCKET | Item::LAVA_BUCKET | Item::POWDER_SNOW_BUCKET)
            || item.as_potion().is_some();
        let kind = if fill { next } else { contents };
        return Some(Effect::Cauldron {
            fill,
            lava: kind == Contents::Lava,
            snow: matches!(kind, Contents::PowderSnow(_)),
            bottle: item == Item::GLASS_BOTTLE || item.as_potion().is_some(),
        });
    }
    if let Some(c) = campfire_of(b) {
        let item = held?;
        // `CampfireBlock.useItemOn`: food with a campfire recipe goes on.
        if super::campfire::recipe(item).is_some() {
            if world.campfire_place_food(pos, item) {
                take(inventory);
                return Some(Effect::FoodPlaced);
            }
            return Some(Effect::Consumed);
        }
        // `FlintAndSteelItem`/`FireChargeItem.useOn`: light a dry, unlit fire.
        if (item == Item::FLINT_AND_STEEL || item == Item::FIRE_CHARGE)
            && super::campfire::can_light(b)
            && super::campfire::accepts_igniter(b)
            && mode.can_build()
        {
            world.set_block(pos, campfire(Campfire { lit: true, ..c }));
            if !creative {
                if item == Item::FIRE_CHARGE {
                    inventory.take_one(slot);
                } else {
                    inventory.wear(slot, 1);
                }
            }
            return Some(Effect::Lit { charge: item == Item::FIRE_CHARGE });
        }
        // `CampfireBlock.useItemOn`: #douses_campfires (shovels by
        // default). Keep the game's existing underside restriction.
        if crate::datapack::game_tags::item_or(crate::datapack::game_tags::ItemTag::DousesCampfires, item, || {
            item.as_tool().is_some_and(|(kind, _)| kind == ToolKind::Shovel)
        }) && c.lit
            && face != IVec3::NEG_Y
            && mode.can_build()
        {
            world.douse_campfire(pos);
            if !creative {
                inventory.wear(slot, 1);
            }
            return Some(Effect::Doused);
        }
        return None;
    }
    if let Some(charges) = anchor_charges(b) {
        // `RespawnAnchorBlock.useItemOn`: glowstone adds a charge.
        if anchor_fuel(held) && charges < 4 {
            world.set_block(pos, respawn_anchor(charges + 1));
            take(inventory);
            return Some(Effect::AnchorCharged);
        }
        if charges == 0 {
            return None;
        }
        // `useWithoutItem`: only a charged anchor tests the level rule.
        if !world.generator.dimension.respawn_anchor_works() {
            world.set_block(pos, Block::AIR);
            world.utilities.anchor_blasts.push(pos);
            return Some(Effect::AnchorExploded);
        }
        return Some(Effect::AnchorSpawn);
    }
    None
}
