//! Actor-owned right-click ("use") chain shared by every input path.
//!
//! The order follows the desktop chain retained from 0.6, which tracks Java's
//! entity interaction, then block use (skipped while sneaking with something
//! in either hand), then item use.
//! Screens, beds and sleeping stay with the adapter: the chain reports them
//! as [`Used::Screen`], [`Used::Bed`], [`Used::OpenVehicle`] and
//! [`Used::OpenMerchant`] for the adapter to present.
use super::PlayerSession;
use crate::{
    entity::{Entities, PlayerId},
    event_cues::Cue,
    inventory::{HOTBAR_SLOTS, Stack},
    item::{Item, ToolKind},
    survival_items,
    survival_items::bucket,
    world::{
        Crosshair, World,
        block::{Block, Facing, Shaped},
        structure_search,
    },
};
use glam::{DVec3, IVec3};

/// A spawn egg's refusal on Peaceful (`EntityType.canSpawn`).
const EGG_PEACEFUL: &str = "that mob can't spawn on Peaceful";

/// What a use did. Adapters play sounds, show popups and open screens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Used {
    /// Both responses consume the click. Only a positive one swings the hand.
    Interaction {
        response: bool,
    },
    /// A ridden mount was boosted (carrot/fungus on a stick).
    Boosted,
    /// v0.16 Track G: an End crystal now stands here (feet).
    CrystalPlaced {
        at: DVec3,
    },
    /// Ridden or targeted vehicle storage should open.
    OpenVehicle(u32),
    /// A Creative operator opened a jigsaw's settings.
    EditJigsaw {
        cell: IVec3,
    },
    /// v1.5 Track 4: an operator in Creative opened a command block's edit
    /// screen (`CommandBlock.useWithoutItem`).
    EditCommandBlock {
        cell: IVec3,
    },
    EditStructureBlock {
        cell: IVec3,
    },
    /// v1.5 Track 4: the same for a command block minecart
    /// (`MinecartCommandBlock.interact`).
    EditCommandCart(u32),
    /// A debug stick took the click, including a refusal that must not
    /// fall through to the other hand.
    DebugStick {
        cell: IVec3,
        feedback: super::debug_stick::Feedback,
    },
    /// A lead, name tag, food or taming item was used on an animal.
    Animal,
    BrushStarted,
    /// v1.0 gap track 6: a bundle is now in use (`BundleItem.use`).
    BundleStarted,
    /// The player now rides this vehicle.
    Mounted(u32),
    CartPlaced,
    /// v0.17 Track D1: a furnace minecart was right-clicked; `fuelled` when
    /// it took the held coal or charcoal (`MinecartFurnace.interact`).
    FurnaceCart {
        fuelled: bool,
        at: DVec3,
    },
    MapCreated,
    /// R15c (AUT-04c): a filled map toggled a banner's marker
    /// (`MapItem.useOn`).
    MapBanner {
        cell: IVec3,
    },
    /// A cushion was set down at this position (`CushionItem.useOn`).
    CushionPlaced {
        at: DVec3,
    },
    /// v0.18 Track 4: a spawn egg made a mob, now standing here.
    SpawnedMob {
        at: DVec3,
    },
    /// v0.18 Track 4: a spawn egg set the mob of the spawner or trial
    /// spawner in this cell.
    SpawnerSet {
        cell: IVec3,
    },
    /// v0.15 Track B: a lectern holding a book was used; its reading
    /// screen opens (`LecternMenu`).
    Lectern {
        cell: IVec3,
    },
    /// A book and quill or written book in hotbar `slot` was used: its
    /// editor or reader opens.
    OpenBook {
        slot: usize,
    },
    /// A book went onto the lectern at `cell` (`BOOK_PUT`).
    LecternBook {
        cell: IVec3,
    },
    /// A villager with offers was targeted; its trading screen should open.
    OpenMerchant(u64),
    /// v1.1 Track 5: the container or beacon at `cell` is locked against
    /// what this player holds (`LockCode.canUnlock`); the adapter shows
    /// "… is locked!" (the world queued `block.chest.locked`).
    Locked {
        cell: IVec3,
    },
    /// A spectator asked to view a container that still has a loot table.
    LootPending,
    /// A villager with no offers was targeted; nothing else happens.
    MerchantRefused,
    Sheep {
        sheared: bool,
    },
    /// Another held-item interaction with a mob (bucketing, milking, ...).
    Mob,
    /// A statue changed pose or became a golem; its sound is an entity event.
    Statue {
        cell: IVec3,
    },
    Bucket(bucket::Effect),
    PearlThrown {
        from: DVec3,
    },
    /// v0.16 Track B: a firework rocket left the hand (launched from a
    /// block, or held by a gliding player for a boost).
    RocketLaunched {
        from: DVec3,
    },
    PotionThrown {
        from: DVec3,
        /// v1.0 second gap round R16: a lingering potion (its own throw sound).
        lingering: bool,
    },
    EyeReleased {
        from: DVec3,
    },
    ProjectileThrown {
        from: DVec3,
        /// v1.0 second gap round R16: what was thrown (its own throw sound).
        item: Item,
    },
    /// A wind charge left the hand (`WIND_CHARGE_THROW`).
    WindChargeThrown {
        from: DVec3,
    },
    /// v1.0 final Track F4: a goat horn blown (`InstrumentItem.use`): its
    /// instrument (Java registry index) and the player's position.
    HornPlayed {
        instrument: u8,
        from: DVec3,
    },
    /// An item was used on an active vault: `unlocked` with a key, else
    /// refused (`rewarded`: this player already had the reward); `sound`
    /// is false inside the fail sound's 15-tick buffer.
    Vault {
        cell: IVec3,
        unlocked: bool,
        rewarded: bool,
        sound: bool,
    },
    Rod {
        from: DVec3,
        broke: bool,
    },
    EyeInserted {
        cell: IVec3,
        opened: bool,
    },
    Redstone {
        cell: IVec3,
    },
    Composter {
        cell: IVec3,
    },
    /// A block screen (crafting table, furnace, chest, ...) should open.
    Screen {
        cell: IVec3,
        block: Block,
    },
    EggTeleported {
        destination: Option<IVec3>,
    },
    CakeBitten {
        cell: IVec3,
    },
    /// A lit candle or candle cake was put out by hand.
    CandleExtinguished {
        cell: IVec3,
    },
    /// A candle was set on an uneaten cake.
    CandlePlacedOnCake {
        cell: IVec3,
    },
    /// A bed was used; the adapter applies sleeping rules.
    Bed {
        cell: IVec3,
    },
    Harvested {
        cell: IVec3,
    },
    /// A door or gate toggled (`open` is its new state); `None` for an iron door.
    Door {
        cell: IVec3,
        open: Option<bool>,
    },
    TntPrimed {
        cell: IVec3,
    },
    /// Flint and steel lit `cell`; `portal` if it opened a Nether portal.
    /// v1.0 gap Track 8f: `charge` when a fire charge did
    /// (`FireChargeItem.playSound`'s `FIRECHARGE_USE`).
    Ignited {
        cell: IVec3,
        portal: bool,
        charge: bool,
    },
    /// Flint and steel struck without lighting anything.
    FlintFizzled,
    Path {
        cell: IVec3,
    },
    Stripped {
        cell: IVec3,
    },
    /// A compass now points to the lodestone at `cell`.
    CompassLocked {
        cell: IVec3,
    },
    Waxed {
        cell: IVec3,
    },
    /// An axe removed wax (`wax_off`) or scraped copper back one oxidation
    /// stage.
    Scraped {
        cell: IVec3,
        wax_off: bool,
    },
    Tilled {
        cell: IVec3,
    },
    /// v1.9 Track 6: a water potion turned this block into mud
    /// (`PotionItem.useOn`).
    Mudded {
        cell: IVec3,
    },
    Carved {
        cell: IVec3,
    },
    /// v1.1 Track 4: shears stopped a growing plant's tip
    /// (`ShearsItem.useOn`: `block.growing_plant.crop`).
    Cropped {
        cell: IVec3,
    },
    BoneMeal {
        cell: IVec3,
    },
    /// A v0.12 utility block took the use (pots, cauldrons, campfires,
    /// respawn anchors); adapters play its sound, the host follows up.
    Utility {
        cell: IVec3,
        effect: crate::world::utilities::interact::Effect,
    },
    /// An item frame, painting or armor stand was placed or used.
    Decor {
        at: DVec3,
        effect: crate::entity::decor::Effect,
    },
    Placed(super::placement::Outcome),
    /// A sign's text editor should open for its front or back (the adapter
    /// answers with `PlayerSession::edit_sign`).
    EditSign {
        cell: IVec3,
        front: bool,
    },
    /// An actionable or waxed sign consumed the use without opening an
    /// editor. The sign's actions stay on the server.
    SignUsed {
        cell: IVec3,
        waxed: bool,
        hanging: bool,
    },
    /// A dye, ink sac or glow ink sac recoloured or lit a sign's text.
    SignInked {
        cell: IVec3,
        item: Item,
    },
    /// A disc went into a jukebox (`inserted`) or popped out of one.
    Jukebox {
        cell: IVec3,
        inserted: bool,
    },
    /// A shelf or chiseled bookshelf traded items with the player.
    Shelf {
        cell: IVec3,
        used: crate::world::wood::ShelfUse,
    },
}

impl Used {
    fn succeeded(self) -> bool {
        match self {
            Self::DebugStick { feedback, .. } => matches!(feedback, super::debug_stick::Feedback::Updated(..)),
            _ => true,
        }
    }

    /// v1.2 Track 7 (UX-03c): whether `Minecraft.startUseItem` calls
    /// `LocalPlayer.itemUsed` (the used hand dips and rises again,
    /// `FirstPersonHandsAndItems.itemUsed`) for this use: always for an
    /// item used in the air (`gameMode.useItem` succeeding), never for an
    /// entity interaction, and for a block use only when the hand still
    /// holds something and its count changed (or the player has infinite
    /// materials). `before` and `after` are the used hand's stack.
    pub fn dips_hand(
        &self,
        before: Option<crate::inventory::Stack>,
        after: Option<crate::inventory::Stack>,
        infinite: bool,
    ) -> bool {
        match self {
            Used::Boosted
            | Used::BundleStarted
            | Used::MapCreated
            | Used::OpenBook { .. }
            | Used::Bucket(_)
            | Used::PearlThrown { .. }
            | Used::RocketLaunched { .. }
            | Used::PotionThrown { .. }
            | Used::EyeReleased { .. }
            | Used::ProjectileThrown { .. }
            | Used::WindChargeThrown { .. }
            | Used::HornPlayed { .. }
            | Used::Rod { .. } => true,
            Used::OpenVehicle(_)
            | Used::Interaction { .. }
            | Used::Animal
            | Used::Mounted(_)
            | Used::FurnaceCart { .. }
            | Used::OpenMerchant(_)
            | Used::MerchantRefused
            | Used::Sheep { .. }
            | Used::EditCommandCart(_)
            | Used::Mob => false,
            _ => after.is_some() && (infinite || before.map(|s| s.count) != after.map(|s| s.count)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Use {
    pub player: PlayerId,
    pub used: Used,
    /// The held tool broke doing this.
    pub tool_broken: Option<Item>,
    /// The off-hand's item did this (the main hand's use passed).
    pub off_hand: bool,
}

/// Inputs the session does not own.
pub struct UseContext<'a> {
    pub sneaking: bool,
    /// Other players' positions, which block placement.
    pub others: &'a [DVec3],
    /// v1.11: the block under the crosshair takes no use (a dedicated
    /// server's spawn protection, `handleUseItemOn`): only an entity in
    /// front of it can be used, and nothing falls through to the block or
    /// the held item (Java's `handleInteract` has no spawn check).
    pub spare_block: bool,
}

/// Only an in-range hit may trigger the box. A nearer box outside the
/// player's entity reach still intercepts targeting a block beyond it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractionPick {
    Hit(usize),
    Blocked,
    Clear,
}

impl InteractionPick {
    fn hit(self) -> Option<usize> {
        if let Self::Hit(i) = self { Some(i) } else { None }
    }
}

impl PlayerSession {
    /// Whether a use passes over the block under the crosshair: sneaking,
    /// with something in either hand
    /// ([`crate::content::interaction::skips_block_use`]). The off-hand's
    /// turn has its stack in `slot` and the main hand's in the off-hand, which
    /// answers the same.
    pub(super) fn skips_blocks(&self, slot: usize, sneaking: bool) -> bool {
        crate::content::interaction::skips_block_use(&self.inventory, slot, sneaking)
    }

    /// Whether the aimed block consumes use before the held item. Cake is
    /// conditional on hunger; sneaking with something in either hand skips
    /// block interaction.
    pub fn block_takes_use(&self, slot: usize, world: &World, sneaking: bool) -> bool {
        if self.skips_blocks(slot, sneaking) {
            return false;
        }
        let Some(hit) = self.block_hit_with(world, slot) else { return false };
        let pos = hit.cell;
        // v1.0 R15b (ENV-01b): riders too (`useItemOn` has no vehicle check).
        if world.get_block(pos).is_some_and(|block| {
            block.is_light()
                || crate::world::copper_golem_statue::decode(block).is_some()
                || crate::world::wood::signs::sign(block).is_some()
        }) {
            return true;
        }
        crate::content::interaction::block_use_precedes_hit(world, hit, self.inventory.get(slot), false)
        || (world.get_block(pos).is_some_and(|b| {
            b.cake_bites().is_some() || crate::world::colour_blocks::candle::decode_cake(b.0).is_some()
        }) && (self.mode.is_creative() || self.vitals.hunger.can_eat()))
            // v1.5 Track 4: an operator's click opens a command block.
            || (world.get_block(pos).is_some_and(|b| crate::world::command_block::owns(b.0) || b.is_structure_block() || b.is_jigsaw())
                && self.can_use_game_master_blocks())
    }

    /// The mob under the crosshair within entity reach and in front of the targeted block.
    pub fn mob_target(&self, world: &World, entities: &Entities) -> Option<usize> {
        self.mob_before(entities, self.crosshair(world, None))
    }

    /// Use the main hand's outline rules for the whole pick, including
    /// entity attacks, off-hand uses and the adapters' crosshair displays.
    pub fn crosshair_with(&self, world: &World, slot: usize) -> Crosshair {
        self.crosshair(world, self.full_outline(slot))
    }

    pub(super) fn crosshair(&self, world: &World, full_outline: Option<Block>) -> Crosshair {
        if self.clicks.missed {
            return Crosshair { block: None, entity_reach: -1.0, knot_cell: None };
        }
        world.crosshair(
            self.player.eye(),
            self.player.forward().as_dvec3(),
            self.block_reach(),
            self.entity_reach(),
            full_outline,
        )
    }

    pub fn mob_target_with(&self, world: &World, entities: &Entities, slot: usize) -> Option<usize> {
        self.mob_before(entities, self.crosshair_with(world, slot))
    }

    /// Aiming at a living mob, End crystal or dragon part suppresses mining.
    pub fn targets_mob_or_end_fight(&self, world: &World, entities: &Entities, slot: usize) -> bool {
        let ray = self.crosshair_with(world, slot);
        self.mob_before(entities, ray).is_some()
            || entities.fight_raycast(self.player.eye(), self.player.forward().as_dvec3(), ray.entity_reach).is_some()
    }

    fn mob_before(&self, entities: &Entities, ray: Crosshair) -> Option<usize> {
        let (eye, dir) = (self.player.eye(), self.player.forward().as_dvec3());
        entities.raycast(eye, dir, ray.entity_reach).map(|(i, _)| i)
    }

    /// A non-solid interaction box can cover a block, another interaction
    /// or a creature. Use the actual crosshair pick so nearer geometry,
    /// reach and the rider's own vehicle are handled as for F3+I.
    pub fn interaction_target(&self, world: &World, entities: &Entities) -> Option<usize> {
        self.interaction_before(world, entities, None).hit()
    }

    pub fn interaction_target_with(&self, world: &World, entities: &Entities, slot: usize) -> Option<usize> {
        self.interaction_pick(world, entities, slot).hit()
    }

    pub fn interaction_pick(&self, world: &World, entities: &Entities, slot: usize) -> InteractionPick {
        self.interaction_before(world, entities, self.full_outline(slot))
    }

    fn interaction_before(&self, world: &World, entities: &Entities, full_outline: Option<Block>) -> InteractionPick {
        use crate::entity::targets::Key;
        use crate::spectating::{Seen, pick};
        if !entities.displays.iter().any(|e| e.interaction().is_some()) {
            return InteractionPick::Clear;
        }
        let nobody = std::iter::empty::<((), &Self)>();
        match pick(world, entities, self, nobody, full_outline) {
            Some((at, Seen::Entity(Key::Display(i)))) => {
                if at >= self.entity_reach()
                    || entities.interaction_cover.is_some_and(|cover| cover.viewer == self.id && cover.distance < at)
                {
                    InteractionPick::Blocked
                } else {
                    InteractionPick::Hit(i)
                }
            }
            _ => InteractionPick::Clear,
        }
    }

    /// Interaction.skipAttackInteraction and Interaction.interact. Even
    /// a silent interaction reports the corresponding advancement trigger.
    pub(super) fn touch_interaction(
        &mut self,
        world: &World,
        entities: &mut Entities,
        index: usize,
        item: Option<crate::inventory::Stack>,
        attack: bool,
    ) -> bool {
        use super::events::{Blow, Fact, Subject, Trigger};
        let e = &mut entities.displays[index];
        let subject = Subject { dimension: world.generator.dimension, ..Subject::new("interaction", e.pos) };
        let action =
            crate::entity::display::Action { player: self.profile_uuid, timestamp: world.maps.game_ticks as i64 };
        let response = e.record(action, attack);
        if attack {
            let blow = Blow { dealt: 1., ..Blow::new("generic", "") };
            self.record(Fact { blow: Some(blow), ..Trigger::PlayerHurtEntity.entity(subject) });
        } else {
            self.record(Fact { item, ..Trigger::PlayerInteractedWithEntity.entity(subject) });
        }
        response
    }

    /// Run the use chain for the item in `slot`. `Ok(None)` means nothing
    /// responded; the adapter may still draw a bow or eat.
    pub fn use_held(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        ctx: &UseContext,
    ) -> Result<Option<Use>, &'static str> {
        self.sign_click = None;
        if self.vitals.is_dead() || self.sleeping.is_some() {
            return Err("player cannot use items now");
        }
        if slot >= HOTBAR_SLOTS {
            return Err("selected slot out of range");
        }
        if !self.player.pos.is_finite() || !self.player.yaw.is_finite() || !self.player.pitch.is_finite() {
            return Err("player view is unavailable");
        }
        // v1.0 R15b (ENV-01b): `Minecraft.startUseItem` does nothing while
        // the hands steer a boat.
        if self.player.hands_busy {
            return Err("hands are busy steering");
        }
        if !self.mode.can_interact() {
            // No item use, statistics, vibration or unlock sound for a
            // spectator: only what it can look into.
            let used = self.spectator_use(world, entities, ctx.spare_block).ok_or("player cannot use items now")?;
            return Ok(Some(Use { player: self.id, used, tool_broken: None, off_hand: false }));
        }
        // v1.7 Track 5 (DEF-03): `Minecraft.startUseItem` and `mayInteract`:
        // an entity or block under the crosshair outside the world border
        // takes no use, and nothing else is used in its place.
        let interaction = match self.interaction_pick(world, entities, slot) {
            InteractionPick::Blocked => {
                // A miss still allows the held item's own use (throwing a
                // snowball, opening a book), including the other hand.
                self.clicks.missed = true;
                let result = self.use_held_picked(slot, world, entities, ctx);
                self.clicks.missed = false;
                return result;
            }
            pick => pick.hit(),
        };
        // Use the same ray for the mob and the block. A mob can take a
        // click inside spawn, but passing it must not activate the block
        // behind it, including via an off-hand or a direct CLI use.
        let ray = interaction.is_none().then(|| self.crosshair_with(world, slot));
        let hit = ray.and_then(|r| r.block);
        let protected = hit.is_some_and(|h| self.spawn_protects(h.cell));
        let entity_only = UseContext { spare_block: true, ..*ctx };
        let ctx = if protected { &entity_only } else { ctx };
        let outside = if let Some(i) = interaction {
            !world.border.contains_block(entities.displays[i].pos.floor().as_ivec3())
        } else {
            match ray.and_then(|r| self.mob_before(entities, r)) {
                Some(i) => !world.border.contains_block(entities.mobs[i].pos.floor().as_ivec3()),
                None if protected => return Err("that block is under spawn protection"),
                None => hit.is_some_and(|h| !world.border.contains_block(h.cell)),
            }
        };
        if outside {
            return Err("that is outside the world border");
        }
        // v1.13 Track 5: a mod can refuse the click, here if the button's own
        // press didn't ask already.
        if self.click_is_new() && self.click_refused(slot, world, entities, ctx.spare_block) {
            return Err(super::mod_events::REFUSED);
        }
        if let Some(i) = interaction {
            // A cooling hand passes to the other, even if that hand is
            // empty. The block behind the entity isn't a use target.
            let off_hand = self.item_cooling_down(slot);
            let item = if off_hand { self.inventory.offhand } else { self.inventory.get(slot) };
            if off_hand && self.stack_cooling_down(item) {
                return Ok(None);
            }
            let response = self.touch_interaction(world, entities, i, item, false);
            return Ok(Some(Use {
                player: self.id,
                used: Used::Interaction { response },
                tool_broken: None,
                off_hand,
            }));
        }
        // R15c (ENV-01b): a rider's pick skips its own vehicle
        // ([`Entities::rider_pick`]) for the whole use.
        entities.rider_pick = self.player.vehicle;
        let result = self.use_held_picked(slot, world, entities, ctx);
        entities.rider_pick = None;
        result
    }

    /// What a spectator's click looks into, and nothing else does: the
    /// entity under the crosshair if it is a `MenuProvider`
    /// (`Player.interactOn`), else the block's (`useItemOn`). An entity
    /// without a screen, such as a donkey, takes the click all the same.
    fn spectator_use(&self, world: &World, entities: &Entities, spare_block: bool) -> Option<Used> {
        use crate::spectating::{Seen, menu_vehicle, seen};
        if let Some(seen) = seen(world, entities, self, std::iter::empty::<((), &Self)>()) {
            let Seen::Entity(key) = seen else { return None };
            let id = menu_vehicle(entities, key)?;
            let inside = world.border.contains_block(entities.cart(id)?.pos.floor().as_ivec3());
            return inside.then_some(Used::OpenVehicle(id));
        }
        let (cell, block) = self.spectator_opens(world).filter(|_| !spare_block)?;
        if self.spawn_protects(cell) || !world.border.contains_block(cell) {
            return None;
        }
        if crate::world::workstations::lectern(block.0).is_some() {
            return Some(Used::Lectern { cell });
        }
        Some(if world.may_unlock(cell, None, true) { Used::Screen { cell, block } } else { Used::LootPending })
    }

    /// `BlockBehaviour.showAsInteractableInSpectatorMode`, for a block with
    /// a screen a spectator can look into: the one under the crosshair.
    pub fn spectator_opens(&self, world: &World) -> Option<(IVec3, Block)> {
        let (cell, _) = self.block_target(world)?;
        let block = world.get_block(cell).filter(|&b| crate::content::interaction::has_menu(world, cell, b))?;
        Some((cell, block))
    }

    fn use_held_picked(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        ctx: &UseContext,
    ) -> Result<Option<Use>, &'static str> {
        let mut tool_broken = None;
        let mut off_hand = false;
        // Try the main hand first, including its empty-hand entity uses.
        let main = self.use_chain(slot, world, entities, ctx, &mut tool_broken);
        let (mut used, main_error) = match main {
            Ok(used) => (used, None),
            // v1.13 Track 5: a click a mod refused ends there.
            Err(e) if self.use_is_refused() => return Err(e),
            Err(e) => (None, Some(e)),
        };
        // Java tries the off-hand when the main hand's use passes; a held use
        // the main hand starts (eating, a bow, a shield) is not passed over.
        let main_holds_use = used.is_none() && self.main_holds_use(slot, world);
        // An empty off-hand can still interact with a copper golem. Preserve
        // ordinary item/block errors if that entity use also passes.
        if used.is_none()
            && !main_holds_use
            && self.inventory.offhand.is_none()
            && !self.clicks.missed
            && let Some(index) = self.mob_target_with(world, entities, slot)
            && entities.return_copper_golem_cargo(index, self.player.pos)
        {
            used = Some(Used::Mob);
            off_hand = true;
        }
        if used.is_none()
            && let Some(off) = self.inventory.offhand
            && !main_holds_use
            && off.blocks_attacks().is_none()
        {
            self.inventory.swap_offhand(slot);
            self.clicks.off = true;
            let result = self.use_chain(slot, world, entities, ctx, &mut tool_broken);
            self.clicks.off = false;
            self.inventory.swap_offhand(slot);
            if result.as_ref().is_ok_and(|u| *u == Some(Used::BrushStarted)) {
                self.brushing.off = true;
            }
            if result.as_ref().is_ok_and(|u| *u == Some(Used::BundleStarted)) {
                self.bundle_use.off = true;
            }
            match result {
                Ok(u) => {
                    off_hand = u.is_some();
                    // The book that opened is the off-hand's, not the
                    // hotbar stack swapped back into `slot`.
                    used = match u {
                        Some(Used::OpenBook { .. }) => Some(Used::OpenBook { slot: super::books::OFFHAND_SLOT }),
                        u => u,
                    };
                }
                Err(e) => return Err(main_error.unwrap_or(e)),
            }
        } else if used.is_none()
            && let Some(e) = main_error
        {
            return Err(e);
        }
        if let Some(Used::Rod { broke: true, .. }) = used {
            tool_broken = Some(Item::FISHING_ROD);
        }
        Ok(used.map(|used| Use { player: self.id, used, tool_broken, off_hand }))
    }

    /// The entity, item and block uses for the stack in `slot`, in Java's order.
    fn use_chain(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        ctx: &UseContext,
        tool_broken: &mut Option<Item>,
    ) -> Result<Option<Used>, &'static str> {
        // The mob a use reaches, for `entity_interact` and `shear` at its position.
        let ray = self.crosshair_with(world, slot);
        let hit = ray.block;
        let target_mob = if self.clicks.missed { None } else { self.mob_before(entities, ray) };
        let targets = survival_items::Targets { ray, mob: target_mob };
        let target = target_mob.map(|i| entities.mobs[i].pos);
        // v1.0 Track 9: shears a mob's `mobInteract` took (`MushroomCow`,
        // `SnowGolem`, `CopperGolem`, `SulfurCube`, and `Mob.shearItem` for
        // a nautilus's saddle or a happy ghast's harness) post `shear` first.
        use crate::entity::MobKind as K;
        let shearing = self.inventory.get(slot).is_some_and(|s| s.item == Item::SHEARS)
            && target_mob.is_some_and(|i| {
                let kind = entities.mobs[i].kind;
                matches!(kind, K::Mooshroom | K::SnowGolem | K::CopperGolem | K::SulfurCube | K::HappyGhast)
                    || crate::entity::nautilus::is_nautilus(kind)
            });
        // v1.4: what the use's statistics name, as it was before the use.
        let held = self.inventory.get(slot).map(|s| s.item);
        let block = hit.and_then(|h| world.get_block(h.cell));
        let mob = target_mob.map(|i| (entities.mobs[i].kind, entities.mobs[i].baby));
        let before = super::advancements::BeforeUse {
            stack: self.inventory.get(slot),
            mob: target_mob.map(|i| (i, entities.mobs[i].subject())),
            block: hit.zip(block).map(|(h, b)| (h.cell, b)),
        };
        let mut used =
            if self.clicks.missed { None } else { self.use_entity(slot, world, entities, ctx, tool_broken, targets)? };
        if let Some(u) = used {
            if shearing
                && matches!(u, Used::Animal | Used::Mob)
                && let Some(at) = target
            {
                world.emit_game_event(at, crate::world::vibration::GameEvent::Shear, self.event_source(), None);
            }
            self.entity_use_event(world, entities, u, target);
        } else if held == Some(Item::DEBUG_STICK) && self.debug_stick_occluded(world, entities, slot) {
            return Ok(None);
        }
        // v1.13 Track 5: the held item's turn, unless the block takes the click.
        let click = if used.is_none() && !ctx.spare_block && self.mods.is_on() {
            self.click_item(slot, world, ctx.sneaking)?
        } else {
            None
        };
        if used.is_none()
            && !ctx.spare_block
            && !self.clicks.missed
            && self.inventory.get(slot).is_some_and(|s| s.item == Item::BRUSH)
            && self.start_brushing(slot, world)
        {
            used = Some(Used::BrushStarted);
        }
        if used.is_none() && !ctx.spare_block {
            used = self.use_item(slot, world, entities, ctx)?;
        }
        if let Some(u) = used {
            self.item_use_event(world, entities, u);
        }
        // v1.0 R15b (ENV-01b): riders use blocks too (doors, chests, levers):
        // `startUseItem`'s `useItemOn` has no vehicle check, only
        // `isHandsBusy` (above).
        if used.is_none() && !ctx.spare_block && !self.clicks.missed {
            let result = self.use_block(slot, world, entities, ctx, tool_broken);
            self.tell_item_click(click, matches!(result, Ok(Some(u)) if u.succeeded()));
            used = result?;
        } else {
            self.tell_item_click(click, true);
        }
        if let Some(u) = used.filter(|u| u.succeeded()) {
            self.count_use(u, held, block, mob, entities);
            self.report_use(&before, u, world, entities);
        }
        Ok(used)
    }

    /// v1.4: the statistics of a use (`ItemStack.useOn` and the blocks',
    /// entities' and items' own awards), by the item and block before it.
    fn count_use(
        &mut self,
        used: Used,
        held: Option<Item>,
        block: Option<Block>,
        mob: Option<(crate::entity::MobKind, bool)>,
        entities: &Entities,
    ) {
        use super::stats::{Custom as C, registry};
        use crate::{
            entity::{MobKind, decor},
            world::{utilities::interact::Effect as U, wood::ShelfUse},
        };
        let mut stat = None;
        let item = match used {
            Used::Boosted
            | Used::CartPlaced
            | Used::CrystalPlaced { .. }
            | Used::CushionPlaced { .. }
            | Used::SpawnedMob { .. }
            | Used::SpawnerSet { .. }
            | Used::MapBanner { .. }
            | Used::MapCreated
            | Used::OpenBook { .. }
            | Used::BrushStarted
            | Used::Placed(_)
            | Used::Decor { effect: decor::Effect::Placed(_), .. }
            | Used::CompassLocked { .. }
            | Used::DebugStick { .. }
            | Used::Stripped { .. }
            | Used::Path { .. }
            | Used::Tilled { .. }
            | Used::Mudded { .. }
            | Used::Cropped { .. }
            | Used::Carved { .. }
            | Used::BoneMeal { .. }
            | Used::Ignited { .. }
            | Used::TntPrimed { .. }
            | Used::EyeInserted { .. }
            | Used::EyeReleased { .. }
            | Used::PearlThrown { .. }
            | Used::PotionThrown { .. }
            | Used::ProjectileThrown { .. }
            | Used::WindChargeThrown { .. }
            | Used::HornPlayed { .. }
            | Used::RocketLaunched { .. }
            | Used::SignInked { .. }
            | Used::CandlePlacedOnCake { .. }
            | Used::Vault { unlocked: true, .. }
            | Used::Shelf { used: ShelfUse::BookIn { .. }, .. } => true,
            // A copper golem's wax and scrape are its own (`mobInteract`).
            Used::Waxed { .. } | Used::Scraped { .. } => mob.is_none(),
            Used::Bucket(effect) => effect != bucket::Effect::Creature,
            // Only the cast counts, not the reel.
            Used::Rod { .. } => entities.has_bobber(self.id),
            // Only filling counts, not taking the bone meal.
            Used::Composter { .. } => block.and_then(crate::world::composter::level).is_some_and(|l| l < 7),
            Used::Harvested { .. } => block.and_then(crate::world::bees::hive).is_some(),
            // `LeadItem.useOn` ties to a fence; leading a mob is the mob's.
            Used::Animal => mob.is_none() && held == Some(Item::LEAD),
            Used::Mob => {
                matches!(mob, Some((MobKind::SulfurCube, _)))
                    && matches!(held, Some(Item::FLINT_AND_STEEL | Item::FIRE_CHARGE))
            }
            Used::Jukebox { inserted, .. } => {
                stat = inserted.then_some(C::PlayRecord);
                false
            }
            Used::CakeBitten { .. } => {
                stat = Some(C::EatCakeSlice);
                false
            }
            Used::Lectern { .. } => {
                stat = Some(C::InteractWithLectern);
                false
            }
            Used::OpenMerchant(_) | Used::MerchantRefused => {
                stat = (!mob.is_some_and(|(_, baby)| baby)).then_some(C::TalkedToVillager);
                false
            }
            Used::Redstone { .. } => {
                stat = match block {
                    Some(b) if crate::world::gadgets::is_note(b) => Some(C::TuneNoteblock),
                    Some(b) if b.base() == Block::BELL => Some(C::BellRing),
                    _ => None,
                };
                false
            }
            Used::Utility { effect, .. } => {
                let held_id =
                    || held.and_then(|i| registry().item(i)).map_or("", |i| registry().items[usize::from(i)].0);
                stat = match effect {
                    U::PotPlanted => Some(C::PotFlower),
                    U::FoodPlaced => Some(C::InteractWithCampfire),
                    U::EnderChest => Some(C::OpenEnderchest),
                    U::Washed if held_id().ends_with("banner") => Some(C::CleanBanner),
                    U::Washed if held_id().ends_with("shulker_box") => Some(C::CleanShulkerBox),
                    U::Washed => Some(C::CleanArmor),
                    U::Cauldron { fill: true, bottle: false, .. } => Some(C::FillCauldron),
                    U::Cauldron { .. } => Some(C::UseCauldron),
                    _ => None,
                };
                matches!(effect, U::PotFilled { .. } | U::Lit { .. } | U::Doused | U::Cauldron { .. })
            }
            Used::Screen { block, .. } => {
                let id = registry().block(block).map_or("", |i| registry().blocks[usize::from(i)].0);
                stat = match id {
                    "trapped_chest" => Some(C::TriggerTrappedChest),
                    "barrel" => Some(C::OpenBarrel),
                    "hopper" => Some(C::InspectHopper),
                    "dropper" => Some(C::InspectDropper),
                    "dispenser" => Some(C::InspectDispenser),
                    "furnace" => Some(C::InteractWithFurnace),
                    "blast_furnace" => Some(C::InteractWithBlastFurnace),
                    "smoker" => Some(C::InteractWithSmoker),
                    "crafting_table" => Some(C::InteractWithCraftingTable),
                    "brewing_stand" => Some(C::InteractWithBrewingstand),
                    "beacon" => Some(C::InteractWithBeacon),
                    "cartography_table" => Some(C::InteractWithCartographyTable),
                    "loom" => Some(C::InteractWithLoom),
                    "stonecutter" => Some(C::InteractWithStonecutter),
                    "smithing_table" => Some(C::InteractWithSmithingTable),
                    "grindstone" => Some(C::InteractWithGrindstone),
                    "anvil" | "chipped_anvil" | "damaged_anvil" => Some(C::InteractWithAnvil),
                    _ if id.ends_with("shulker_box") => Some(C::OpenShulkerBox),
                    // Copper chests of every age count as chests.
                    _ if id.ends_with("chest") => Some(C::OpenChest),
                    _ => None,
                };
                false
            }
            _ => false,
        };
        if let Some(stat) = stat {
            self.stats.award(stat);
        }
        if let Some(held) = held.filter(|_| item) {
            self.record(super::events::PlayerEvent::Used(held));
        }
    }

    /// This player as a game event source.
    pub fn event_source(&self) -> crate::world::vibration::EventSource {
        crate::world::vibration::EventSource {
            untargetable: self.mode.is_creative(),
            spectator: self.mode == crate::rules::GameMode::Spectator,
            ..crate::world::vibration::EventSource::player(self.id, self.player.sneaking)
        }
    }

    /// The game events Java posts for uses on entities: `Mob.interact`'s
    /// `entity_interact` at the mob (after `shear` for a sheared sheep or
    /// bogged), `Entity.startRiding`'s `entity_mount` at the vehicle, and a
    /// chest boat or chest minecart's `container_open`.
    fn entity_use_event(&self, world: &mut World, entities: &Entities, used: Used, target: Option<DVec3>) {
        use crate::world::vibration::GameEvent as E;
        let source = self.event_source();
        match used {
            Used::Sheep { sheared } => {
                if let Some(at) = target {
                    if sheared {
                        world.emit_game_event(at, E::Shear, source, None);
                    }
                    world.emit_game_event(at, E::EntityInteract, source, None);
                }
            }
            Used::Animal | Used::Mob | Used::OpenMerchant(_) | Used::MerchantRefused => {
                if let Some(at) = target {
                    world.emit_game_event(at, E::EntityInteract, source, None);
                }
            }
            // `Player.interactOn`: `MinecartFurnace.interact` consumes the use.
            Used::FurnaceCart { at, .. } => world.emit_game_event(at, E::EntityInteract, source, None),
            Used::Mounted(id) => {
                if let Some(at) = entities.vehicle_pos(id) {
                    world.emit_game_event(at, E::EntityMount, source, None);
                    // A mob's `mobInteract` riding consumes the use.
                    if id & crate::entity::mounts::MOB_VEHICLE != 0 {
                        world.emit_game_event(at, E::EntityInteract, source, None);
                    }
                }
            }
            Used::OpenVehicle(id) => {
                // `AbstractChestBoat.interact` / `MinecartChest.interact`.
                use crate::entity::minecart::CartKind;
                if entities
                    .cart(id)
                    .is_some_and(|c| matches!(c.kind, CartKind::Chest | CartKind::Boat { chest: true, .. }))
                    && let Some(at) = entities.vehicle_pos(id)
                {
                    world.emit_game_event(at, E::ContainerOpen, source, None);
                }
            }
            Used::Decor { at, effect } => {
                use crate::entity::decor::Effect as D;
                let event = match effect {
                    // `HangingEntityItem` / `ArmorStandItem.useOn`.
                    D::Placed(_) => E::EntityPlace,
                    // `ItemFrame.interact`.
                    D::ItemAdded { .. } | D::ItemRotated { .. } | D::ItemRemoved { .. } => E::BlockChange,
                    _ => return,
                };
                world.emit_game_event(at, event, source, None);
            }
            _ => {}
        }
    }

    /// The game events Java posts for item uses: buckets and bottles
    /// (`fluid_pickup`, `fluid_place`), thrown projectiles, eyes of ender,
    /// rockets and wind charges (`projectile_shoot` from their owner), and a
    /// fishing rod's cast (`item_interact_start` then the bobber's shot) and
    /// reel (`item_interact_finish`).
    fn item_use_event(&self, world: &mut World, entities: &Entities, used: Used) {
        use crate::world::vibration::GameEvent as E;
        use survival_items::bucket::Effect as B;
        let source = self.event_source();
        let (pos, event) = match used {
            Used::Bucket(B::Filled { at, .. } | B::BottleFilled { at }) => {
                (at.as_dvec3() + DVec3::splat(0.5), E::FluidPickup)
            }
            Used::Bucket(B::Poured { at, .. } | B::Released { at, .. }) => {
                (at.as_dvec3() + DVec3::splat(0.5), E::FluidPlace)
            }
            Used::ProjectileThrown { from, .. }
            | Used::PearlThrown { from }
            | Used::PotionThrown { from, .. }
            | Used::EyeReleased { from }
            | Used::RocketLaunched { from }
            | Used::WindChargeThrown { from } => (from, E::ProjectileShoot),
            // `InstrumentItem.play`: `instrument_play` at the player.
            Used::HornPlayed { from, .. } => (from, E::InstrumentPlay),
            Used::Rod { from, .. } => {
                // `FishingRodItem.use`: a cast leaves a bobber out.
                let cast = entities.bobbers.iter().any(|b| b.owner == self.id);
                let event = if cast { E::ItemInteractStart } else { E::ItemInteractFinish };
                world.emit_game_event(self.player.pos, event, source, None);
                if cast {
                    (from, E::ProjectileShoot)
                } else {
                    return;
                }
            }
            _ => return,
        };
        world.emit_game_event(pos, event, source, None);
        // v1.0 Track 9: `MobBucketItem.checkExtraContent` posts `entity_place`
        // from the player for the released creature.
        if let Used::Bucket(B::Released { .. }) = used {
            world.emit_game_event(pos, E::EntityPlace, source, None);
        }
    }

    /// `Minecraft.startUseItem` tries the other hand only after the main
    /// hand's use passes. A trident one hit from breaking or a Riptide
    /// trident out of water and rain cannot start a charge.
    pub(super) fn main_holds_use(&self, slot: usize, world: &World) -> bool {
        let Some(stack) = self.inventory.get(slot) else { return false };
        if self.stack_cooling_down(Some(stack)) {
            return false;
        }
        if stack.item == crate::weapons::TRIDENT {
            return self.can_charge_weapon(slot, world);
        }
        super::hands::claims_use(&stack, self.consumes(&stack))
    }

    /// A successful transfer or hand release uses no item. Attaching a
    /// fresh lead consumes it, and cutting any number of leads wears once.
    fn use_leash_item(&mut self, slot: usize, tool_broken: &mut Option<Item>) {
        if self.mode.is_creative() {
            return;
        }
        if self.inventory.get(slot).is_some_and(|s| s.item == Item::SHEARS) {
            if self.inventory.wear(slot, 1) {
                *tool_broken = Some(Item::SHEARS);
            }
        } else {
            self.inventory.take_one(slot);
        }
    }

    fn use_entity(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        ctx: &UseContext,
        tool_broken: &mut Option<Item>,
        targets: survival_items::Targets,
    ) -> Result<Option<Used>, &'static str> {
        let creative = self.mode.is_creative();
        // v1.0 second gap round R15: a rider's click boosts a mount or
        // passes to the held item (buckets included); the vehicle's store
        // opens from the inventory key ([`Entities::ridden_store`]), as in
        // Java, where a ridden horse's `mobInteract` passes.
        let riding = self.player.vehicle.is_some();
        if riding && entities.boost_mount(self.id, &mut self.inventory, slot, creative) {
            return Ok(Some(Used::Boosted));
        }
        // R15c (ENV-01b): otherwise a rider uses whatever else the crosshair
        // picks (feeding, trading, leashing, shearing): `startUseItem` has
        // no vehicle check, and the pick skips the rider's own vehicle.
        self.use_other_entity(slot, world, entities, ctx, tool_broken, creative, targets, riding)
    }

    /// R15d (ENV-01b): the old vehicle's `stopRiding` when a rider boards
    /// another: it lets go and posts `entity_dismount` from the rider, before
    /// the new vehicle's `entity_mount` (`Used::Mounted`).
    fn leave_old_vehicle(&mut self, world: &mut World, entities: &mut Entities, old: Option<u32>) {
        if let Some(at) = old.and_then(|old| entities.leave_vehicle(self.id, old)) {
            let source = crate::world::vibration::EventSource::player(self.id, self.player.sneaking);
            world.emit_game_event(at, crate::world::vibration::GameEvent::EntityDismount, source, None);
        }
    }

    /// The rest of [`Self::use_entity`], with the rider's own vehicle out of
    /// the pick. A rider boards another vehicle from its seat (R15d).
    #[allow(clippy::too_many_arguments)]
    fn use_other_entity(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        ctx: &UseContext,
        tool_broken: &mut Option<Item>,
        creative: bool,
        targets: survival_items::Targets,
        riding: bool,
    ) -> Result<Option<Used>, &'static str> {
        // v1.9 Track 6: Java 26.4's `Player.interactOn` passes while the held
        // item is cooling down, so the click goes on to the item's own use.
        if self.item_cooling_down(slot) {
            return Ok(None);
        }
        let (eye, dir) = (self.player.eye(), self.player.forward().as_dvec3());
        let reach = targets.ray.entity_reach;
        // v1.5 Track 4: `MinecartCommandBlock.interact`.
        if let Some(i) = entities.cart_ray(eye, dir, reach)
            && entities.minecarts[i].kind == crate::entity::minecart::CartKind::CommandBlock
            && self.can_use_game_master_blocks()
        {
            return Ok(Some(Used::EditCommandCart(entities.minecarts[i].id)));
        }
        if let Some(id) = entities.vehicle_container(eye, dir, reach)
            && (ctx.sneaking || entities.cart(id).is_some_and(|c| c.kind.boat().is_none()))
        {
            // `Entity.interact` handles leads before a tame mount or a
            // chest boat opens its inventory on secondary use.
            if ctx.sneaking
                && let Some(used) = entities.use_vehicle_leash(id, self.id, self.inventory.get(slot), creative)
            {
                if used {
                    self.use_leash_item(slot, tool_broken);
                }
                return Ok(Some(Used::Animal));
            }
            return Ok(Some(Used::OpenVehicle(id)));
        }
        // `MinecartFurnace.interact` always succeeds: coal or charcoal fuels
        // it and pushes it away from the player's feet.
        if let Some(i) = entities.cart_ray(eye, dir, reach)
            && entities.minecarts[i].kind == crate::entity::minecart::CartKind::Furnace
        {
            let held = self.inventory.get(slot).map(|s| s.item);
            let fuelled = held.is_some_and(|item| entities.minecarts[i].add_fuel(self.player.pos, item));
            if fuelled && !creative {
                self.inventory.take_one(slot);
            }
            return Ok(Some(Used::FurnaceCart { fuelled, at: entities.minecarts[i].pos }));
        }
        // v0.18 Track 4: `Mob.checkAndHandleImportantInteractions` (after
        // name tags, before every other mob use): a spawn egg on a mob of its
        // own type makes a baby (`spawnOffspringFromSpawnEgg`).
        if let Some(stack) = self.inventory.get(slot).filter(|s| crate::content::spawn_egg::is_spawn_egg(s.item))
            && let Some(index) = targets.mob
            && entities
                .spawn_baby_from_egg_in(
                    index,
                    &stack,
                    Some(world.biome_at(entities.mobs[index].pos.floor().as_ivec3())),
                )
                .is_some()
        {
            if !creative {
                self.inventory.take_one(slot);
            }
            return Ok(Some(Used::Mob));
        }
        // Leads, name tags, food and taming come before mounting. v1.8
        // Track 1: the shearing tables draw from the world's sequences.
        entities.lend_sequences(world);
        let used = survival_items::use_animal_at(
            survival_items::ItemUse {
                player: &self.player,
                inventory: &mut self.inventory,
                slot,
                creative,
                owner: self.id,
                spare_block: ctx.spare_block,
            },
            world,
            entities,
            targets,
            ctx.sneaking,
        );
        entities.return_sequences(world);
        if used {
            return Ok(Some(Used::Animal));
        }
        // AbstractFish.mobInteract picks the creature at entity reach,
        // before a block can take the click or BucketItem.use can pour.
        if let Some(i) = targets.mob
            && entities.capture_water_creature_at(i, &mut self.inventory, slot, creative, eye, dir)
        {
            return Ok(Some(Used::Bucket(bucket::Effect::Creature)));
        }
        // R15d (ENV-01b): a rider boards another vehicle from its seat,
        // leaving the old one first (`Entity.startRiding`'s `stopRiding`).
        let old = self.player.vehicle.filter(|_| riding);
        if entities.use_mount(eye, dir, reach, self.id, &mut self.inventory, slot, creative) {
            if let Some(id) = entities.mount_for_player_except(self.id, old) {
                self.leave_old_vehicle(world, entities, old);
                self.player.vehicle = Some(id);
                return Ok(Some(Used::Mounted(id)));
            }
            return Ok(Some(Used::Animal));
        }
        if let Some(used) = self.use_allay(slot, world, entities) {
            return Ok(Some(used));
        }
        if let Some(used) = self.use_copper_golem(slot, world, entities, tool_broken) {
            return Ok(Some(used));
        }
        // v1.0 Track 6: a boat's lead (`Entity.interact`) before boarding it.
        let held = self.inventory.get(slot).map(|s| s.item);
        if let Some(used) = entities.use_boat_leash(eye, dir, reach, self.id, held, creative, ctx.sneaking) {
            if used {
                self.use_leash_item(slot, tool_broken);
            }
            return Ok(Some(Used::Animal));
        }
        // `Cushion.interact` passes while sneaking.
        let sneaking_at_cushion = ctx.sneaking
            && entities.cart_ray(eye, dir, reach).is_some_and(|i| entities.minecarts[i].kind.cushion().is_some());
        if !sneaking_at_cushion && let Some(id) = entities.mount_cart(eye, dir, reach, self.id) {
            self.leave_old_vehicle(world, entities, old);
            self.player.vehicle = Some(id);
            return Ok(Some(Used::Mounted(id)));
        }
        // Item frames take and turn items; armor stands swap armor.
        if let Some((at, effect)) = entities.use_decor(eye, dir, reach, &mut self.inventory, slot, creative) {
            return Ok(Some(Used::Decor { at, effect }));
        }
        // Cushions go on top faces through `use_item_on` (`CushionItem.useOn`).
        // v1.11: a cart or boat lands on the block, which spawn protection
        // spares (`spare_block`).
        if !ctx.spare_block
            && let Some(kind) = self
                .inventory
                .get(slot)
                .and_then(|s| crate::entity::minecart::CartKind::from_item(s.item))
                .filter(|k| k.cushion().is_none())
            && let Some((pos, normal)) = targets.ray.block.map(|h| (h.cell, h.normal))
        {
            let on_target = world
                .get_block(pos)
                .is_some_and(|b| if kind.boat().is_some() { b.is_water() || b.is_rail() } else { b.in_rails_tag() });
            let cell = if on_target { pos } else { pos + normal };
            entities.place_cart(world, kind, cell).ok_or("minecarts need an empty rail")?;
            if self.mode.is_survival() {
                self.inventory.take_one(slot);
            }
            // `MinecartItem.useOn`: at the rail, naming the block under it;
            // `BoatItem.use`: where it lands.
            let below = if kind.boat().is_some() { None } else { world.get_block(cell - IVec3::Y) };
            let event = crate::world::vibration::GameEvent::EntityPlace;
            world.emit_block_event(cell, event, self.event_source(), below);
            return Ok(Some(Used::CartPlaced));
        }
        if !ctx.sneaking
            && let Some(id) = targets.mob.and_then(|i| entities.merchant_at(i))
            && self.can_trade_with(entities, id)
        {
            entities.prepare_merchant_maps(world, id);
            let offers = entities
                .merchant(id)
                .and_then(|m| m.villager.as_ref())
                .is_some_and(|v| v.offers.iter().any(Option::is_some));
            if !offers {
                // v1.0 gap Track 7f: `setUnhappy`, the refusal's head shake.
                entities.refuse_trade(id);
                return Ok(Some(Used::MerchantRefused));
            }
            return Ok(Some(Used::OpenMerchant(id)));
        }
        // v1.0 gap Track 7f: a villager child shakes its head at any use.
        if !ctx.sneaking && targets.mob.is_some_and(|i| entities.pester_child_at(i)) {
            return Ok(Some(Used::MerchantRefused));
        }
        if let Some(index) = targets.mob
            && let Some(held) = self.inventory.get(slot)
            && let item = held.item
            && let Some(sheared) = entities.with_sequences(world, |entities| {
                entities
                    .use_on_sheep_with(index, held)
                    .or_else(|| entities.shear_bogged_with(index, held).then_some(true))
                    .or_else(|| entities.shear_snow_golem_with(index, held).then_some(true))
            })
        {
            if self.mode.is_survival() {
                if sheared {
                    if self.inventory.wear(slot, 1) {
                        *tool_broken = Some(item);
                    }
                } else {
                    self.inventory.take_one(slot);
                }
            }
            return Ok(Some(Used::Sheep { sheared }));
        }
        entities.lend_sequences(world);
        let used = survival_items::use_mob_at(
            survival_items::ItemUse {
                player: &self.player,
                inventory: &mut self.inventory,
                slot,
                creative,
                owner: self.id,
                spare_block: ctx.spare_block,
            },
            entities,
            targets.mob,
        );
        entities.return_sequences(world);
        if used {
            return Ok(Some(Used::Mob));
        }
        Ok(None)
    }

    /// `ItemStack.use`: nothing while the stack's cooldown group waits;
    /// afterwards what its own components leave (`session::components`).
    fn use_item(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        ctx: &UseContext,
    ) -> Result<Option<Used>, &'static str> {
        let Some(before) = self.inventory.get(slot) else {
            return self.use_held_item(slot, world, entities, ctx);
        };
        if self.vitals.cooldowns.on(&before) {
            return Ok(None);
        }
        // A `use_cooldown` of the stack's own takes the place of the pearl's
        // or wind charge's, and a group of its own leaves theirs alone.
        let own = before.own_cooldown();
        let kept = (self.vitals.pearl_cooldown, self.vitals.wind_charge_cooldown);
        if own.flatten().is_some_and(|c| c.group.is_some()) {
            (self.vitals.pearl_cooldown, self.vitals.wind_charge_cooldown) = (0.0, 0.0);
        }
        let used = self.use_held_item(slot, world, entities, ctx);
        if own.is_some() {
            (self.vitals.pearl_cooldown, self.vitals.wind_charge_cooldown) = kept;
        }
        // `Item.getUseDuration` above 0: the use only starts here.
        let held_on = matches!(used, Ok(Some(Used::BundleStarted | Used::HornPlayed { .. })));
        if matches!(used, Ok(Some(_))) && !held_on {
            self.after_use(slot, &before, entities);
        }
        used
    }

    /// Held-item uses that act without a block (buckets, throwables, rods).
    /// Aiming at a block that takes right-clicks (containers, beds) defers to it.
    fn use_held_item(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        ctx: &UseContext,
    ) -> Result<Option<Used>, &'static str> {
        let target = self.block_target_with(world, slot);
        if self.block_takes_use(slot, world, ctx.sneaking) {
            return Ok(None);
        }
        // v1.9 Track 6: `PotionItem.useOn` comes before the potion's `use`
        // (drinking or throwing).
        if !self.clicks.missed
            && let Some(used) = self.water_potion_on_block(slot, world, entities)
        {
            return Ok(Some(used));
        }
        // v0.15 Track B: `WritableBookItem.use` / `WrittenBookItem.use` open
        // the book (`Player.openItemGui`).
        if self.inventory.get(slot).is_some_and(|s| matches!(s.item, Item::WRITABLE_BOOK | Item::WRITTEN_BOOK)) {
            return Ok(Some(Used::OpenBook { slot }));
        }
        // v1.0 gap track 6: `BundleItem.use` starts using the bundle; held
        // use then throws its contents out (`session::bundles`).
        if self.inventory.get(slot).is_some_and(|s| crate::content::bundle::is_bundle(s.item))
            && self.start_bundle_use(slot, entities)
        {
            return Ok(Some(Used::BundleStarted));
        }
        if self.inventory.get(slot).is_some_and(|s| s.item == Item::MAP) {
            let pos = self.player.pos.floor().as_ivec3();
            let data = crate::world::maps::MapData::fresh(pos.x, pos.z, 0, world.generator.dimension, true, false);
            let filled = world.maps.create(data, Item::FILLED_MAP);
            if !self.mode.is_creative() && self.inventory.get(slot).unwrap().count == 1 {
                self.inventory.slots[slot] = Some(filled);
            } else {
                if !self.mode.is_creative() {
                    self.inventory.take_one(slot);
                }
                if self.inventory.add_stack(filled) > 0 {
                    entities.throw(filled, self.player.eye(), self.player.forward().as_dvec3());
                }
            }
            return Ok(Some(Used::MapCreated));
        }
        // v0.18 Track 4: `SpawnEggItem.useOn` and `use`.
        if let Some(kind) = self.inventory.get(slot).and_then(|s| crate::content::spawn_egg::spawns(s.item)) {
            return self.use_spawn_egg(slot, kind, world, entities);
        }
        let creative = self.mode.is_creative();
        let survival = self.mode.is_survival();
        let reach = self.block_reach();
        if self.inventory.get(slot).is_some_and(|s| bucket::handles(s.item))
            && let Some(effect) = bucket::use_item(
                &self.player,
                survival_items::HeldSlot { inventory: &mut self.inventory, slot, hands_swapped: self.clicks.off },
                self.mode,
                world,
                entities,
                reach,
            )
        {
            return Ok(Some(Used::Bucket(effect)));
        }
        let Some(held) = self.inventory.get(slot).map(|s| s.item) else { return Ok(None) };
        let p = &self.player;
        let (eye, dir) = (p.eye(), p.forward().as_dvec3());
        // Java adds the thrower's motion, vertical only while airborne.
        let carry = if p.on_ground { p.vel.with_y(0.0) } else { p.vel };
        // v0.16 Track B: `FireworkRocketItem.use` boosts a gliding player;
        // otherwise `useOn` launches it 0.15 off the clicked face.
        if held == crate::content::fireworks::FIREWORK_ROCKET {
            let stack = self.inventory.get(slot).ok_or("selected slot empty")?;
            let from = if self.player.fall_flying {
                entities.boost_firework(&stack, self.id, self.player.pos);
                self.player.pos
            } else if let Some(hit) = self.block_hit_with(world, slot)
                // `ItemStack.useOn`: an Adventure player launches only from
                // a block the rocket's `can_place_on` names.
                && self.may_use_item_on_at(Some(stack), world, hit.cell)
            {
                let at = hit.point + hit.normal.as_dvec3() * crate::entity::firework::PLACEMENT_OFFSET;
                entities.launch_firework(&stack, at, Some(self.id));
                at
            } else {
                return Ok(None);
            };
            if survival {
                self.inventory.take_one(slot);
            }
            return Ok(Some(Used::RocketLaunched { from }));
        }
        if held == Item::ENDER_PEARL {
            if self.vitals.pearl_cooldown > 0.0 {
                return Err("ender pearl cooling down");
            }
            self.vitals.pearl_cooldown = crate::entity::pearl::COOLDOWN;
            let stack = self.inventory.get(slot).unwrap_or(crate::inventory::Stack::new(held, 1));
            entities.throw_pearl_stack(&stack, self.id, eye, dir, carry);
            if survival {
                self.inventory.take_one(slot);
            }
            return Ok(Some(Used::PearlThrown { from: eye }));
        }
        let lingering = held == Item::LINGERING_POTION;
        if (lingering || held.as_splash_potion().is_some())
            && let Some(stack) = self.inventory.get(slot)
        {
            entities.throw_potion_stack(self.id, &stack, eye, dir, carry);
            if survival {
                self.inventory.take_one(slot);
            }
            return Ok(Some(Used::PotionThrown { from: eye, lingering }));
        }
        if held == Item::EYE_OF_ENDER
            && !target.and_then(|(pos, _)| world.get_block(pos)).is_some_and(|b| b.base() == Block::END_PORTAL_FRAME)
        {
            let from = self.player.pos + DVec3::Y * (crate::player::SHAPE.height * 0.5);
            // `#eye_of_ender_located`, from the block the player stands in.
            let stronghold = structure_search::find(
                &world.generator,
                &[structure_search::Target::Stronghold],
                self.player.pos.floor().as_ivec3(),
                structure_search::COMMAND_RADIUS,
                &|_| false,
            )
            .ok_or("no stronghold")?;
            let stack = self.inventory.get(slot).unwrap_or(crate::inventory::Stack::new(held, 1));
            entities.release_eye_stack(&stack, from, stronghold.as_dvec3());
            if survival {
                self.inventory.take_one(slot);
            }
            return Ok(Some(Used::EyeReleased { from }));
        }
        // `WindChargeItem.use`: throw at 1.5 (inaccuracy 1), then a
        // 10-tick cooldown for every wind charge.
        if held == crate::world::trial::WIND_CHARGE {
            if self.vitals.wind_charge_cooldown > 0.0 {
                return Err("wind charge cooling down");
            }
            self.vitals.wind_charge_cooldown =
                crate::entity::wind::COOLDOWN_TICKS as f32 * crate::simulation::TICK_SECONDS as f32;
            entities.throw_projectile(held, self.id, eye, dir, carry);
            if !creative {
                self.inventory.take_one(slot);
            }
            return Ok(Some(Used::WindChargeThrown { from: eye }));
        }
        // v1.0 final Track F4: `InstrumentItem.use` plays the instrument
        // and puts every goat horn on its 140-tick cooldown.
        if let Some(instrument) = crate::content::goat_horn::instrument(held) {
            if self.vitals.horn_cooldown > 0.0 {
                return Err("goat horn cooling down");
            }
            self.vitals.horn_cooldown = crate::content::goat_horn::cooldown_seconds();
            self.start_tooting();
            return Ok(Some(Used::HornPlayed { instrument, from: self.player.pos }));
        }
        if survival_items::throw_held(
            survival_items::ItemUse {
                player: &self.player,
                inventory: &mut self.inventory,
                slot,
                creative,
                owner: self.id,
                spare_block: false,
            },
            entities,
        ) {
            return Ok(Some(Used::ProjectileThrown { from: eye, item: held }));
        }
        // v1.8 Track 6: fishing loot weighs whole luck; a fractional `luck`
        // rounds down (Java keeps the float).
        let luck = self.luck().floor() as i32;
        if let Some(broke) = survival_items::use_rod(
            survival_items::ItemUse {
                player: &self.player,
                inventory: &mut self.inventory,
                slot,
                creative,
                owner: self.id,
                spare_block: false,
            },
            world,
            entities,
            luck,
        ) {
            return Ok(Some(Used::Rod { from: eye, broke }));
        }
        Ok(None)
    }

    /// v0.18 Track 4: `SpawnEggItem.use`, the item's own use: with no block
    /// (or a mob) under the crosshair, a water or lava source in reach
    /// (`ClipContext.Fluid.SOURCE_ONLY`) gets the mob. A targeted block goes
    /// through the block's own use first (`use_block_inner`, which then
    /// calls [`Self::spawn_egg_on_block`]), as Java's `useItemOn` does.
    fn use_spawn_egg(
        &mut self,
        slot: usize,
        kind: crate::content::spawn_egg::Spawns,
        world: &mut World,
        entities: &mut Entities,
    ) -> Result<Option<Used>, &'static str> {
        // `mayUseItemAt` and `mayInteract`: Spectators can't; v1.1 Track 5:
        // an Adventure player's egg works on a liquid its `can_place_on`
        // names (checked below).
        if !(self.mode.can_build() || self.mode == crate::rules::GameMode::Adventure) {
            return Ok(None);
        }
        // With a mob under the crosshair, Java's client skips `useOn`.
        if self.mob_target_with(world, entities, slot).is_none() && self.block_target_with(world, slot).is_some() {
            return Ok(None);
        }
        let (eye, dir) = (self.player.eye(), self.player.forward().as_dvec3());
        let Some((pos, _)) = world.raycast_sources(eye, dir, self.block_reach()) else { return Ok(None) };
        // `instanceof LiquidBlock`: a water or lava source, not a waterlogged block.
        if !matches!(world.get_block(pos), Some(Block::WATER | Block::LAVA)) {
            return Ok(None);
        }
        if !self.may_use_item_on_at(self.inventory.get(slot), world, pos) {
            return Ok(None);
        }
        let stack = self.inventory.get(slot);
        let at = entities.spawn_egg_spawns_stack(world, kind, stack.as_ref(), pos, false, false).ok_or(EGG_PEACEFUL)?;
        self.consume_egg(slot);
        world.emit_block_event(pos, crate::world::vibration::GameEvent::EntityPlace, self.event_source(), None);
        Ok(Some(Used::SpawnedMob { at }))
    }

    /// `ItemStack.consume` / `shrink`: creative keeps its eggs.
    fn consume_egg(&mut self, slot: usize) {
        if !self.mode.is_creative() {
            self.inventory.take_one(slot);
        }
    }

    /// v0.18 Track 4: `SpawnEggItem.useOn` on the block at `pos`, once the
    /// block's own use has passed: a spawner or trial spawner takes the
    /// egg's mob; otherwise the mob spawns in the cell (no collision) or in
    /// front of the clicked face, dropped onto what's below.
    fn spawn_egg_on_block(
        &mut self,
        slot: usize,
        spawns: crate::content::spawn_egg::Spawns,
        world: &mut World,
        entities: &mut Entities,
        (pos, normal): (IVec3, IVec3),
    ) -> Result<Option<Used>, &'static str> {
        use crate::content::spawn_egg::Spawns;
        use crate::world::vibration::GameEvent as E;
        if !entities.egg_spawns_allowed(spawns) {
            return Err(EGG_PEACEFUL);
        }
        let source = self.event_source();
        let block = world.get_block(pos).ok_or("that block isn't loaded")?;
        if let Spawns::Mob(kind) = spawns
            && (block == Block::SPAWNER || crate::world::trial::spawner(block).is_some())
        {
            // `Spawner.setEntityId`, unless `spawner_blocks_work` is off.
            // (Spawners hold mobs only here; the dragon's egg on one spawns
            // a dragon in front, a recorded difference.)
            if !entities.spawner_blocks {
                return Err("Spawner blocks are not enabled");
            }
            let set = if block == Block::SPAWNER {
                world.set_spawner(pos, kind)
            } else {
                world.override_trial_spawner_entity(pos, kind)
            };
            if !set {
                return Ok(None);
            }
            self.consume_egg(slot);
            world.emit_block_event(pos, E::BlockChange, source, None);
            return Ok(Some(Used::SpawnerSet { cell: pos }));
        }
        let at = if crate::physics::has_collision(block) { pos + normal } else { pos };
        let moved_up = at != pos && normal == IVec3::Y;
        let stack = self.inventory.get(slot);
        let spawned =
            entities.spawn_egg_spawns_stack(world, spawns, stack.as_ref(), at, true, moved_up).ok_or(EGG_PEACEFUL)?;
        self.consume_egg(slot);
        world.emit_block_event(at, E::EntityPlace, source, None);
        Ok(Some(Used::SpawnedMob { at: spawned }))
    }

    /// [`Self::use_block_inner`], then the game event Java's block posts
    /// for what the use did (doors, levers, buttons, trapdoors, note blocks,
    /// TNT, cake, containers, composters, harvests and fire).
    fn use_block(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        ctx: &UseContext,
        tool_broken: &mut Option<Item>,
    ) -> Result<Option<Used>, &'static str> {
        let used = self.use_block_inner(slot, world, entities, ctx, tool_broken)?;
        if let Some(used) = used {
            self.block_use_event(world, used);
        }
        Ok(used)
    }

    /// The game events Java posts for block uses, with this player as the
    /// source unless Java names none. Redstone uses post theirs in
    /// [`World::use_redstone_by`]; placement in the placement path.
    fn block_use_event(&self, world: &mut World, used: Used) {
        use crate::world::utilities::interact::Effect as U;
        use crate::world::vibration::{EventSource, GameEvent as E};
        use crate::world::wood::ShelfUse;
        let source = self.event_source();
        let none = EventSource::NONE;
        let state = |w: &World, cell: IVec3| w.get_block(cell);
        let (cell, event, source, affected) = match used {
            Used::Door { cell, open: Some(open) } => {
                (cell, if open { E::BlockOpen } else { E::BlockClose }, source, None)
            }
            // `TntBlock.prime(level, pos, player, ...)`.
            Used::TntPrimed { cell } => (cell, E::PrimeFuse, source, None),
            Used::CakeBitten { cell } => {
                // `CakeBlock.eat`: `eat`, then `block_destroy` for the last slice.
                world.emit_block_event(cell, E::Eat, source, None);
                if world.get_block(cell).is_none_or(|b| b.cake_bites().is_none()) {
                    world.emit_block_event(cell, E::BlockDestroy, source, None);
                }
                return;
            }
            // `ContainerOpenersCounter.incrementOpeners` (chests, trapped and
            // copper chests, barrels) and `ShulkerBoxBlockEntity.startOpen`;
            // dispensers, droppers and hoppers post nothing.
            Used::Screen { cell, block } if opens_with_event(world, cell, block) => {
                (cell, E::ContainerOpen, source, None)
            }
            // `ComposterBlock.addLayer` / `empty`, `CaveVines.use` and
            // `SweetBerryBushBlock.useWithoutItem`, `LecternBlock.placeBook`:
            // the new state is the context.
            // A harvested beehive posted its own event at the use.
            Used::Harvested { cell } if state(world, cell).and_then(crate::world::bees::hive).is_some() => return,
            Used::Composter { cell } | Used::Harvested { cell } | Used::LecternBook { cell } => {
                (cell, E::BlockChange, source, state(world, cell))
            }
            // `FlintAndSteelItem` / `FireChargeItem.useOn`: lighting a candle,
            // candle cake or campfire changes it; fire beside is placed.
            Used::Ignited { cell, .. } => {
                let fire = world.get_block(cell).is_some_and(|b| b.is_fire() || b.is_nether_portal());
                (cell, if fire { E::BlockPlace } else { E::BlockChange }, source, None)
            }
            // `BlockTransformer.transformBlock` (shovels, axes, hoes) and
            // `HoneycombItem` / `SignBlock` waxing: the new state.
            Used::Path { cell }
            | Used::Stripped { cell }
            | Used::Scraped { cell, .. }
            | Used::Tilled { cell }
            | Used::Waxed { cell }
            | Used::SignInked { cell, .. }
            // v1.1 Track 4: `ShearsItem.useOn`'s `BLOCK_CHANGE` with the new state.
            | Used::Cropped { cell } => (cell, E::BlockChange, source, state(world, cell)),
            // `PumpkinBlock.useItemOn`.
            Used::Carved { cell } => (cell, E::Shear, source, None),
            // `AbstractCandleBlock.extinguish`, `CakeBlock.useItemOn`,
            // `CopperGolemStatueBlock.updatePose`.
            Used::CandleExtinguished { cell } | Used::CandlePlacedOnCake { cell } | Used::Statue { cell } => {
                (cell, E::BlockChange, source, None)
            }
            // `BoneMealItem.useOn`: `causeUseVibration` at the player.
            Used::BoneMeal { .. } => {
                world.emit_game_event(self.player.pos, E::ItemInteractFinish, source, None);
                return;
            }
            // `EndCrystalItem.useOn`: the cell above the base.
            Used::CrystalPlaced { at } => (at.floor().as_ivec3(), E::EntityPlace, source, None),
            // `CushionItem.useOn`: at the cushion.
            Used::CushionPlaced { at } => {
                world.emit_game_event(at, E::EntityPlace, source, None);
                return;
            }
            Used::Decor { at, effect } => {
                use crate::entity::decor::Effect as D;
                if matches!(effect, D::Placed(_)) {
                    world.emit_game_event(at, E::EntityPlace, source, None);
                }
                return;
            }
            // `JukeboxPlayable.tryInsertIntoJukebox` (from the player), then
            // `JukeboxBlockEntity.notifyItemChangedInJukebox` (no source),
            // which Java 26.4 skips for a disc going in in playlist mode.
            Used::Jukebox { cell, inserted } => {
                let block = world.get_block(cell);
                if inserted {
                    world.emit_block_event(cell, E::BlockChange, source, block);
                    if world.jukebox_playlist_container(cell) {
                        return;
                    }
                }
                (cell, E::BlockChange, none, block)
            }
            Used::Shelf { cell, used } => match used {
                // `ShelfBlock.swapSingleItem` / `swapHotbar`: the shelf's state.
                ShelfUse::Placed | ShelfUse::Swapped { .. } => (cell, E::ItemInteractFinish, none, state(world, cell)),
                ShelfUse::Hotbar => (cell, E::EntityInteract, none, state(world, cell)),
                ShelfUse::Nothing => return,
                // `ChiseledBookShelfBlockEntity.updateState`, and
                // `ChiseledBookShelfBlock.removeBook` from the player.
                ShelfUse::BookIn { .. } => (cell, E::BlockChange, none, state(world, cell)),
                ShelfUse::BookOut { .. } => {
                    world.emit_block_event(cell, E::BlockChange, none, state(world, cell));
                    (cell, E::BlockChange, source, None)
                }
            },
            Used::Utility { cell, effect } => match effect {
                // `FlowerPotBlock`, `DecoratedPotBlock.useItemOn`,
                // `CampfireBlockEntity.placeFood`, lighting and dousing,
                // `RespawnAnchorBlock.charge`.
                U::PotPlanted
                | U::PotEmptied
                | U::PotFilled { .. }
                | U::FoodPlaced
                | U::Lit { .. }
                | U::Doused
                | U::AnchorCharged => (cell, E::BlockChange, source, state(world, cell)),
                // `CauldronInteractions`: none of them names the player.
                U::Cauldron { fill: true, .. } => (cell, E::FluidPlace, none, None),
                U::Cauldron { fill: false, bottle, .. } => {
                    if bottle {
                        // `LayeredCauldronBlock.lowerFillLevel` first.
                        world.emit_block_event(cell, E::BlockChange, none, state(world, cell));
                    }
                    (cell, E::FluidPickup, none, None)
                }
                U::Washed => (cell, E::BlockChange, none, state(world, cell)),
                U::EnderChest => (cell, E::ContainerOpen, source, None),
                // v1.0 Track 9: `DecoratedPotBlock.useWithoutItem`: the
                // wobble posts `block_change` from the player.
                U::Consumed if state(world, cell).and_then(crate::world::utilities::decorated_pot_of).is_some() => {
                    (cell, E::BlockChange, source, None)
                }
                _ => return,
            },
            _ => return,
        };
        world.emit_block_event(cell, event, source, affected);
    }

    fn use_block_inner(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        ctx: &UseContext,
        tool_broken: &mut Option<Item>,
    ) -> Result<Option<Used>, &'static str> {
        let Some(hit) = self.block_hit_with(world, slot) else { return Ok(None) };
        let (pos, normal) = (hit.cell, hit.normal);
        let held = self.inventory.get(slot).map(|s| s.item);
        let survival = self.mode.is_survival();
        let creative = self.mode.is_creative();
        let can_build = self.mode.can_build();
        let skipped = self.skips_blocks(slot, ctx.sneaking);
        // `LightBlock.useWithoutItem` consumes the click even without
        // permission. The held stack stays at its original level.
        if !skipped && let Some(next) = world.get_block(pos).and_then(Block::next_light) {
            if self.can_use_game_master_blocks() {
                world.edit_exact_flags(pos, next, crate::world::redstone_order::flags::UPDATE_CLIENTS);
                world.update_block_light();
            }
            return Ok(Some(Used::Utility { cell: pos, effect: crate::world::utilities::interact::Effect::Consumed }));
        }
        if let Some(used) = self.use_copper_statue(slot, world, entities, pos, ctx, tool_broken) {
            return Ok(Some(used));
        }
        // `VaultBlock.useItemOn`: a held item on an active vault.
        if let Some(stack) = self.inventory.get(slot).filter(|_| self.mode.can_interact() && !skipped) {
            use crate::world::trial::vault::VaultUse;
            match world.use_vault(pos, self.id.0, Some(stack)) {
                VaultUse::Pass => {}
                VaultUse::Rejected { rewarded, sound } => {
                    return Ok(Some(Used::Vault { cell: pos, unlocked: false, rewarded, sound }));
                }
                VaultUse::Unlocked { consumed } => {
                    if !creative {
                        for _ in 0..consumed {
                            self.inventory.take_one(slot);
                        }
                    }
                    return Ok(Some(Used::Vault { cell: pos, unlocked: true, rewarded: false, sound: true }));
                }
            }
        }
        // v1.8 Track 1: the full hive's state, for `harvest/beehive`.
        let hive_state = world.get_block(pos);
        if can_build
            && !skipped
            && matches!(held, Some(Item::SHEARS | Item::GLASS_BOTTLE))
            && world.get_block(pos).and_then(crate::world::bees::hive).is_some_and(|(_, _, h)| h == 5)
            && world.harvest_beehive(entities, pos, self.id, self.player.collision_shape().aabb(self.player.pos))
        {
            // v1.0 Track 9: `BeehiveBlock.useItemOn` posts `shear` or
            // `fluid_pickup` from the player (and no `block_change`).
            // Both sounds originate at the player. Use the hand that
            // succeeded, before its last bottle or worn shears disappear.
            use crate::world::vibration::GameEvent;
            let (event, sound) = if held == Some(Item::SHEARS) {
                (GameEvent::Shear, Cue::BeehiveShear)
            } else {
                (GameEvent::FluidPickup, Cue::BottleFill)
            };
            world.cue_sound(self.player.pos, sound);
            world.emit_block_event(pos, event, self.event_source(), None);
            if held == Some(Item::SHEARS) {
                let by = self.loot_view(slot);
                world.drop_honeycomb_by(pos, hive_state, self.inventory.get(slot), Some(&by));
                if survival && self.inventory.wear(slot, 1) {
                    *tool_broken = Some(Item::SHEARS);
                }
            } else {
                // BeehiveBlock shrinks bottles even for creative players.
                self.inventory.take_one(slot);
                survival_items::HeldSlot { inventory: &mut self.inventory, slot, hands_swapped: self.clicks.off }
                    .place_result(Stack::new(Item::HONEY_BOTTLE, 1), creative, entities, &self.player);
            }
            return Ok(Some(Used::Harvested { cell: pos }));
        }
        if held == Some(Item::EYE_OF_ENDER) && world.get_block(pos).is_some_and(|b| b.base() == Block::END_PORTAL_FRAME)
        {
            let opened = world.insert_eye(pos).ok_or("that frame already holds an eye, or its ring isn't loaded")?;
            if survival {
                self.inventory.take_one(slot);
            }
            return Ok(Some(Used::EyeInserted { cell: pos, opened }));
        }
        // Post the use's game event from this player.
        let source = crate::world::vibration::EventSource::player(self.id, self.player.sneaking);
        // Iron doors and trapdoors pass (`canOpenByHand`), so with an item
        // held its use follows (`redstone_usable` leaves them out).
        // A newly tagged top instrument that reached block placement
        // must not be intercepted here by the note block's tuning action.
        let pass_top = normal == IVec3::Y
            && held.is_some_and(|item| {
                use crate::datapack::game_tags::{ItemTag, item_or};
                item_or(ItemTag::NoteBlockTopInstruments, item, || false)
            })
            && world.get_block(pos).is_some_and(crate::world::gadgets::is_note);
        if !skipped && !pass_top && (held.is_none() || world.redstone_usable(pos)) {
            let used = if world.get_block(pos).is_some_and(|b| b.base() == Block::BELL) {
                world.ring_bell_hit(hit, source)
            } else {
                world.use_redstone_by(pos, source)
            };
            if used {
                return Ok(Some(Used::Redstone { cell: pos }));
            }
        }
        if !skipped {
            world.strike_redstone_ore(pos);
        }
        if !skipped && self.can_use_game_master_blocks() && world.get_block(pos).is_some_and(Block::is_jigsaw) {
            return Ok(Some(Used::EditJigsaw { cell: pos }));
        }
        // v1.5 Track 4: `CommandBlock.useWithoutItem` opens the edit screen
        // for an operator in Creative and passes for anyone else.
        if !skipped
            && world.get_block(pos).is_some_and(|b| crate::world::command_block::owns(b.0))
            && self.can_use_game_master_blocks()
        {
            return Ok(Some(Used::EditCommandBlock { cell: pos }));
        }
        if !skipped && world.get_block(pos).is_some_and(Block::is_structure_block) && self.can_use_game_master_blocks()
        {
            return Ok(Some(Used::EditStructureBlock { cell: pos }));
        }
        if let Some(used) = self.use_colour_block(slot, world, pos, ctx) {
            return Ok(Some(used));
        }
        // v0.15 Track B: `LecternBlock.useItemOn` / `useWithoutItem`. A
        // lectern with a book opens. An empty lectern passes an empty
        // main hand so a book in the off-hand gets its turn.
        if !skipped
            && let Some((_, has_book, _)) = world.get_block(pos).and_then(|b| crate::world::workstations::lectern(b.0))
        {
            if has_book {
                return Ok(Some(Used::Lectern { cell: pos }));
            }
            if held.is_none() && !self.clicks.off {
                return Ok(None);
            }
            if let Some(book) = self.inventory.get(slot).filter(|s| crate::content::books::lectern_book(s.item))
                && can_build
                && world.place_lectern_book(pos, book)
            {
                // `consumeAndReturn`: players with infinite materials keep it.
                if !creative {
                    self.inventory.take_one(slot);
                }
                return Ok(Some(Used::LecternBook { cell: pos }));
            }
            let effect = crate::world::utilities::interact::Effect::Consumed;
            return Ok(Some(Used::Utility { cell: pos, effect }));
        }
        if !skipped
            && let Some(effect) = crate::world::utilities::interact::use_block_in_hand(
                world,
                entities,
                &self.player,
                &mut self.inventory,
                slot,
                self.clicks.off,
                self.mode,
                pos,
                normal,
            )
        {
            use crate::world::utilities::interact::Effect;
            // `RespawnAnchorBlock.useWithoutItem`: the anchor
            // becomes the respawn point, replacing any bed.
            let effect = match effect {
                Effect::AnchorSpawn if !self.set_spawn_anchor(world.generator.dimension, pos) => Effect::Consumed,
                other => other,
            };
            return Ok(Some(Used::Utility { cell: pos, effect }));
        }
        if !skipped && let Some(used) = self.use_jukebox(slot, world, pos) {
            return Ok(Some(used));
        }
        if !skipped && survival_items::use_composter(world, entities, pos, &mut self.inventory, slot, creative) {
            return Ok(Some(Used::Composter { cell: pos }));
        }
        if let Some(used) = self.use_wood_block(slot, world, ctx.sneaking) {
            return Ok(Some(used));
        }
        // A noneditable side or a different player's editor passes. An
        // empty hand and sign applicators have no placement to try.
        if held.is_none_or(super::wood::sign_applicator)
            && world.get_block(pos).and_then(crate::world::wood::signs::sign).is_some()
        {
            return Ok(None);
        }
        // Containers open on right-click; sneaking with a full hand builds
        // against them.
        if !skipped {
            match world.get_block(pos) {
                // `ChestBlock.getMenuProvider`: a chest blocked from above stays shut.
                Some(b) if crate::world::double_chest::state(b).is_some() && !world.chest_opens(pos) => {
                    let effect = crate::world::utilities::interact::Effect::Consumed;
                    return Ok(Some(Used::Utility { cell: pos, effect }));
                }
                // v0.16 Track B: `ShulkerBoxBlock.canOpen`: no room for the lid.
                // v1.1 Track 5: boats, shulkers and still happy ghasts in
                // the way count too.
                Some(b) if crate::world::shulker_box::owns(b.0) && !world.shulker_box_opens_among(pos, entities) => {
                    let effect = crate::world::utilities::interact::Effect::Consumed;
                    return Ok(Some(Used::Utility { cell: pos, effect }));
                }
                // v1.1 Track 5: `createMenu` refuses a hand the lock doesn't
                // match (`BaseContainerBlockEntity`, `BeaconBlockEntity`).
                Some(b)
                    if matches!(
                        crate::world::kept::holder(b),
                        Some(crate::world::kept::Holder::Container | crate::world::kept::Holder::Beacon)
                    ) && !world.may_unlock(pos, self.inventory.get(slot).as_ref(), false) =>
                {
                    world.lock_refused(pos);
                    return Ok(Some(Used::Locked { cell: pos }));
                }
                Some(b)
                    if b == Block::CRAFTING_TABLE
                        || crate::world::furnace::is_furnace(b)
                        || crate::world::chest::is_chest(b)
                        || b.is_brewing_stand()
                        || b == Block::ENCHANTING_TABLE
                        || b.is_anvil()
                        || b.base() == Block::GRINDSTONE
                        || b == Block::SMITHING_TABLE
                        || crate::content::interaction::workstation_screen(b) =>
                {
                    self.unpack_loot(world, pos, slot);
                    return Ok(Some(Used::Screen { cell: pos, block: b }));
                }
                Some(Block::DRAGON_EGG) => {
                    return Ok(Some(Used::EggTeleported { destination: world.teleport_egg(pos) }));
                }
                // `CakeBlock.eat` passes when the player can't eat; with an
                // item held, that item's use follows (a spawn egg, a block).
                Some(b) if b.cake_bites().is_some() && held.is_none() => {
                    if !survival_items::bite_cake(world, pos, &mut self.vitals, creative) {
                        return Ok(None);
                    }
                    return Ok(Some(Used::CakeBitten { cell: pos }));
                }
                Some(b)
                    if b.cake_bites().is_some()
                        && survival_items::bite_cake(world, pos, &mut self.vitals, creative) =>
                {
                    return Ok(Some(Used::CakeBitten { cell: pos }));
                }
                Some(b) if b.is_bed() => return Ok(Some(Used::Bed { cell: pos })),
                Some(b) if held != Some(Item::BONE_MEAL) && world.harvest_by(pos, Some(&self.loot_view(slot))) => {
                    let cave = crate::world::plant_ages::is_cave_vines(b);
                    world.block_cue_sound(
                        pos,
                        if cave { Cue::CaveVinesPickBerries } else { Cue::SweetBerryBushPickBerries },
                    );
                    return Ok(Some(Used::Harvested { cell: pos }));
                }
                // `DoorBlock.useWithoutItem` passes for a door hands can't
                // open (iron); with an item held, that item's use follows.
                Some(b)
                    if (b.is_door() || b.is_gate())
                        && (held.is_none()
                            || !matches!(
                                crate::world::redstone_blocks::component(b),
                                Some(crate::world::redstone_blocks::Component::IronDoor { .. })
                            )) =>
                {
                    let open = toggle_door(world, pos, self.player.forward());
                    return Ok(Some(Used::Door { cell: pos, open }));
                }
                _ => {}
            }
        }
        // v1.1 Track 5: `ItemStack.useOn`: an Adventure player's item works
        // on a block its `can_place_on` names. v1.10 Track 6: lily pads and
        // frogspawn (`PlaceOnFluidBlockItem`) pass `useOn` and place from
        // `use`, which doesn't check, so they go on to `place_held`.
        let on_fluid = held.and_then(|h| h.places()).is_some_and(|b| {
            b == crate::world::overworld_blocks::LILY_PAD || b == crate::world::frog_blocks::FROGSPAWN
        });
        if !on_fluid && !self.may_use_item_on_at(self.inventory.get(slot), world, pos) {
            return Ok(None);
        }
        let Some(before) = self.inventory.get(slot) else {
            return self.use_stack_on(slot, world, entities, ctx, (pos, normal), tool_broken);
        };
        // `MultiPlayerGameMode.performUseItemOn`: the block had its turn, an
        // item cooling down doesn't get one.
        if self.vitals.cooldowns.on(&before) {
            return Ok(None);
        }
        let used = self.use_stack_on(slot, world, entities, ctx, (pos, normal), tool_broken);
        // `ItemStack.useOn`: what its own components leave after a success.
        // TNT and pumpkins take the item themselves (`Block.useItemOn`).
        let blocks_own = |u| matches!(u, Used::FlintFizzled | Used::TntPrimed { .. } | Used::Carved { .. });
        if matches!(used, Ok(Some(u)) if u.succeeded() && !blocks_own(u)) {
            self.after_use(slot, &before, entities);
        }
        used
    }

    /// `Item.useOn` for the stack in `slot`, on the block and face clicked.
    fn use_stack_on(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        ctx: &UseContext,
        (pos, normal): (IVec3, IVec3),
        tool_broken: &mut Option<Item>,
    ) -> Result<Option<Used>, &'static str> {
        let held = self.inventory.get(slot).map(|s| s.item);
        if held == Some(Item::DEBUG_STICK) {
            let feedback = self.debug_stick(slot, world, pos, super::debug_stick::Action::Update, ctx.sneaking);
            return Ok(Some(Used::DebugStick { cell: pos, feedback }));
        }
        let survival = self.mode.is_survival();
        // v0.18 Track 4: `SpawnEggItem.useOn`, after the block's own use
        // passed (containers, doors, berry bushes and the rest come first).
        // A mob under the crosshair that wouldn't breed leaves it unused.
        if let Some(kind) = held.and_then(crate::content::spawn_egg::spawns) {
            if self.mob_target_with(world, entities, slot).is_some() {
                return Ok(None);
            }
            return self.spawn_egg_on_block(slot, kind, world, entities, (pos, normal));
        }
        let wear = |s: &mut Self, amount: u16, broken: &mut Option<Item>| {
            if survival
                && let Some(item) = held
                && s.inventory.wear(slot, amount)
            {
                *broken = Some(item);
            }
        };
        // `FlintAndSteelItem.useOn` and `FireChargeItem.useOn` light candles
        // and candle cakes before setting fire to the cell beside them.
        if matches!(held, Some(Item::FLINT_AND_STEEL | Item::FIRE_CHARGE))
            && world.get_block(pos).is_some_and(crate::world::utilities::campfire::accepts_igniter)
            && world.light_candle(pos)
        {
            if held == Some(Item::FIRE_CHARGE) {
                if survival {
                    self.inventory.take_one(slot);
                }
            } else {
                wear(self, 1, tool_broken);
            }
            return Ok(Some(Used::Ignited { cell: pos, portal: false, charge: held == Some(Item::FIRE_CHARGE) }));
        }
        // `TntBlock.useItemOn`: flint and steel or a fire charge primes TNT
        // in the player's name (`prime(level, pos, player, ..)`, v1.0 gap
        // Track 8e), the charge used up outside creative.
        if matches!(held, Some(Item::FLINT_AND_STEEL | Item::FIRE_CHARGE))
            && !self.skips_blocks(slot, ctx.sneaking)
            && world.get_block(pos) == Some(Block::TNT)
            && world.rules.tnt_explodes
        {
            world.set_block(pos, Block::AIR);
            entities.prime_tnt(pos, false, Some(crate::entity::trident::Owner::Player(self.id)));
            if held == Some(Item::FIRE_CHARGE) {
                if survival {
                    self.inventory.take_one(slot);
                }
            } else {
                wear(self, 1, tool_broken);
            }
            return Ok(Some(Used::TntPrimed { cell: pos }));
        }
        if held == Some(Item::FLINT_AND_STEEL) {
            let at = pos + normal;
            if !world.ignite(at) {
                return Ok(Some(Used::FlintFizzled));
            }
            wear(self, 1, tool_broken);
            let portal = world.get_block(at).is_some_and(Block::is_nether_portal);
            return Ok(Some(Used::Ignited { cell: at, portal, charge: false }));
        }
        // v1.0 gap Track 8f: `FireChargeItem.useOn` sets fire in the cell
        // beside the clicked face where `BaseFireBlock.canBePlacedAt` allows
        // (lighting a portal frame there too), the charge used up outside
        // creative; where fire can't go it does nothing and keeps the
        // charge (`InteractionResult.FAIL`).
        if held == Some(Item::FIRE_CHARGE) {
            let at = pos + normal;
            if !world.ignite(at) {
                return Ok(None);
            }
            if survival {
                self.inventory.take_one(slot);
            }
            let portal = world.get_block(at).is_some_and(Block::is_nether_portal);
            return Ok(Some(Used::Ignited { cell: at, portal, charge: true }));
        }
        if let Some(used) = self.use_item_on(slot, world, entities, ctx, (pos, normal), tool_broken) {
            return Ok(Some(used));
        }
        // v0.16 Track G: `EndCrystalItem.useOn`, on the clicked block
        // whatever face was hit.
        if held == Some(crate::entity::crystal::END_CRYSTAL) {
            let mut players = ctx.others.to_vec();
            players.push(self.player.pos);
            if !entities.place_crystal(world, pos, &players) {
                return Err("an End crystal needs obsidian or bedrock with room above it");
            }
            if survival {
                self.inventory.take_one(slot);
            }
            let at = pos.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
            return Ok(Some(Used::CrystalPlaced { at }));
        }
        // `HangingEntityItem` and `ArmorStandItem`: decorations hang on or
        // stand against the clicked face.
        if let Some(item) = held
            && let Some(placed) = {
                let mut players = ctx.others.to_vec();
                players.push(self.player.pos);
                let yaw = crate::knockback::java_yaw_degrees(self.player.yaw);
                entities.place_decor(world, item, pos, normal, yaw, &players)
            }
        {
            let effect = placed.ok_or("that decoration doesn't fit there")?;
            if survival {
                self.inventory.take_one(slot);
            }
            return Ok(Some(Used::Decor { at: pos.as_dvec3() + DVec3::splat(0.5) + normal.as_dvec3() * 0.5, effect }));
        }
        let result = self.place_held(slot, world, ctx.others)?;
        Ok(Some(Used::Placed(result)))
    }

    /// Candle and cake uses (Java 26.3 `CandleBlock`, `CandleCakeBlock` and
    /// `CakeBlock.useItemOn`): a bare hand puts out a lit candle (or a candle
    /// cake's flame, clicked on the candle), a candle goes onto an uneaten
    /// cake, and a candle cake is eaten from like a cake, dropping its
    /// candle. Flint and steel and fire charges pass to the item.
    fn use_colour_block(&mut self, slot: usize, world: &mut World, pos: IVec3, ctx: &UseContext) -> Option<Used> {
        use crate::world::colour_blocks::candle;
        let block = world.get_block(pos)?;
        let held = self.inventory.get(slot).map(|s| s.item);
        if self.skips_blocks(slot, ctx.sneaking) {
            return None;
        }
        let creative = self.mode.is_creative();
        // `AbstractBedBlock.useWithoutItem`: the adapter applies the straw bed's rules.
        if crate::world::colour_blocks::straw_bed::decode(block.0).is_some() {
            return Some(Used::Bed { cell: pos });
        }
        if candle::decode(block.0).is_some() {
            if held.is_none() && self.mode.can_build() && candle::is_lit(block) && world.extinguish_candle(pos) {
                return Some(Used::CandleExtinguished { cell: pos });
            }
            return None;
        }
        if block == Block::cake(0)
            && let Some(item) = held.filter(|&i| candle::colour_of_item(i).is_some())
        {
            if !self.mode.can_build() || !world.add_candle_to_cake(pos, item) {
                return None;
            }
            if !creative {
                self.inventory.take_one(slot);
            }
            return Some(Used::CandlePlacedOnCake { cell: pos });
        }
        candle::decode_cake(block.0)?;
        if matches!(held, Some(Item::FLINT_AND_STEEL | Item::FIRE_CHARGE)) {
            return None;
        }
        let click_y = self.block_hit_with(world, slot).map_or(0.0, |hit| hit.point.y - pos.y as f64);
        if held.is_none() && candle::candle_hit(click_y) && candle::is_lit(block) && world.extinguish_candle(pos) {
            return Some(Used::CandleExtinguished { cell: pos });
        }
        // `CakeBlock.eat` with the plain cake's state, then the candle drops.
        if !creative && !self.vitals.hunger.can_eat() {
            return None;
        }
        self.vitals.hunger.eat(2, 0.4);
        world.bite_candle_cake(pos).then_some(Used::CakeBitten { cell: pos })
    }

    /// Shovel paths, axe stripping and scraping, hoe tilling, pumpkin carving and bone meal.
    /// v1.9 Track 6: `ItemCooldowns.isOnCooldown` for the stack in `slot`:
    /// the cooldowns the game keeps (ender pearls, wind charges, chorus
    /// fruit, goat horns and a disabled shield), and since v1.14 the
    /// stacks' own.
    pub fn item_cooling_down(&self, slot: usize) -> bool {
        self.stack_cooling_down(self.inventory.get(slot))
    }

    fn stack_cooling_down(&self, stack: Option<crate::inventory::Stack>) -> bool {
        let Some(stack) = stack else { return false };
        if self.vitals.cooldowns.on(&stack) {
            return true;
        }
        let item = stack.item;
        match item {
            Item::ENDER_PEARL => self.vitals.pearl_cooldown > 0.0,
            crate::world::trial::WIND_CHARGE => self.vitals.wind_charge_cooldown > 0.0,
            crate::content::chorus::CHORUS_FRUIT => self.vitals.chorus_cooldown > 0.0,
            Item::SHIELD => self.shield_cooldown() > 0,
            _ => crate::content::goat_horn::instrument(item).is_some() && self.vitals.horn_cooldown > 0.0,
        }
    }

    /// Whether the stack in `slot` is a water potion, splash water or
    /// lingering water, which `PotionItem.useOn` turns into mud with.
    pub fn holds_water_potion(&self, slot: usize) -> bool {
        self.inventory.get(slot).is_some_and(|s| {
            s.item != Item::TIPPED_ARROW
                && s.potion_contents().is_some_and(|c| c.potion == Some(crate::potion::Potion::WATER))
        })
    }

    /// Whether a use now would turn the targeted block into mud, which
    /// keeps a held water potion from being drunk.
    pub fn water_potion_makes_mud(&self, slot: usize, world: &World) -> bool {
        self.holds_water_potion(slot)
            && self.block_target_with(world, slot).is_some_and(|(pos, face)| {
                face != IVec3::NEG_Y
                    && world.get_block(pos).is_some_and(|b| {
                        World::converts_to_mud(b) && self.may_use_item_on_at(self.inventory.get(slot), world, pos)
                    })
            })
    }

    /// v1.9 Track 6: Java 26.4's `PotionItem.useOn`
    /// with a water potion, splash water or lingering water on
    /// `#convertible_to_mud` from any face but the bottom: the block turns
    /// to mud and one bottle is used up (`ItemStack.consume`, none for
    /// infinite materials). Only the drinkable potion's `use_remainder`
    /// leaves a glass bottle (`UseRemainder.convertIntoRemainder`): in the
    /// slot when that was the last one, otherwise into the inventory or
    /// dropped (`Player.handleExtraItemsCreatedOnUse`). Splash and lingering
    /// water leave nothing.
    fn water_potion_on_block(&mut self, slot: usize, world: &mut World, entities: &mut Entities) -> Option<Used> {
        if !self.water_potion_makes_mud(slot, world) {
            return None;
        }
        let (pos, face) = self.block_target_with(world, slot)?;
        // A `use_remainder` of the stack's own is left by `after_use`.
        let stack = self.inventory.get(slot)?;
        let bottle = stack.remainder().filter(|_| stack.own().is_none_or(|o| o.use_remainder.is_none()));
        if !world.water_potion_onto(pos, face) {
            return None;
        }
        if self.mode.is_creative() {
            return Some(Used::Mudded { cell: pos });
        }
        self.inventory.take_one(slot);
        if let Some(bottle) = bottle {
            if self.inventory.get(slot).is_none() {
                self.inventory.slots[slot] = Some(bottle);
            } else if self.inventory.add_stack(bottle) > 0 {
                entities.throw(bottle, self.player.eye(), self.player.forward().as_dvec3());
            }
        }
        Some(Used::Mudded { cell: pos })
    }

    fn use_item_on(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        ctx: &UseContext,
        (pos, normal): (IVec3, IVec3),
        tool_broken: &mut Option<Item>,
    ) -> Option<Used> {
        let item = self.inventory.get(slot)?.item;
        let block = world.get_block(pos)?;
        let survival = self.mode.is_survival();
        // `CushionItem.useOn`: a cushion sits on the top face clicked.
        if let Some(colour) = item.cushion_color() {
            let hit = self.block_hit_with(world, slot)?;
            let at = crate::world::colour_blocks::cushion::placement(world, hit.cell, hit.normal, hit.point)?;
            let quarter = std::f32::consts::FRAC_PI_2;
            let yaw = (self.player.yaw / quarter).round() * quarter;
            let id = entities.place_cushion(colour as u8, at, yaw)?;
            entities.burn_cushion(world, id);
            if let Some(cushion) = entities.cart_mut(id) {
                cushion.sample_light(world);
            }
            if survival {
                self.inventory.take_one(slot);
            }
            return Some(Used::CushionPlaced { at });
        }
        if self.lock_compass(world, entities, slot, pos) {
            return Some(Used::CompassLocked { cell: pos });
        }
        // R15c (AUT-04c): `MapItem.useOn`: a filled map used on a banner
        // toggles its marker (`toggleBanner`); a refusal fails the use.
        if item == Item::FILLED_MAP
            && let Some(banner) = crate::world::colour_blocks::banner::decode(block.0)
        {
            let id = self.inventory.get(slot)?.map_id;
            // v1.1 Track 1: `MapBanner.fromWorld` takes the banner's custom name.
            let name = world.banner_entity(pos).map_or_else(Default::default, |e| e.name);
            if let Some(data) = id.and_then(|id| world.maps.maps.get_mut(&id))
                && !data.toggle_banner(pos, banner.colour, name)
            {
                return None;
            }
            return Some(Used::MapBanner { cell: pos });
        }
        if item == Item::HONEYCOMB && world.wax_copper(pos) {
            if survival {
                self.inventory.take_one(slot);
            }
            return Some(Used::Waxed { cell: pos });
        }
        let tool = item.as_tool().map(|(kind, _)| kind);
        let mut wear = |s: &mut Self| {
            if survival && s.inventory.wear(slot, crate::mining::wear(item, false)) {
                *tool_broken = Some(item);
            }
        };
        let open_above = normal != IVec3::NEG_Y && world.get_block(pos + IVec3::Y).is_some_and(Block::in_air_tag);
        if tool == Some(ToolKind::Shovel)
            && crate::datapack::game_tags::block_or(
                crate::datapack::game_tags::BlockTag::TurnsIntoDirtPath,
                block,
                || flattens(block),
            )
            && open_above
            && world.set_block(pos, Block::DIRT_PATH)
        {
            wear(self);
            return Some(Used::Path { cell: pos });
        }
        // Axes strip stems, hyphae, logs, wood and bamboo blocks, keeping
        // their axis (Java's `block_transformer/axe.json`).
        if tool == Some(ToolKind::Axe)
            && let Some(stripped) =
                crate::world::nether_biome_blocks::stripped(block).or_else(|| crate::world::wood::stripped(block))
            && world.set_block(pos, stripped)
        {
            wear(self);
            return Some(Used::Stripped { cell: pos });
        }
        // The axe's copper `scrape` transformer (Java's block_transformer/axe.json).
        if tool == Some(ToolKind::Axe) {
            // R4: whether the axe takes wax off (`AXE_WAX_OFF`) or scrapes
            // (`AXE_SCRAPE`).
            let wax_off = crate::world::copper::waxed(block);
            if world.scrape_copper(pos) {
                wear(self);
                return Some(Used::Scraped { cell: pos, wax_off });
            }
        }
        if tool == Some(ToolKind::Hoe) {
            if crate::datapack::game_tags::block_or(
                crate::datapack::game_tags::BlockTag::TurnsIntoFarmland,
                block,
                || matches!(block, Block::GRASS | Block::SNOWY_GRASS | Block::DIRT_PATH | Block::DIRT),
            ) && open_above
                && world.set_block(pos, Block::FARMLAND)
            {
                wear(self);
                return Some(Used::Tilled { cell: pos });
            }
            // v1.14 Track 2: coarse dirt becomes dirt first.
            if block == crate::world::overworld_blocks::COARSE_DIRT && open_above && world.set_block(pos, Block::DIRT) {
                wear(self);
                return Some(Used::Tilled { cell: pos });
            }
            // v1.8 Track 1: `block_transformer/hoe`'s rooted dirt (any face):
            // dirt, and `till/rooted_dirt`'s hanging roots out of the
            // clicked face (`DropStrategy.CLICKED_FACE`), the loot first.
            if block == crate::world::overworld_blocks::ROOTED_DIRT {
                let by = self.loot_view(slot);
                let stacks = world
                    .pack_block_interact("minecraft:till/rooted_dirt", pos, block, self.inventory.get(slot), Some(&by))
                    .unwrap_or_else(|| {
                        vec![crate::inventory::Stack::new(
                            Item::from_block(crate::world::overworld_blocks::HANGING_ROOTS),
                            1,
                        )]
                    });
                if world.set_block(pos, Block::DIRT) {
                    if world.tile_drops() {
                        for stack in stacks {
                            entities.pop_from_face(stack, pos, normal);
                        }
                    }
                    wear(self);
                    return Some(Used::Tilled { cell: pos });
                }
            }
            return None;
        }
        // v1.1 Track 4 (FOO-02): `ShearsItem.useOn`: a weeping or twisting
        // vine's tip below `GrowingPlantHeadBlock.MAX_AGE` goes to it
        // (`getMaxAgeState`), so it never grows again; one point of wear.
        // v1.2 Track 8: kelp and cave vine heads too, keeping a cave vine's
        // berries.
        if item == Item::SHEARS
            && let Some((kind, age)) = crate::world::plant_ages::head(block.canonical())
            && age < crate::world::plant_ages::MAX_AGE
            && world.set_block(pos, kind.at(crate::world::plant_ages::MAX_AGE))
        {
            if survival && self.inventory.wear(slot, 1) {
                *tool_broken = Some(item);
            }
            return Some(Used::Cropped { cell: pos });
        }
        if item == Item::SHEARS
            && let Some((vine, Some(age))) = crate::world::nether_biome_blocks::Vine::of(block)
            && age < crate::world::nether_biome_blocks::VINE_MAX_AGE
            && world.set_block(pos, vine.head(crate::world::nether_biome_blocks::VINE_MAX_AGE))
        {
            if survival && self.inventory.wear(slot, 1) {
                *tool_broken = Some(item);
            }
            return Some(Used::Cropped { cell: pos });
        }
        // `PumpkinBlock.useItemOn`.
        if item == Item::SHEARS && block == Block::PUMPKIN && !self.skips_blocks(slot, ctx.sneaking) {
            let facing = Facing::toward(self.player.forward());
            // v1.8 Track 1: a pack's `carve/pumpkin` replaces the seeds.
            let by = self.loot_view(slot);
            let tool = self.inventory.get(slot);
            let pack = world.pack_block_interact("minecraft:carve/pumpkin", pos, block, tool, Some(&by));
            if world.set_block(pos, Block::CARVED_PUMPKIN.with_facing(facing)) {
                if survival && self.inventory.wear(slot, 1) {
                    *tool_broken = Some(item);
                }
                let seeds = pack.unwrap_or_else(|| vec![crate::inventory::Stack::new(Item::PUMPKIN_SEEDS, 4)]);
                for stack in seeds {
                    entities.drop_from_block(stack, pos);
                }
                return Some(Used::Carved { cell: pos });
            }
        }
        if item == Item::BONE_MEAL
            && let Some(cell) = world.use_bone_meal_on(pos, normal)
        {
            if survival {
                self.inventory.take_one(slot);
            }
            return Some(Used::BoneMeal { cell });
        }
        None
    }
}

/// `#turns_into_dirt_path`: what a shovel makes a path of.
fn flattens(b: Block) -> bool {
    use crate::world::overworld_blocks::{COARSE_DIRT, MYCELIUM, PODZOL, ROOTED_DIRT};
    let b = crate::world::snowy::snowy_of(b).map_or(b, |(plain, _)| plain);
    matches!(b, Block::GRASS | Block::DIRT | PODZOL | COARSE_DIRT | MYCELIUM | ROOTED_DIRT)
}

/// The item pick-block (middle click) looks for: crops give seeds, and
/// farmland and lit furnaces their plain blocks.
pub fn picked_item(block: Block) -> Item {
    if let Some(item) = crate::world::utilities::picked(block) {
        return item;
    }
    if matches!(
        crate::world::redstone_blocks::component(block),
        Some(crate::world::redstone_blocks::Component::Wire(_))
    ) {
        return Item::REDSTONE;
    }
    match block.base() {
        Block::LIT_FURNACE => Block::FURNACE.into(),
        Block::LIT_SMOKER => Block::SMOKER.into(),
        Block::LIT_BLAST_FURNACE => Block::BLAST_FURNACE.into(),
        Block::FARMLAND | Block::WET_FARMLAND => Block::DIRT.into(),
        b if crate::world::sniffer_plants::picked(b).is_some() => crate::world::sniffer_plants::picked(b).unwrap(),
        b if crate::world::crops::stem(b).is_some() => crate::world::crops::stem(b).unwrap().0.seed(),
        b if matches!(b.as_crop(), Some((crate::world::block::Crop::Beetroot, _))) => Item::BEETROOT_SEEDS,
        b if matches!(b.as_crop(), Some((crate::world::block::Crop::Wheat, _))) => Item::WHEAT_SEEDS,
        b if matches!(b.as_crop(), Some((crate::world::block::Crop::Carrot, _))) => Item::CARROT,
        b if matches!(b.as_crop(), Some((crate::world::block::Crop::Potato, _))) => Item::POTATO,
        b if b.wart_age().is_some() => Item::NETHER_WART,
        crate::world::nether_biome_blocks::WEEPING_VINES_PLANT => {
            crate::world::nether_biome_blocks::WEEPING_VINES.into()
        }
        crate::world::nether_biome_blocks::TWISTING_VINES_PLANT => {
            crate::world::nether_biome_blocks::TWISTING_VINES.into()
        }
        Block::OAK_DOOR => Item::OAK_DOOR,
        // `CandleCakeBlock.getCloneItemStack`.
        b if crate::world::colour_blocks::candle::decode_cake(b.0).is_some() => Item::CAKE,
        b if let Some(c) = b.bed_color() => c.bed(),
        b => b.into(),
    }
}

/// What pick-block did to the hotbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The item is already in this hotbar slot; select it.
    Select(usize),
    /// The selected slot now holds it (swapped from the main grid, or a
    /// fresh Creative stack).
    Replaced,
}

/// Where a pick would get its stack, before changing the inventory.
enum PickSource {
    Hotbar(usize),
    Main(usize),
    Creative(Stack),
}

impl PlayerSession {
    /// Both ends of a LAN pick must use the same main-hand ray and match
    /// the same components. The guest sends its selection on every input.
    fn pick_source(&self, selected: usize, world: &World) -> Option<PickSource> {
        if selected >= HOTBAR_SLOTS || !self.mode.can_interact() || self.vitals.is_dead() || self.sleeping.is_some() {
            return None;
        }
        let (pos, _) = self.block_target_with(world, selected)?;
        let b = world.get_block(pos).filter(|b| !b.is_fire())?;
        let item = picked_item(b);
        // `getCloneItemStack`: match components as well as the item for
        // statues, decorated pots and lights. A light copies only its level.
        let special = if let Some(level) = b.light_level() {
            let state = serde_json::json!({"level": level.to_string()});
            Some(Stack::new(item, 1).with_own("block_state", Some(&state)).ok()?)
        } else {
            world.copper_golem_statue_item(pos).or_else(|| world.pot_item_at(pos))
        };
        let found = if let Some(stack) = special {
            self.inventory.slots.iter().position(|s| s.is_some_and(|s| s.stacks_with(&stack)))
        } else {
            self.inventory.find(item)
        };
        match found {
            Some(i) if i < HOTBAR_SLOTS => Some(PickSource::Hotbar(i)),
            Some(i) => Some(PickSource::Main(i)),
            None if self.mode.is_creative() => {
                Some(PickSource::Creative(special.unwrap_or_else(|| Stack::new(item, item.max_stack()))))
            }
            None => None,
        }
    }

    /// The part a LAN guest can predict. Swaps and Creative stacks wait for
    /// the host's inventory update.
    pub fn pick_hotbar_slot(&self, selected: usize, world: &World) -> Option<usize> {
        match self.pick_source(selected, world)? {
            PickSource::Hotbar(i) => Some(i),
            _ => None,
        }
    }

    /// Middle click on the targeted block: find its item in the inventory,
    /// or conjure a stack in Creative.
    pub fn pick_block(&mut self, selected: usize, world: &World) -> Option<Pick> {
        match self.pick_source(selected, world)? {
            PickSource::Hotbar(i) => return Some(Pick::Select(i)),
            PickSource::Main(i) => self.inventory.slots.swap(i, selected),
            PickSource::Creative(stack) => self.inventory.slots[selected] = Some(stack),
        }
        self.cancel_consumption();
        Some(Pick::Replaced)
    }
}

/// Opens or closes a door (both halves) or fence gate for a player looking
/// along `forward`. Returns the new open state, or `None` for an iron door,
/// which only redstone moves.
pub fn toggle_door(world: &mut World, pos: IVec3, forward: glam::Vec3) -> Option<bool> {
    let b = world.get_block(pos)?;
    if matches!(
        crate::world::redstone_blocks::component(b),
        Some(crate::world::redstone_blocks::Component::IronDoor { .. })
    ) {
        return None;
    }
    match b.shaped() {
        Some(Shaped::Door { mut facing, mut open, upper }) => {
            let other = if upper { pos - IVec3::Y } else { pos + IVec3::Y };
            let partner = world.get_block(other).filter(|o| o.is_door());
            // A wood door's upper half does not store facing, so the
            // lower half is the one that flips.
            if upper
                && let Some(lower) = partner
                && let Some(Shaped::Door { facing: f, open: o, upper: false }) = lower.shaped()
            {
                facing = f;
                open = o;
            }
            world.set_block(pos, b.toggled(facing));
            if let Some(o) = partner {
                world.set_block(other, o.toggled(facing));
            }
            Some(!open)
        }
        Some(Shaped::Gate { facing, open }) => {
            // A gate swings away from whoever opens it.
            let toward = Facing::toward(forward);
            let facing = if !open && toward.along_x() == facing.along_x() { toward } else { facing };
            world.set_block(pos, b.toggled(facing));
            Some(!open)
        }
        _ => None,
    }
}

/// Whether opening the container at `cell` posts `container_open`: the
/// first viewer of a chest, trapped, copper or ender chest or a barrel
/// (`ContainerOpenersCounter`), or a shulker box (`startOpen`).
fn opens_with_event(world: &World, cell: IVec3, block: Block) -> bool {
    let counted = crate::world::chest::is_chest(block)
        && !matches!(
            crate::world::redstone_blocks::component(block),
            Some(
                crate::world::redstone_blocks::Component::Dispenser { .. }
                    | crate::world::redstone_blocks::Component::Hopper { .. }
            )
        );
    counted && !world.container_has_viewers(cell)
}
