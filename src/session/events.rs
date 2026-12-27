//! v1.4: what players did, reported once and read by the statistics
//! (`session::stats`) and the advancement triggers (`session::advancements`).
//!
//! A player's own code calls [`PlayerSession::record`]. Entity and world code
//! has no session to call: it reports into its [`Reports`], which every
//! player reads on their next tick.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};

use glam::{DVec3, IVec3};

use super::{PlayerSession, stats::Custom};
use crate::{
    entity::{Entities, MobKind, PlayerId},
    inventory::Stack,
    item::Item,
    rules::GameMode,
    world::{World, block::Block, terrain::Dimension},
};

#[derive(Clone, Debug)]
pub enum PlayerEvent {
    /// `Stats.BLOCK_MINED`.
    Mined(Block),
    /// `Stats.ITEM_CRAFTED`, with how many.
    Crafted(Item, u32),
    /// `Stats.ITEM_USED`.
    Used(Item),
    /// `Stats.ITEM_BROKEN`.
    Broke(Item),
    /// `Stats.ITEM_PICKED_UP`, with how many.
    PickedUp(Stack, u32),
    /// `Stats.ITEM_DROPPED`, with how many.
    Dropped(Stack, u32),
    /// `Stats.ENTITY_KILLED`.
    Killed(MobKind),
    /// The Ender Dragon, which isn't a [`MobKind`].
    KilledDragon,
    /// `Stats.ENTITY_KILLED_BY`.
    KilledBy(MobKind),
    KilledByDragon,
    KilledByPlayer,
    /// One of `CriteriaTriggers` fired for this player.
    Trigger(Box<Fact>),
}

/// What a player did that only the entities saw (a kill, a catch).
#[derive(Clone, Debug)]
pub enum Deed {
    Event(PlayerEvent),
    Stat(Custom),
}

macro_rules! triggers {
    ($($name:ident $id:literal [$($field:literal)*],)*) => {
        /// `CriteriaTriggers`, the ones an advancement of the game listens to.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Trigger { $($name,)* }

        impl Trigger {
            pub const ALL: &'static [Trigger] = &[$(Trigger::$name,)*];

            /// Java's id, without its namespace.
            pub fn id(self) -> &'static str {
                match self { $(Trigger::$name => $id,)* }
            }

            /// The conditions its events carry the facts for (beside `player`,
            /// which every trigger has). A criterion with another one is
            /// refused when the data is read.
            pub fn fields(self) -> &'static [&'static str] {
                match self { $(Trigger::$name => &[$($field,)*],)* }
            }
        }
    };
}

triggers! {
    AllayDropItemOnBlock "allay_drop_item_on_block" ["location"],
    AvoidVibration "avoid_vibration" [],
    BeeNestDestroyed "bee_nest_destroyed" ["blocks" "item" "num_bees_inside"],
    BredAnimals "bred_animals" ["child" "parent" "partner"],
    BrewedPotion "brewed_potion" [],
    ChangedDimension "changed_dimension" ["to"],
    ChanneledLightning "channeled_lightning" ["victims"],
    ConstructBeacon "construct_beacon" ["level"],
    ConsumeItem "consume_item" ["item"],
    CrafterRecipeCrafted "crafter_recipe_crafted" ["recipes"],
    CuredZombieVillager "cured_zombie_villager" [],
    EffectsChanged "effects_changed" ["effects" "source"],
    EnchantedItem "enchanted_item" [],
    EnterBlock "enter_block" ["blocks"],
    EntityHurtPlayer "entity_hurt_player" ["damage"],
    EntityKilledPlayer "entity_killed_player" [],
    FallAfterExplosion "fall_after_explosion" ["cause" "distance"],
    FallFromHeight "fall_from_height" ["distance" "start_position"],
    FilledBucket "filled_bucket" ["item"],
    FishingRodHooked "fishing_rod_hooked" ["item"],
    HeroOfTheVillage "hero_of_the_village" [],
    InventoryChanged "inventory_changed" ["items"],
    ItemDurabilityChanged "item_durability_changed" ["item"],
    ItemUsedOnBlock "item_used_on_block" ["location"],
    KillMobNearSculkCatalyst "kill_mob_near_sculk_catalyst" [],
    KilledByArrow "killed_by_arrow" ["fired_from_weapon" "unique_entity_types" "victims"],
    Levitation "levitation" ["distance"],
    LightningStrike "lightning_strike" ["bystander" "lightning"],
    Location "location" [],
    NetherTravel "nether_travel" ["distance"],
    PlacedBlock "placed_block" ["location"],
    PlayerGeneratesContainerLoot "player_generates_container_loot" ["loot_tables"],
    PlayerHurtEntity "player_hurt_entity" ["damage"],
    PlayerInteractedWithEntity "player_interacted_with_entity" ["entity" "item"],
    PlayerKilledEntity "player_killed_entity" ["entity" "killing_blow"],
    PlayerShearedEquipment "player_sheared_equipment" ["entity" "item"],
    RecipeCrafted "recipe_crafted" ["ingredients" "recipes"],
    RecipeUnlocked "recipe_unlocked" ["recipe"],
    RideEntityInLava "ride_entity_in_lava" ["distance"],
    ShotCrossbow "shot_crossbow" ["item"],
    SleptInBed "slept_in_bed" [],
    SlideDownBlock "slide_down_block" ["blocks"],
    SpearMobs "spear_mobs" ["count"],
    StartedRiding "started_riding" [],
    SummonedEntity "summoned_entity" ["entity"],
    TameAnimal "tame_animal" ["entity"],
    TargetHit "target_hit" ["projectile" "signal_strength"],
    ThrownItemPickedUpByEntity "thrown_item_picked_up_by_entity" ["entity" "item"],
    ThrownItemPickedUpByPlayer "thrown_item_picked_up_by_player" ["entity"],
    UsedTotem "used_totem" ["item"],
    UsingItem "using_item" ["item"],
    VillagerTrade "villager_trade" [],
}

/// An entity as it was when a trigger fired, with what the advancements'
/// predicates read.
#[derive(Clone, Debug, Default)]
pub struct Subject {
    /// Its Java type, with spaces (`MobKind::name`).
    pub kind: &'static str,
    pub pos: DVec3,
    pub dimension: Dimension,
    pub baby: bool,
    /// A frog's, cat's or wolf's variant.
    pub variant: &'static str,
    pub head: Option<Stack>,
    pub body: Option<Stack>,
    /// `LightningBolt.getBlocksSetOnFire`.
    pub fires: u32,
}

impl Subject {
    pub fn new(kind: &'static str, pos: DVec3) -> Self {
        Self { kind, pos, ..Self::default() }
    }
}

/// A hit, as `DamagePredicate` and `DamageSourcePredicate` read it.
#[derive(Clone, Copy, Debug)]
pub struct Blow {
    /// The damage type's Java id.
    pub damage: &'static str,
    /// `DamageSource.getDirectEntity`'s type, with spaces.
    pub direct: &'static str,
    /// What the direct entity holds in its main hand.
    pub weapon: Option<Stack>,
    /// The original damage for ENTITY_HURT_PLAYER, before blocking and armor.
    pub dealt: f32,
    pub blocked: bool,
}

impl Blow {
    pub const fn new(damage: &'static str, direct: &'static str) -> Self {
        Self { damage, direct, weapon: None, dealt: 0.0, blocked: false }
    }
}

/// What a trigger fired with. Each trigger fills in what its conditions
/// ([`Trigger::fields`]) read.
#[derive(Clone, Debug)]
pub struct Fact {
    pub trigger: Trigger,
    pub item: Option<Stack>,
    /// The ingredients of a craft.
    pub items: Vec<Stack>,
    /// The entity the trigger is about: the child, source, cause, projectile
    /// or bystander where Java's condition has that name.
    pub entity: Option<Subject>,
    /// The victims, the parents, or the lightning bolt.
    pub others: Vec<Subject>,
    pub blow: Option<Blow>,
    /// The cell and the block state that was there.
    pub at: Option<(IVec3, Block)>,
    /// A loot table's or recipe's id.
    pub id: String,
    /// Bees, beacon levels, signal strength or mobs.
    pub count: u32,
    /// Where it started, for `distance`.
    pub from: Option<DVec3>,
    pub dimension: Option<Dimension>,
}

impl Trigger {
    pub fn fact(self) -> Fact {
        Fact {
            trigger: self,
            item: None,
            items: Vec::new(),
            entity: None,
            others: Vec::new(),
            blow: None,
            at: None,
            id: String::new(),
            count: 0,
            from: None,
            dimension: None,
        }
    }

    pub fn item(self, item: Stack) -> Fact {
        Fact { item: Some(item), ..self.fact() }
    }

    pub fn entity(self, entity: Subject) -> Fact {
        Fact { entity: Some(entity), ..self.fact() }
    }
}

/// The Java id of `stack`'s item, without its namespace.
pub fn java_id(stack: &Stack) -> String {
    let id = crate::content::advanced_tooltip::java_id(stack);
    id.strip_prefix("minecraft:").map_or(id.clone(), str::to_string)
}

impl From<Fact> for PlayerEvent {
    fn from(fact: Fact) -> Self {
        Self::Trigger(Box::new(fact))
    }
}

/// Who a report is for.
#[derive(Clone, Copy, Debug)]
pub enum To {
    Player(PlayerId),
    /// Every player but spectators whose box meets this one
    /// (`getEntitiesOfClass`).
    Near(DVec3, DVec3),
}

/// The order of every report ever made, so a player reads each once
/// whichever level it comes from.
static NEXT: AtomicU64 = AtomicU64::new(1);

/// Reports kept: far more than a tick makes. Older ones go unread.
const KEPT: usize = 1024;

/// What entity or world code saw players do.
#[derive(Debug, Default)]
pub struct Reports(VecDeque<(u64, To, PlayerEvent)>);

impl Reports {
    pub fn push(&mut self, to: To, event: impl Into<PlayerEvent>) {
        if self.0.len() == KEPT {
            self.0.pop_front();
        }
        self.0.push_back((NEXT.fetch_add(1, Ordering::Relaxed), to, event.into()));
    }

    /// For the player `id`.
    pub fn to(&mut self, id: PlayerId, event: impl Into<PlayerEvent>) {
        self.push(To::Player(id), event);
    }

    /// Takes the reports for single players out of another level's, which
    /// no player ticks in.
    pub fn adopt(&mut self, other: &mut Reports) {
        for (_, to, event) in other.0.drain(..) {
            if matches!(to, To::Player(_)) {
                self.push(to, event);
            }
        }
    }

    /// Where reading starts for a new player.
    pub(super) fn now() -> u64 {
        NEXT.load(Ordering::Relaxed)
    }

    fn since(&self, seen: u64) -> impl Iterator<Item = (&To, &PlayerEvent)> {
        let new = self.0.iter().rev().take_while(|r| r.0 >= seen).count();
        self.0.range(self.0.len() - new..).map(|(_, to, event)| (to, event))
    }
}

impl PlayerSession {
    /// Reports something this player did. Cheap and allocation-free enough
    /// for hot paths; the advancement triggers read it on the next tick.
    pub fn record(&mut self, event: impl Into<PlayerEvent>) {
        let event = event.into();
        self.stats.record(&event);
        if let PlayerEvent::Crafted(item, count) = event {
            self.tell_crafted(item, count);
        }
        self.events.push(event);
    }

    /// `ItemEntity.playerTouch` for the items this player touches: what fits
    /// goes into the inventory. Returns whether anything did.
    pub fn pick_up_items(&mut self, entities: &mut Entities) -> bool {
        let _by = entities.mods.acting_player(self.id);
        let picker = crate::entity::item::Picker::from(&*self);
        let refused = entities.refuse_pickups(picker, self.player.pos, &self.inventory);
        entities.report_pickups(picker, self.player.pos, &self.inventory);
        let picked = entities.pick_up_items_by(picker, self.player.pos, &mut self.inventory);
        if refused {
            entities.release_refused_items();
        }
        for &stack in &picked {
            // The whole stack counts, even when only part of it fits.
            self.record(PlayerEvent::PickedUp(stack, u32::from(stack.count)));
        }
        !picked.is_empty()
    }

    /// `Equippable.swapWithEquipmentSlot`: puts the held armour on.
    pub fn equip_held(&mut self, slot: usize, world: &World, entities: &mut Entities) -> bool {
        let stack = self.inventory.get(slot);
        if self.item_cooling_down(slot) || stack.is_none_or(|s| s.equip_piece().is_none()) {
            return false;
        }
        let held = stack.map(|s| s.item);
        let hit = self.block_hit_with(world, slot);
        let (mode, sneaking) = (self.mode, self.player.sneaking);
        let equip = |inventory: &mut crate::inventory::Inventory| {
            crate::survival_items::equip_armor_at(inventory, slot, mode, world, hit, sneaking)
        };
        // v1.13 Track 5: a mod is asked once it is sure to go on.
        if self.mods.wants_before(crate::mods::Event::ItemUsed)
            && equip(&mut self.inventory.clone())
            && self.refuses_item(stack, false, None)
        {
            return false;
        }
        let did = equip(&mut self.inventory);
        if let Some(item) = held.filter(|_| did) {
            self.tell_item_used(stack, false, None, true);
            self.record(PlayerEvent::Used(item));
        }
        if let Some(before) = stack.filter(|_| did) {
            self.after_use(slot, &before, entities);
        }
        did
    }

    /// `ItemStack.hurtEnemy`: hitting a living target with a weapon uses it.
    pub fn count_hit(&mut self, held: Option<Stack>) {
        if let Some(stack) = held.filter(Stack::is_weapon) {
            self.record(PlayerEvent::Used(stack.item));
        }
    }

    /// `MerchantResultSlot.onTake`'s statistics for a trade that gave
    /// `result`.
    pub fn count_trade(&mut self, result: Stack) {
        self.record(PlayerEvent::Crafted(result.item, u32::from(result.count)));
        self.stats.award(Custom::TradedWithVillager);
    }

    /// Takes over what the entities saw this player do. Every adapter calls
    /// it right before [`Self::tick_progress`].
    pub fn settle_deeds(&mut self, entities: &mut Entities) {
        for item in self.inventory.take_broken() {
            self.record(PlayerEvent::Broke(item));
        }
        for deed in entities.deeds.take(self.id) {
            match deed {
                Deed::Event(event) => self.record(event),
                Deed::Stat(stat) => self.stats.award(stat),
            }
        }
    }

    /// Forgets the events of a session whose statistics another game keeps
    /// (a LAN guest's own, which the host runs).
    pub fn drop_progress(&mut self) {
        self.events.clear();
        self.inventory.take_broken();
    }

    /// Every adapter calls it once a tick, for players this game owns (not a
    /// LAN guest's own session, which the host runs).
    pub fn tick_progress(&mut self, world: &World, entities: &Entities) {
        self.tick_statistics();
        let (lo, hi) = self.player.collision_shape().aabb(self.player.pos);
        for (to, event) in entities.reports.since(self.reports_seen).chain(world.reports.since(self.reports_seen)) {
            let mine = match *to {
                To::Player(id) => id == self.id,
                To::Near(min, max) => self.mode != GameMode::Spectator && lo.cmplt(max).all() && hi.cmpgt(min).all(),
            };
            if mine {
                self.events.push(event.clone());
            }
        }
        self.reports_seen = Reports::now();
        self.tick_advancements(world, entities);
        self.events.clear();
    }
}
