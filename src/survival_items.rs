//! Shared everyday item actions for desktop, controller and device-free players.
pub mod bucket;
use crate::{
    entity::{Entities, PlayerId, targets::Key},
    inventory::{Inventory, OFFHAND, Stack},
    item::Item,
    player::Player,
    world::{Crosshair, World},
};

/// The same held-armor validation and transaction for every player adapter.
pub fn equip_armor(
    player: &Player,
    inventory: &mut Inventory,
    slot: usize,
    mode: crate::rules::GameMode,
    world: &World,
) -> bool {
    let hit =
        world.raycast_outline(player.eye(), player.forward().as_dvec3(), mode.block_reach(), None).map(|(hit, _)| hit);
    equip_armor_at(inventory, slot, mode, world, hit, player.sneaking)
}

pub(crate) fn equip_armor_at(
    inventory: &mut Inventory,
    slot: usize,
    mode: crate::rules::GameMode,
    world: &World,
    hit: Option<crate::world::BlockHit>,
    sneaking: bool,
) -> bool {
    if !mode.can_interact() || inventory.get(slot).is_none_or(|s| s.equip_piece().is_none()) {
        return false;
    }
    // Only a block the player could actually use (Java's block interaction
    // range) takes the click instead of the armor.
    if hit.is_some_and(|hit| {
        crate::content::interaction::block_use_precedes_hit(
            world,
            hit,
            inventory.get(slot),
            crate::content::interaction::skips_block_use(inventory, slot, sneaking),
        )
    }) {
        return false;
    }
    inventory.equip_in_mode(slot, mode.is_creative())
}

/// Java's independent block and entity interaction ranges.
#[derive(Clone, Copy, Debug)]
pub struct Reach {
    pub block: f64,
    pub entity: f64,
}

impl Reach {
    fn targets(self, player: &Player, world: &World, entities: &Entities) -> Targets {
        let (eye, dir) = (player.eye(), player.forward().as_dvec3());
        let ray = world.crosshair(eye, dir, self.block, self.entity, None);
        Targets::pick(player, entities, ray)
    }
}

/// Reuse the same pick for an item's effects and the events they produce.
#[derive(Clone, Copy)]
pub(crate) struct Targets {
    pub ray: Crosshair,
    pub picked: Option<Key>,
}

impl Targets {
    pub fn pick(player: &Player, entities: &Entities, ray: Crosshair) -> Self {
        let (eye, dir) = (player.eye(), player.forward().as_dvec3());
        let mob = entities.raycast(eye, dir, ray.entity_reach).map(|(i, _)| i);
        Self { ray, picked: entities.mob_or_cart(eye, dir, ray.entity_reach, mob) }
    }

    pub fn mob(self) -> Option<usize> {
        match self.picked {
            Some(Key::Mob(i)) => Some(i),
            _ => None,
        }
    }
}

/// Who uses which held stack: the player, their inventory slot, whether
/// Creative spares the item, and the id that owns leads, bobbers and projectiles.
pub struct ItemUse<'a> {
    pub player: &'a Player,
    pub inventory: &'a mut Inventory,
    pub slot: usize,
    pub creative: bool,
    pub owner: PlayerId,
    /// v1.11: the block under the crosshair takes no use (spawn
    /// protection; [`crate::session::interact::UseContext::spare_block`]):
    /// no fence knot is tied there.
    pub spare_block: bool,
}

/// Fence knots, leads, name tags and animal feeding/taming/sitting under the crosshair.
/// Every input path (desktop, controller, LAN, CLI agent) runs this before mounting, so
/// a carrot breeds a saddled pig and a name tag names a tamed horse instead of seating you.
pub fn use_animal_target(item_use: ItemUse<'_>, world: &World, entities: &mut Entities, reach: Reach) -> bool {
    let targets = reach.targets(item_use.player, world, entities);
    let sneaking = item_use.player.sneaking;
    use_animal_at(item_use, world, entities, targets, sneaking, false)
}

/// A session supplies the sneak input for this click, which can precede
/// the player's next movement tick.
pub(crate) fn use_animal_at(
    item_use: ItemUse<'_>,
    world: &World,
    entities: &mut Entities,
    targets: Targets,
    sneaking: bool,
    hands_swapped: bool,
) -> bool {
    let ItemUse { player, inventory, slot, creative, owner, spare_block } = item_use;
    let held = inventory.get(slot);
    if !spare_block
        && targets.picked.is_none()
        && let Some(p) = targets.ray.block.map(|h| h.cell)
        && world.get_block(p).is_some_and(crate::entity::leash::fence)
        // `FenceBlock.useWithoutItem` is the block's own use; a lead's is the
        // item's, and a knot already there is an entity.
        && (entities.has_fence_knot(p)
            || held.is_some_and(|s| s.item == Item::LEAD)
            || !crate::content::interaction::skips_block_use(inventory, slot, sneaking))
        && entities.use_fence_knot_by(owner, player.pos + glam::DVec3::Y * 0.9, sneaking, p)
    {
        return true;
    }
    let Some(index) = targets.mob() else { return false };
    // v1.0 Track 6: `Entity.interact`'s leash rules come before the mob's
    // own use: a sneaking player ties their mobs and boats to it, and
    // shears cut every lead on it.
    if let Some(cut) = entities.transfer_or_cut_leads(index, owner, held, sneaking) {
        if cut && !creative {
            inventory.wear(slot, 1);
        }
        return true;
    }
    // v1.2 Track 6 (FOO-04c): then `Mob.attemptToShearEquipment` on mounts.
    if held.is_some_and(|s| s.item == Item::SHEARS) && entities.shear_mount_gear(index, owner, sneaking, creative) {
        if !creative {
            inventory.wear(slot, 1);
        }
        return true;
    }
    if held.is_some_and(|s| entities.feed_tadpole(index, s.item, world)) {
        if !creative {
            inventory.take_one(slot);
        }
        return true;
    }
    if let Some(action) = held.and_then(|s| entities.use_mooshroom_with(index, s)) {
        // R16b: a bucket on a mooshroom is a cow's milking (`COW_MILK`).
        if held.is_some_and(|s| s.item == Item::BUCKET) {
            entities.play_cue_at(crate::event_cues::Cue::CowMilk, player.pos + glam::DVec3::Y);
        }
        match action {
            crate::entity::mooshroom::Use::Exchange(stack) => {
                let hand = HeldSlot { inventory, slot, hands_swapped };
                // MushroomCow disables Creative duplicate suppression for
                // stew. A bucket still follows AbstractCow's milk rule.
                if held.is_some_and(|s| s.item == Item::BOWL) {
                    hand.consume_and_place(stack, creative, entities, player);
                } else {
                    hand.exchange_stack(stack, creative, entities, player);
                }
            }
            crate::entity::mooshroom::Use::Shear if !creative => {
                inventory.wear(slot, 1);
            }
            crate::entity::mooshroom::Use::Feed { consume: true } if !creative => {
                inventory.take_one(slot);
            }
            _ => {}
        }
        return true;
    }
    if entities.try_trust_ocelot(index, held, player.pos) {
        if !creative {
            inventory.take_one(slot);
        }
        return true;
    }
    if let Some(action) = entities.use_wolf_armor(index, held, owner, creative) {
        use crate::entity::wolf_armor::Use;
        match action {
            Use::Repair => {
                inventory.take_one(slot);
            }
            Use::Equip if !creative => {
                inventory.take_one(slot);
            }
            Use::Remove if !creative => {
                inventory.wear(slot, 1);
            }
            _ => {}
        }
        return true;
    }
    if held.is_some_and(|s| s.item == Item::BRUSH) && entities.brush_armadillo(index) {
        if !creative {
            inventory.wear(slot, 16);
        }
        return true;
    }
    // v1.14 Track 5: `Creeper.mobInteract`.
    if let Some(lit) = entities.light_creeper(index, held) {
        use crate::entity::creeper::Lit;
        match lit {
            _ if creative => {}
            Lit::Spent => {
                inventory.take_one(slot);
            }
            Lit::Worn => {
                inventory.wear(slot, 1);
            }
        }
        return true;
    }
    // v0.16 Track D: `SulfurCube.mobInteract`.
    if let Some(used) = entities.use_sulfur_cube(index, held) {
        use crate::entity::sulfur_cube::Use;
        match used {
            Use::Fed | Use::Swallowed | Use::Lit { charge: true } if !creative => {
                inventory.take_one(slot);
            }
            Use::Lit { charge: false } | Use::Sheared if !creative => {
                inventory.wear(slot, 1);
            }
            // Bucketable.bucketMobPickup allows repeated Creative captures.
            Use::Bucketed(filled) => {
                HeldSlot { inventory, slot, hands_swapped }.consume_and_place(filled, creative, entities, player);
            }
            _ => {}
        }
        return true;
    }
    if let Some(used) = entities.use_happy_ghast(index, held) {
        use crate::entity::happy_ghast::Use;
        match used {
            Use::Fed | Use::Harnessed if !creative => {
                inventory.take_one(slot);
            }
            Use::Sheared if !creative => {
                inventory.wear(slot, 1);
            }
            _ => {}
        }
        return true;
    }
    if let Some(used) = entities.use_nautilus(index, held, owner) {
        use crate::entity::nautilus::Use;
        match used {
            Use::Ate { bucket: true } | Use::Tamed { bucket: true, .. } => {
                // AbstractNautilus.usePlayerItem returns water even in Creative.
                HeldSlot { inventory, slot, hands_swapped }.exchange(Item::WATER_BUCKET, creative, entities, player);
            }
            Use::Ate { .. } | Use::Tamed { .. } if !creative => {
                inventory.take_one(slot);
            }
            Use::Sheared if !creative => {
                inventory.wear(slot, 1);
            }
            _ => {}
        }
        return true;
    }
    let Some(result) = entities.use_animal_with_materials(index, held, owner, creative) else { return false };
    if result {
        if held.is_some_and(|s| s.item == Item::TROPICAL_FISH_BUCKET) {
            HeldSlot { inventory, slot, hands_swapped }.exchange(Item::WATER_BUCKET, creative, entities, player);
        } else if !creative {
            inventory.take_one(slot);
        }
    }
    true
}

pub fn use_mob(item_use: ItemUse<'_>, world: &World, entities: &mut Entities, reach: Reach) -> bool {
    let targets = reach.targets(item_use.player, world, entities);
    let ItemUse { player, inventory, slot, creative, owner, spare_block } = item_use;
    if use_animal_at(
        ItemUse { player, inventory: &mut *inventory, slot, creative, owner, spare_block },
        world,
        entities,
        targets,
        player.sneaking,
        false,
    ) {
        return true;
    }
    use_mob_at(ItemUse { player, inventory, slot, creative, owner, spare_block }, entities, targets.mob(), false)
}

/// The remaining mob uses after animal interaction has passed.
pub(crate) fn use_mob_at(
    item_use: ItemUse<'_>,
    entities: &mut Entities,
    mob: Option<usize>,
    hands_swapped: bool,
) -> bool {
    let ItemUse { player, inventory, slot, creative, owner, .. } = item_use;
    let Some(index) = mob else { return false };
    let Some(held) = inventory.get(slot) else { return false };
    if (held.item.dye_color().is_some() || held.item == Item::SHEARS)
        && let Some(shears) = entities.use_on_sheep_with(index, held)
    {
        if !creative {
            if shears {
                inventory.wear(slot, 1);
            } else {
                inventory.take_one(slot);
            }
        }
        return true;
    }
    if held.item == Item::IRON_INGOT
        && entities.mobs[index].kind == crate::entity::MobKind::IronGolem
        && entities.mobs[index].health < 100.0
    {
        entities.mobs[index].health = (entities.mobs[index].health + 25.0).min(100.0);
        if !creative {
            inventory.take_one(slot);
        }
        return true;
    }
    if held.item == Item::GOLDEN_APPLE && entities.try_cure_for(index, owner) {
        if !creative {
            inventory.take_one(slot);
        }
        // R16c: `startConverting`'s entity event 16, `ZOMBIE_VILLAGER_CURE`
        // at the eyes (`1 + r`, `0.3 + r × 0.7`).
        let eye = entities.mobs[index].pos + glam::DVec3::Y * 1.74;
        entities.play_cue_at(crate::event_cues::Cue::ZombieVillagerCure, eye);
        return true;
    }
    // v1.1 Track 4: `AbstractCow.mobInteract` and `Goat.mobInteract` milk
    // only adults (`!isBaby()`); the goat plays `getMilkingSound`, its
    // screaming event for a screaming goat, at the player.
    if held.item == Item::BUCKET && !entities.mobs[index].is_baby() {
        let m = &entities.mobs[index];
        let cue = match m.kind {
            crate::entity::MobKind::Cow => Some(crate::event_cues::Cue::CowMilk),
            crate::entity::MobKind::Goat if m.animal.as_ref().is_some_and(|a| a.screaming) => {
                Some(crate::event_cues::Cue::GoatScreamingMilk)
            }
            crate::entity::MobKind::Goat => Some(crate::event_cues::Cue::GoatMilk),
            _ => None,
        };
        if let Some(cue) = cue {
            HeldSlot { inventory, slot, hands_swapped }.exchange(Item::MILK_BUCKET, creative, entities, player);
            // R16b: `AbstractCow.mobInteract`'s `COW_MILK`, at the player.
            entities.play_cue_at(cue, player.pos + glam::DVec3::Y);
            return true;
        }
    }
    false
}

/// Casts or reels a fishing rod. `Some` means the rod was used; the bool is
/// whether that use broke it.
pub fn use_rod(item_use: ItemUse<'_>, world: &mut World, entities: &mut Entities, owner_luck: i32) -> Option<bool> {
    let ItemUse { player, inventory, slot, creative, owner, .. } = item_use;
    let held = inventory.get(slot)?;
    if held.item != Item::FISHING_ROD {
        return None;
    }
    if entities.has_bobber(owner) {
        // v1.0 second gap round R13: `gameplay/fishing`'s `random_sequence`.
        const FISHING: &str = "minecraft:gameplay/fishing";
        let seed = world.generator.seed;
        let mut loot = *world.loot_sequences.get(seed, FISHING);
        let wear = entities.reel_with(owner, player.pos, owner_luck, &*world, &mut loot, Some(held)).unwrap_or(0);
        *world.loot_sequences.get(seed, FISHING) = loot;
        let broke = !creative && inventory.wear(slot, wear);
        return Some(broke);
    }
    let lure = held.enchants.level(crate::enchant::Enchantment::Lure);
    let luck = held.enchants.level(crate::enchant::Enchantment::LuckOfTheSea);
    entities.cast_bobber(owner, player.eye(), player.forward().as_dvec3(), lure, luck);
    Some(false)
}

/// Throws one snowball, egg or Bottle o' Enchanting. Returns whether the held item was one of those.
pub fn throw_held(item_use: ItemUse<'_>, entities: &mut Entities) -> bool {
    let ItemUse { player, inventory, slot, creative, owner, .. } = item_use;
    let Some(held) = inventory.get(slot) else { return false };
    // v1.9 Track 3: and the ice ball (`IceBallItem.use`).
    if !matches!(held.item, Item::SNOWBALL | Item::EXPERIENCE_BOTTLE | crate::content::ice_ball::ICE_BALL)
        && !crate::content::farm_variant::is_egg(held.item)
    {
        return false;
    }
    let carry = if player.on_ground { player.vel.with_y(0.0) } else { player.vel };
    entities.throw_stack(&held, owner, player.eye(), player.forward().as_dvec3(), carry);
    if !creative {
        inventory.take_one(slot);
    }
    true
}

/// Eats one bite of cake. Seven bites remove it. A full survival player leaves it.
pub fn bite_cake(
    world: &mut World,
    pos: glam::IVec3,
    vitals: &mut crate::simulation::survival::Vitals,
    creative: bool,
) -> bool {
    let Some(bites) = world.get_block(pos).and_then(|block| block.cake_bites()) else { return false };
    if !creative && vitals.hunger.food >= 20.0 {
        return false;
    }
    vitals.hunger.eat(2, 0.4);
    let next = if bites >= 6 { crate::world::block::Block::AIR } else { crate::world::block::Block::cake(bites + 1) };
    world.set_block(pos, next);
    true
}

/// Java's `ItemUtils.createFilledResult`: creative keeps the original and gains
/// `result` once; survival consumes one and returns `result` to the hand,
/// inventory, or the ground.
pub fn exchange(
    inventory: &mut Inventory,
    slot: usize,
    result: Item,
    creative: bool,
    entities: &mut Entities,
    player: &Player,
) {
    exchange_stack(inventory, slot, Stack::new(result, 1), creative, entities, player);
}

pub fn exchange_stack(
    inventory: &mut Inventory,
    slot: usize,
    result: Stack,
    creative: bool,
    entities: &mut Entities,
    player: &Player,
) {
    HeldSlot { inventory, slot, hands_swapped: false }.exchange_stack(result, creative, entities, player);
}

/// The session puts the item being used in `slot` even for an off-hand
/// click. Only separate results need the original hotbar layout.
pub(crate) struct HeldSlot<'a> {
    pub inventory: &'a mut Inventory,
    pub slot: usize,
    pub hands_swapped: bool,
}

impl HeldSlot<'_> {
    pub(crate) fn exchange(self, item: Item, creative: bool, entities: &mut Entities, player: &Player) {
        self.exchange_stack(Stack::new(item, 1), creative, entities, player);
    }

    fn exchange_stack(self, result: Stack, creative: bool, entities: &mut Entities, player: &Player) {
        // Inventory.contains checks equipment too. Both hands are present
        // even while swapped, but the cursor isn't a carried slot.
        let inv = &self.inventory;
        if creative
            && inv.slots.iter().chain(&inv.armor).chain([&inv.offhand]).flatten().any(|s| s.stacks_with(&result))
        {
            return;
        }
        self.consume_and_place(result, creative, entities, player);
    }

    /// ItemUtils.createFilledResult with limitCreativeStackSize disabled.
    /// Creative keeps the input and gets a new result on every use.
    pub(crate) fn consume_and_place(self, result: Stack, creative: bool, entities: &mut Entities, player: &Player) {
        if !creative {
            self.inventory.take_one(self.slot);
        }
        self.place_result(result, creative, entities, player);
    }

    /// After the caller consumes the input, replace an emptied hand first.
    /// Creative inventory overflow is discarded by `Inventory.add`.
    pub(crate) fn place_result(self, result: Stack, creative: bool, entities: &mut Entities, player: &Player) {
        if let Some(left) = self.insert_result(result, creative) {
            entities.throw(left, player.eye(), player.forward().as_dvec3());
        }
    }

    /// Returns only the part the caller must drop.
    #[must_use]
    pub(crate) fn insert_result(self, mut result: Stack, creative: bool) -> Option<Stack> {
        let Self { inventory, slot, hands_swapped } = self;
        if inventory.get(slot).is_none() {
            *inventory.slot_mut(slot) = Some(result);
            return None;
        }
        // Inventory.getSlotWithRemainingSpace tries the real main hand,
        // then the off hand, then the grid. A use remainder can even match
        // the stack that produced it. Empty slots are chosen in grid order.
        let hands = if hands_swapped { [OFFHAND, slot] } else { [slot, OFFHAND] };
        for index in hands {
            if let Some(stack) = inventory.slot_mut(index)
                && stack.stacks_with(&result)
            {
                let moved = result.count.min(stack.max().saturating_sub(stack.count));
                stack.count += moved;
                result.count -= moved;
                if result.count == 0 {
                    return None;
                }
            }
        }
        if hands_swapped {
            inventory.swap_offhand(slot);
        }
        let left = inventory.add_stack(result);
        if hands_swapped {
            inventory.swap_offhand(slot);
        }
        (!creative && left != 0).then_some(Stack { count: left, ..result })
    }
}

/// Shared composter action for every player input, including empty-hand collection.
pub fn use_composter(
    world: &mut World,
    entities: &mut Entities,
    pos: glam::IVec3,
    inventory: &mut Inventory,
    slot: usize,
    creative: bool,
) -> bool {
    let Some(level) = world.get_block(pos).and_then(crate::world::composter::level) else {
        return false;
    };
    if level == 8 {
        if let Some(stack) = world.take_compost(pos) {
            entities.drop_from_block(stack, pos + glam::IVec3::Y);
            // v1.0 gap Track 2h: `extractProduce`'s `block.composter.empty`.
            world.composter_cue(pos, crate::world::composter::Cue::Empty);
        }
        return true;
    }
    if let Some(held) = inventory.get(slot)
        && crate::world::composter::chance(held.item) > 0.0
    {
        if world.compost(pos, held.item) && !creative {
            inventory.take_one(slot);
        }
        return true;
    }
    false
}

/// The fence cell whose knot is the first entity target along the look ray
/// within `reach`, in front of any mob.
pub fn knot_target(player: &Player, world: &World, entities: &Entities, reach: f64) -> Option<glam::IVec3> {
    let (eye, dir) = (player.eye(), player.forward().as_dvec3());
    let ray = world.crosshair(eye, dir, reach, reach, None);
    knot_at(player, world, entities, ray)
}

pub(crate) fn knot_at(player: &Player, world: &World, entities: &Entities, ray: Crosshair) -> Option<glam::IVec3> {
    let p = ray.knot_cell?;
    (world.get_block(p).is_some_and(crate::entity::leash::fence)
        && entities.has_fence_knot(p)
        && entities.raycast(player.eye(), player.forward().as_dvec3(), ray.entity_reach).is_none())
    .then_some(p)
}

#[cfg(test)]
mod tests {
    use crate::{
        entity::{Entities, MobKind},
        inventory::Stack,
        item::Item,
        mining,
        world::block::Block,
    };
    #[test]
    fn shears_stats_speed_drops_and_one_time_shearing() {
        assert_eq!(Item::SHEARS.durability(), Some(238));
        assert_eq!(Item::from_name("shears"), Some(Item::SHEARS));
        assert!(mining::can_harvest(Block::COBWEB, Some(Item::SHEARS)));
        assert_eq!(mining::break_time(Block::COBWEB, Some(Item::SHEARS)), 0.4);
        assert!(mining::break_time(Block::LEAVES, Some(Item::SHEARS)) < 0.05);
        assert!((mining::break_time(Block::WOOL, Some(Item::SHEARS)) - 0.24).abs() < 1e-6);
        let mut entities = Entities::new(7);
        entities.spawn(MobKind::Sheep, glam::DVec3::ZERO);
        assert_eq!(entities.use_on_sheep(0, Item::SHEARS), Some(true));
        assert_eq!(entities.use_on_sheep(0, Item::SHEARS), None);
        let Stack { item, count, .. } = entities.items[0].stack;
        assert_eq!(item, Item::from(Block::wool(entities.mobs[0].wool_color)));
        assert!((1..=3).contains(&count));
    }

    #[test]
    fn creative_milking_keeps_the_bucket_and_adds_milk_once() {
        use crate::entity::Entities;
        use crate::inventory::Inventory;
        use crate::player::Player;
        let mut inventory = Inventory::default();
        inventory.slots[0] = Some(Stack::new(Item::BUCKET, 1));
        let player = Player::new(glam::DVec3::ZERO);
        let mut entities = Entities::new(1);
        super::exchange(&mut inventory, 0, Item::MILK_BUCKET, true, &mut entities, &player);
        assert_eq!(inventory.get(0).unwrap().item, Item::BUCKET);
        assert!(inventory.slots.iter().flatten().any(|stack| stack.item == Item::MILK_BUCKET));
        let milk = inventory.slots.iter().flatten().filter(|stack| stack.item == Item::MILK_BUCKET).count();
        super::exchange(&mut inventory, 0, Item::MILK_BUCKET, true, &mut entities, &player);
        assert_eq!(inventory.slots.iter().flatten().filter(|stack| stack.item == Item::MILK_BUCKET).count(), milk);
    }

    #[test]
    fn snowballs_and_eggs_stack_to_sixteen_and_have_names() {
        assert_eq!(Item::from_name("snowball"), Some(Item::SNOWBALL));
        assert_eq!(Item::from_name("egg"), Some(Item::EGG));
        assert_eq!(Item::SNOWBALL.max_stack(), 16);
        assert_eq!(Item::EGG.max_stack(), 16);
        assert!(Item::creative_palette().any(|item| item == Item::SNOWBALL));
        assert!(Item::creative_palette().any(|item| item == Item::EGG));
    }
}
