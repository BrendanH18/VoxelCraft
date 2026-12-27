//! Shared fluid-bucket and bottle execution; presentation stays in the client.
//! Reference: Java 26.3 `BucketItem`, `MobBucketItem`, `BottleItem` and
//! `ServerPlayerGameMode.useItemOn`; see tests/fixtures/java/26.3/README.md.
use glam::{DVec3, IVec3};

use crate::{
    content::interaction::{block_use_precedes_item, skips_block_use},
    entity::Entities,
    inventory::Inventory,
    item::Item,
    player::Player,
    potion::Potion,
    rules::GameMode,
    world::{World, block::Block, waterlog},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Filled {
        at: IVec3,
        fluid: Block,
    },
    Poured {
        at: IVec3,
        fluid: Block,
    },
    /// A fish bucket's water and creature were released (`BUCKET_EMPTY_FISH`;
    /// v1.0 second gap round R16: the bucket, for its own empty sound).
    Released {
        at: IVec3,
        bucket: Item,
    },
    Evaporated {
        at: IVec3,
    },
    BottleFilled {
        at: IVec3,
    },
    Creature,
}

/// One right-click with a held item after entity interactions have declined it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// The held item is not a bucket or bottle.
    NotHeld,
    /// The targeted block's own use acts first; the caller performs it.
    Block(IVec3),
    /// `BucketItem.use`/`BottleItem.use` ran; `None` is PASS or FAIL.
    Item(Option<Effect>),
}

pub fn handles(item: Item) -> bool {
    matches!(
        item,
        Item::BUCKET | Item::WATER_BUCKET | Item::LAVA_BUCKET | Item::POWDER_SNOW_BUCKET | Item::GLASS_BOTTLE
    ) || crate::entity::aquatic::bucket_kind(item).is_some()
        || item == crate::entity::sulfur_cube::BUCKET
}

/// The shared input priority for buckets and bottles. Every adapter runs its
/// entity interactions (animal use, milking, mounting, carts) first, then this:
/// Java's block use (doors, levers, buttons, a full composter, containers)
/// precedes `Item.use` unless the player sneaks, then the bucket or bottle acts.
#[allow(clippy::too_many_arguments)]
pub fn use_held(
    player: &Player,
    inventory: &mut Inventory,
    slot: usize,
    mode: GameMode,
    sneaking: bool,
    world: &mut World,
    entities: &mut Entities,
    reach: f64,
) -> Use {
    let Some(held) = inventory.get(slot).map(|stack| stack.item).filter(|&item| handles(item)) else {
        return Use::NotHeld;
    };
    let skipped = skips_block_use(inventory, slot, sneaking);
    if let Some((pos, _)) = world.raycast(player.eye(), player.forward().as_dvec3(), reach)
        && block_use_precedes_item(world, pos, Some(held), skipped, (player.eye(), player.forward().as_dvec3()))
    {
        return Use::Block(pos);
    }
    Use::Item(use_bucket(player, inventory, slot, mode, world, entities, reach))
}

/// Execute one bucket or bottle use (`Item.use`). Spectators cannot use items;
/// Adventure players may capture creatures and fill bottles, but
/// `BucketItem.use` fails without `Player.mayUseItemAt` (`Abilities.mayBuild`).
pub fn use_bucket(
    player: &Player,
    inventory: &mut Inventory,
    slot: usize,
    mode: GameMode,
    world: &mut World,
    entities: &mut Entities,
    reach: f64,
) -> Option<Effect> {
    if !mode.can_interact() {
        return None;
    }
    let eye = player.eye();
    let dir = player.forward().as_dvec3();
    if entities.capture_water_creature(world, inventory, slot, mode.is_creative(), eye, dir, reach) {
        return Some(Effect::Creature);
    }
    use_item(player, inventory, slot, mode, world, entities, reach)
}

/// The session has already tried the picked entity. The usually longer
/// block ray for filling and pouring must never pick a creature again.
pub(crate) fn use_item(
    player: &Player,
    inventory: &mut Inventory,
    slot: usize,
    mode: GameMode,
    world: &mut World,
    entities: &mut Entities,
    reach: f64,
) -> Option<Effect> {
    let stack = inventory.get(slot)?;
    let held = stack.item;
    let creative = mode.is_creative();
    let eye = player.eye();
    let dir = player.forward().as_dvec3();
    let creature = crate::entity::aquatic::bucket_kind(held).is_some();
    if held != Item::GLASS_BOTTLE && !(mode.can_build() || mode == GameMode::Adventure) {
        return None;
    }
    // v1.1 Track 5: `Player.mayUseItemAt`: without `mayBuild`, the block hit
    // must match the bucket's `can_place_on` (the powder snow bucket's
    // `useOn` has `ItemStack.useOn`'s same test).
    let adventure = !mode.can_build();
    let may_use = |world: &World, at: IVec3| {
        !adventure || stack.extra.and_then(|e| e.can_place_on.clone()).is_some_and(|p| p.test_at(world, at))
    };
    match held {
        Item::GLASS_BOTTLE => {
            // BottleItem.use checks nearby breath before tracing for water.
            // Both use ItemUtils.createFilledResult, including the last bottle.
            if entities.collect_dragon_breath(player.pos, player.collision_shape()) {
                super::exchange(inventory, slot, Item::DRAGON_BREATH, creative, entities, player);
                return Some(Effect::BottleFilled { at: player.pos.floor().as_ivec3() });
            }
            // Any water source fills it, including a waterlogged block.
            let (at, _) = world.raycast_sources(eye, dir, reach)?;
            if !may_interact(world, at) || !waterlog::holds_source(world.get_block(at)?) {
                return None;
            }
            super::exchange(inventory, slot, Item::potion(Potion::WATER), creative, entities, player);
            Some(Effect::BottleFilled { at })
        }
        Item::BUCKET => {
            let (at, _) = world.raycast_sources(eye, dir, reach)?;
            if !may_interact(world, at) || !may_use(world, at) {
                return None;
            }
            let (result, fluid) = pick_up_by(world, at, creative)?;
            super::exchange(inventory, slot, result, creative, entities, player);
            Some(Effect::Filled { at, fluid })
        }
        Item::POWDER_SNOW_BUCKET => {
            let (hit, normal) = world.raycast(eye, dir, reach)?;
            // `ServerGamePacketListenerImpl.handleUseItemOn` refuses a use
            // on a block outside `mayInteract`.
            if !may_interact(world, hit) || !may_use(world, hit) {
                return None;
            }
            let old = world.get_block(hit)?;
            let at = if old.is_replaceable() { hit } else { hit + normal };
            if at.y < world.min_y() || at.y >= world.max_y() || !world.get_block(at)?.is_replaceable() {
                return None;
            }
            world.set_block(at, crate::world::scaffolding::POWDER_SNOW);
            if !creative {
                super::exchange(inventory, slot, Item::BUCKET, false, entities, player);
            }
            Some(Effect::Poured { at, fluid: crate::world::scaffolding::POWDER_SNOW })
        }
        Item::WATER_BUCKET | Item::LAVA_BUCKET => {
            let fluid = if held == Item::WATER_BUCKET { Block::WATER } else { Block::LAVA };
            let effect = pour(world, player, reach, fluid, creative, &may_use)?;
            // Creative keeps its filled bucket and does not receive an empty one.
            if !creative {
                super::exchange(inventory, slot, Item::BUCKET, false, entities, player);
            }
            Some(effect)
        }
        // v0.16 Track D: `MobBucketItem` with no fluid (`Fluids.EMPTY`):
        // the cube comes out on the clicked face, fluids ignored.
        crate::entity::sulfur_cube::BUCKET => {
            let (hit, normal) = world.raycast(eye, dir, reach)?;
            if !may_interact(world, hit) || !may_use(world, hit) {
                return None;
            }
            let at = hit + normal;
            if at.y < world.min_y() || at.y >= world.max_y() {
                return None;
            }
            entities.release_mob_bucket(world, stack, at.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
            if !creative {
                super::exchange(inventory, slot, Item::BUCKET, false, entities, player);
            }
            Some(Effect::Released { at, bucket: held })
        }
        _ if creature => {
            let effect = pour(world, player, reach, Block::WATER, creative, &may_use)?;
            let (at, evaporated) = match effect {
                Effect::Poured { at, .. } => (at, false),
                Effect::Evaporated { at } => (at, true),
                _ => unreachable!("pouring only reports poured or evaporated fluid"),
            };
            // `MobBucketItem.checkExtraContent` spawns even where the water evaporated.
            entities.release_mob_bucket(world, stack, at.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
            if !creative {
                super::exchange(inventory, slot, Item::BUCKET, false, entities, player);
            }
            // `BucketItem.emptyContents` plays the empty sound only when the water stays.
            Some(if evaporated { effect } else { Effect::Released { at, bucket: held } })
        }
        _ => None,
    }
}

/// v1.0 second gap round R15: `Level.mayInteract` for a player, which
/// `BucketItem.use` and `BottleItem.use` check at the block they hit.
/// Single player has no spawn protection (`MinecraftServer
/// .isUnderSpawnProtection` is false; only the dedicated server overrides
/// it), so only the world border refuses (v1.7 Track 5: the level's own).
pub fn may_interact(world: &World, at: IVec3) -> bool {
    world.border.contains_block(at)
}

/// `BucketPickup.pickupBlock` for the block at `at`: a water or lava source
/// becomes air (`LiquidBlock`), a waterlogged block gives up its water
/// (`SimpleWaterloggedBlock`). Returns the filled bucket and the fluid taken.
/// Kelp, seagrass and flowing fluid can't be picked up.
pub fn pick_up(world: &mut World, at: IVec3) -> Option<(Item, Block)> {
    pick_up_by(world, at, false)
}

fn pick_up_by(world: &mut World, at: IVec3, creative: bool) -> Option<(Item, Block)> {
    match world.get_block(at)? {
        crate::world::scaffolding::POWDER_SNOW => {
            world.set_block(at, Block::AIR);
            Some((Item::POWDER_SNOW_BUCKET, crate::world::scaffolding::POWDER_SNOW))
        }
        // `BubbleColumnBlock.pickupBlock` empties the cell like a source.
        b if b == Block::WATER || crate::world::bubble::is_column(b) => {
            world.set_block(at, Block::AIR);
            Some((Item::WATER_BUCKET, Block::WATER))
        }
        Block::LAVA => {
            world.set_block(at, Block::AIR);
            Some((Item::LAVA_BUCKET, Block::LAVA))
        }
        b if waterlog::wet(b.0) && world.drain_waterlogged_by(at, creative) => Some((Item::WATER_BUCKET, Block::WATER)),
        _ => None,
    }
}

/// `BucketItem.use` with a raycast that ignores fluids (`ClipContext.Fluid.NONE`).
fn pour(
    world: &mut World,
    player: &Player,
    reach: f64,
    fluid: Block,
    creative: bool,
    may_use: &dyn Fn(&World, IVec3) -> bool,
) -> Option<Effect> {
    let (hit, normal) = world.raycast(player.eye(), player.forward().as_dvec3(), reach)?;
    if !may_interact(world, hit) || !may_use(world, hit) {
        return None;
    }
    empty_contents_by(world, hit, normal, fluid, player.sneaking, creative)
}

/// Java `BucketItem.use` target choice and `emptyContents` for a block hit
/// at `hit` through the face `normal`. Water goes into the hit block itself
/// when it is a `LiquidBlockContainer` (a waterloggable block, kelp or
/// seagrass); otherwise into the cell on the hit face. A first choice that
/// can't take the fluid (or a sneaking click on one that could) retries the
/// hit face.
pub fn empty_contents(world: &mut World, hit: IVec3, normal: IVec3, fluid: Block, sneaking: bool) -> Option<Effect> {
    empty_contents_by(world, hit, normal, fluid, sneaking, false)
}

fn empty_contents_by(
    world: &mut World,
    hit: IVec3,
    normal: IVec3,
    fluid: Block,
    sneaking: bool,
    creative: bool,
) -> Option<Effect> {
    let first =
        if fluid == Block::WATER && waterlog::liquid_container(world.get_block(hit)?) { hit } else { hit + normal };
    empty_at_by(world, first, fluid, Some((hit + normal, sneaking)), creative)
}

/// Java `BucketItem.emptyContents` at `at`. `retry` is the hit-face cell
/// and whether the player sneaks, for a player's click (`hitResult`); a
/// dispenser passes `None`.
///
/// The fluid goes in when the cell is air, or when it can take it (a
/// non-solid or replaceable block, or water into a waterloggable block)
/// and the player isn't sneaking. Water evaporates in the Nether, fills a
/// waterloggable block (`placeLiquid`; a full one, kelp and seagrass take
/// the bucket without change), and otherwise replaces the block, which
/// drops its loot first.
pub fn empty_at(world: &mut World, at: IVec3, fluid: Block, retry: Option<(IVec3, bool)>) -> Option<Effect> {
    empty_at_by(world, at, fluid, retry, false)
}

fn empty_at_by(
    world: &mut World,
    at: IVec3,
    fluid: Block,
    retry: Option<(IVec3, bool)>,
    creative: bool,
) -> Option<Effect> {
    let water = fluid == Block::WATER;
    let old = world.get_block(at)?;
    let may_replace = old.fluid_replaceable();
    // `canPlaceLiquid`: a waterloggable block takes water, wet or dry (a wet
    // one's `placeLiquid` then changes nothing, and the bucket still empties,
    // as in Java); kelp and seagrass take nothing.
    // `BarrierBlock.canPlaceLiquid` requires a Creative player. A
    // dispenser has no player, and a failed click retries on the face.
    let place_liquid = may_replace || (water && old.waterloggable() && (!old.is_barrier() || creative));
    let sneaking = retry.is_some_and(|(_, sneaking)| sneaking);
    if !(old == Block::AIR || (place_liquid && !sneaking)) {
        return match retry {
            Some((face, _)) => empty_at_by(world, face, fluid, None, creative),
            None => None,
        };
    }
    if water && world.generator.dimension.water_evaporates() {
        world.particles.push(crate::particles::evaporation(at));
        return Some(Effect::Evaporated { at });
    }
    if water && waterlog::liquid_container(old) {
        world.fill_waterlogged_by(at, creative);
        return Some(Effect::Poured { at, fluid });
    }
    let destroyed = may_replace && old != Block::AIR && !old.is_fluid();
    if destroyed {
        // `Level.destroyBlock(pos, true)`: the replaced block drops its loot.
        world.spill_block(at, old);
    }
    world.set_block(at, fluid);
    // v1.0 R15b (AUT-01b): and posts `block_destroy` (no entity).
    if destroyed {
        world.post_destroyed(at, old);
    }
    Some(Effect::Poured { at, fluid })
}
