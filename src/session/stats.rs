//! v1.4 Track 1: Java 26.3's statistics (`Stats`, `StatsCounter`): what a
//! player did, counted by the shared session paths ([`super::events`]) and
//! saved with the player.
//!
//! Java names every statistic by a type and a registry entry. Here a custom
//! statistic is a [`Custom`] and an item, block or entity type is its
//! position in Java's registry ([`registry`]), so counting allocates nothing.

use std::{
    collections::{BTreeMap, HashMap},
    sync::OnceLock,
};

use glam::DVec3;

use super::{
    PlayerSession,
    events::{Deed, PlayerEvent},
};
use crate::{
    entity::{Entities, MobKind},
    inventory::Stack,
    item::Item,
    world::block::Block,
};

macro_rules! custom {
    ($($name:ident, $id:literal, $format:ident, $label:literal;)*) => {
        /// `Stats.CUSTOM`, in registry order.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Custom { $($name),* }

        impl Custom {
            pub const ALL: &'static [Custom] = &[$(Custom::$name),*];

            /// Java's identifier without its namespace, which saves use.
            pub fn id(self) -> &'static str {
                match self { $(Custom::$name => $id),* }
            }

            /// The English name the Statistics screen shows.
            pub fn label(self) -> &'static str {
                match self { $(Custom::$name => $label),* }
            }

            pub fn format(self) -> Format {
                match self { $(Custom::$name => Format::$format),* }
            }
        }
    };
}

custom! {
    LeaveGame, "leave_game", Count, "Games Quit";
    PlayTime, "play_time", Time, "Time Played";
    TotalWorldTime, "total_world_time", Time, "Time with World Open";
    TimeSinceDeath, "time_since_death", Time, "Time Since Last Death";
    TimeSinceRest, "time_since_rest", Time, "Time Since Last Rest";
    SneakTime, "sneak_time", Time, "Sneak Time";
    WalkOneCm, "walk_one_cm", Distance, "Distance Walked";
    CrouchOneCm, "crouch_one_cm", Distance, "Distance Crouched";
    SprintOneCm, "sprint_one_cm", Distance, "Distance Sprinted";
    WalkOnWaterOneCm, "walk_on_water_one_cm", Distance, "Distance Walked on Water";
    FallOneCm, "fall_one_cm", Distance, "Distance Fallen";
    ClimbOneCm, "climb_one_cm", Distance, "Distance Climbed";
    FlyOneCm, "fly_one_cm", Distance, "Distance Flown";
    WalkUnderWaterOneCm, "walk_under_water_one_cm", Distance, "Distance Walked under Water";
    MinecartOneCm, "minecart_one_cm", Distance, "Distance by Minecart";
    BoatOneCm, "boat_one_cm", Distance, "Distance by Boat";
    PigOneCm, "pig_one_cm", Distance, "Distance by Pig";
    HappyGhastOneCm, "happy_ghast_one_cm", Distance, "Distance by Happy Ghast";
    HorseOneCm, "horse_one_cm", Distance, "Distance by Horse";
    AviateOneCm, "aviate_one_cm", Distance, "Distance by Elytra";
    SwimOneCm, "swim_one_cm", Distance, "Distance Swum";
    StriderOneCm, "strider_one_cm", Distance, "Distance by Strider";
    NautilusOneCm, "nautilus_one_cm", Distance, "Distance by Nautilus";
    Jump, "jump", Count, "Jumps";
    Drop, "drop", Count, "Items Dropped";
    DamageDealt, "damage_dealt", Tenths, "Damage Dealt";
    DamageDealtAbsorbed, "damage_dealt_absorbed", Tenths, "Damage Dealt (Absorbed)";
    DamageDealtResisted, "damage_dealt_resisted", Tenths, "Damage Dealt (Resisted)";
    DamageTaken, "damage_taken", Tenths, "Damage Taken";
    DamageBlockedByShield, "damage_blocked_by_shield", Tenths, "Damage Blocked by Shield";
    DamageAbsorbed, "damage_absorbed", Tenths, "Damage Absorbed";
    DamageResisted, "damage_resisted", Tenths, "Damage Resisted";
    Deaths, "deaths", Count, "Number of Deaths";
    MobKills, "mob_kills", Count, "Mob Kills";
    AnimalsBred, "animals_bred", Count, "Animals Bred";
    PlayerKills, "player_kills", Count, "Player Kills";
    FishCaught, "fish_caught", Count, "Fish Caught";
    TalkedToVillager, "talked_to_villager", Count, "Talked to Villagers";
    TradedWithVillager, "traded_with_villager", Count, "Traded with Villagers";
    EatCakeSlice, "eat_cake_slice", Count, "Cake Slices Eaten";
    FillCauldron, "fill_cauldron", Count, "Cauldrons Filled";
    UseCauldron, "use_cauldron", Count, "Water Taken from Cauldron";
    CleanArmor, "clean_armor", Count, "Armor Pieces Cleaned";
    CleanBanner, "clean_banner", Count, "Banners Cleaned";
    CleanShulkerBox, "clean_shulker_box", Count, "Shulker Boxes Cleaned";
    InteractWithBrewingstand, "interact_with_brewingstand", Count, "Interactions with Brewing Stand";
    InteractWithBeacon, "interact_with_beacon", Count, "Interactions with Beacon";
    InspectDropper, "inspect_dropper", Count, "Droppers Searched";
    InspectHopper, "inspect_hopper", Count, "Hoppers Searched";
    InspectDispenser, "inspect_dispenser", Count, "Dispensers Searched";
    PlayNoteblock, "play_noteblock", Count, "Note Blocks Played";
    TuneNoteblock, "tune_noteblock", Count, "Note Blocks Tuned";
    PotFlower, "pot_flower", Count, "Plants Potted";
    TriggerTrappedChest, "trigger_trapped_chest", Count, "Trapped Chests Triggered";
    OpenEnderchest, "open_enderchest", Count, "Ender Chests Opened";
    EnchantItem, "enchant_item", Count, "Items Enchanted";
    PlayRecord, "play_record", Count, "Music Discs Played";
    InteractWithFurnace, "interact_with_furnace", Count, "Interactions with Furnace";
    InteractWithCraftingTable, "interact_with_crafting_table", Count, "Interactions with Crafting Table";
    OpenChest, "open_chest", Count, "Chests Opened";
    SleepInBed, "sleep_in_bed", Count, "Times Slept in a Bed";
    SleepInStrawBed, "sleep_in_straw_bed", Count, "Times Slept in a Straw Bed";
    OpenShulkerBox, "open_shulker_box", Count, "Shulker Boxes Opened";
    OpenBarrel, "open_barrel", Count, "Barrels Opened";
    InteractWithBlastFurnace, "interact_with_blast_furnace", Count, "Interactions with Blast Furnace";
    InteractWithSmoker, "interact_with_smoker", Count, "Interactions with Smoker";
    InteractWithLectern, "interact_with_lectern", Count, "Interactions with Lectern";
    InteractWithCampfire, "interact_with_campfire", Count, "Interactions with Campfire";
    InteractWithCartographyTable, "interact_with_cartography_table", Count, "Interactions with Cartography Table";
    InteractWithLoom, "interact_with_loom", Count, "Interactions with Loom";
    InteractWithStonecutter, "interact_with_stonecutter", Count, "Interactions with Stonecutter";
    BellRing, "bell_ring", Count, "Bells Rung";
    RaidTrigger, "raid_trigger", Count, "Raids Triggered";
    RaidWin, "raid_win", Count, "Raids Won";
    InteractWithAnvil, "interact_with_anvil", Count, "Interactions with Anvil";
    InteractWithGrindstone, "interact_with_grindstone", Count, "Interactions with Grindstone";
    TargetHit, "target_hit", Count, "Targets Hit";
    InteractWithSmithingTable, "interact_with_smithing_table", Count, "Interactions with Smithing Table";
}

/// `StatFormatter`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Count,
    /// Damage, counted in tenths of a health point.
    Tenths,
    /// Centimetres.
    Distance,
    /// Ticks.
    Time,
}

/// `value` with two decimals, as Java's `DecimalFormat("########0.00")`
/// (half to even on the number's exact value).
fn decimal(value: f64) -> String {
    format!("{value:.2}")
}

impl Format {
    pub fn text(self, value: u32) -> String {
        match self {
            Format::Count => {
                let digits = value.to_string();
                let mut out = String::with_capacity(digits.len() + digits.len() / 3);
                for (i, c) in digits.chars().enumerate() {
                    if i > 0 && (digits.len() - i).is_multiple_of(3) {
                        out.push(',');
                    }
                    out.push(c);
                }
                out
            }
            Format::Tenths => decimal(f64::from(value) * 0.1),
            Format::Distance => {
                let metres = f64::from(value) / 100.0;
                let km = metres / 1000.0;
                if km > 0.5 {
                    format!("{} km", decimal(km))
                } else if metres > 0.5 {
                    format!("{} m", decimal(metres))
                } else {
                    format!("{value} cm")
                }
            }
            Format::Time => {
                let seconds = f64::from(value) / 20.0;
                let minutes = seconds / 60.0;
                let hours = minutes / 60.0;
                let days = hours / 24.0;
                let years = days / 365.0;
                [(years, "y"), (days, "d"), (hours, "h"), (minutes, "min")]
                    .into_iter()
                    .find(|(n, _)| *n > 0.5)
                    .map_or_else(|| format!("{seconds:?} s"), |(n, unit)| format!("{} {unit}", decimal(n)))
            }
        }
    }
}

/// The statistic types counted per registry entry (`StatType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Type {
    Mined,
    Crafted,
    Used,
    Broken,
    PickedUp,
    Dropped,
    Killed,
    KilledBy,
}

impl Type {
    pub const ALL: [Type; 8] = [
        Type::Mined,
        Type::Crafted,
        Type::Used,
        Type::Broken,
        Type::PickedUp,
        Type::Dropped,
        Type::Killed,
        Type::KilledBy,
    ];

    /// Java's identifier without its namespace.
    pub fn id(self) -> &'static str {
        match self {
            Type::Mined => "mined",
            Type::Crafted => "crafted",
            Type::Used => "used",
            Type::Broken => "broken",
            Type::PickedUp => "picked_up",
            Type::Dropped => "dropped",
            Type::Killed => "killed",
            Type::KilledBy => "killed_by",
        }
    }

    /// The registry entry `id` names for this type (v1.5: scoreboard
    /// criteria name statistics by it).
    pub fn find(self, id: &str) -> Option<u16> {
        let r = registry();
        match self {
            Type::Mined => &r.block_ids,
            Type::Killed | Type::KilledBy => &r.entity_ids,
            _ => &r.item_ids,
        }
        .get(id)
        .copied()
    }

    pub fn name(self, index: u16) -> &'static str {
        let (r, i) = (registry(), usize::from(index));
        match self {
            Type::Mined => r.blocks[i].0,
            Type::Killed | Type::KilledBy => r.entities[i].0,
            _ => r.items[i].0,
        }
    }
}

/// Java's registries in their own order (26.4's since v1.9 Track 6: the
/// statistics are saved by name, so the order may change), and which
/// entry each VoxelCraft block, item and mob is.
pub struct Registry {
    /// Item ids with the block a block item places.
    pub items: Vec<(&'static str, Option<u16>)>,
    /// Block ids with the item `Block.asItem` gives (none for air).
    pub blocks: Vec<(&'static str, Option<u16>)>,
    /// Entity type ids with their English names.
    pub entities: Vec<(&'static str, &'static str)>,
    item_ids: HashMap<&'static str, u16>,
    block_ids: HashMap<&'static str, u16>,
    entity_ids: HashMap<&'static str, u16>,
    of_item: HashMap<Item, u16>,
    /// The item that shows each item id, if the game has one.
    shown: Vec<Option<Item>>,
    of_block: Vec<u16>,
    of_mob: Vec<u16>,
}

/// No entry of Java's registry.
const NONE: u16 = u16::MAX;

/// Built on first use, then only looked up.
pub fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(Registry::new)
}

fn index<T>(list: &[(&'static str, T)]) -> HashMap<&'static str, u16> {
    list.iter().enumerate().map(|(i, e)| (e.0, i as u16)).collect()
}

impl Registry {
    fn new() -> Self {
        static FIXTURE: OnceLock<serde_json::Value> = OnceLock::new();
        let fixture = FIXTURE.get_or_init(|| {
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.4/statistics.json"))
                .expect("the statistics fixture")
        });
        let list = |key: &str| -> Vec<(&'static str, Option<&'static str>)> {
            fixture[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| e.as_str())
                .map(|e| e.split_once('=').map_or((e, None), |(id, other)| (id, Some(other))))
                .collect()
        };
        let (items, blocks) = (list("items"), list("blocks"));
        let entities: Vec<_> = list("entities").into_iter().map(|(id, name)| (id, name.unwrap_or(id))).collect();
        let (item_ids, block_ids, entity_ids) = (index(&items), index(&blocks), index(&entities));
        let items = items
            .into_iter()
            .map(|(id, block)| {
                let block = block.map(|b| if b.is_empty() { id } else { b });
                (id, block.and_then(|b| block_ids.get(b).copied()))
            })
            .collect();
        let blocks: Vec<(&'static str, Option<u16>)> = blocks
            .into_iter()
            .map(|(id, item)| (id, item_ids.get(item.unwrap_or(id)).copied().filter(|_| item.unwrap_or(id) != "air")))
            .collect();

        let names = &crate::java_registry::registry_names()["blocks"];
        let states = crate::java_registry::state_java_ids(
            names.as_object().into_iter().flatten().map(|(id, n)| (id.as_str(), n.as_str().unwrap_or_default())),
        );
        crate::mods::content::seal();
        let of_block: Vec<u16> = (0..crate::world::block::STATE_CAPACITY)
            .map(|i| {
                let id = states.get(Block(i as u16).name());
                id.and_then(|id| block_ids.get(id.as_str())).copied().unwrap_or(NONE)
            })
            .collect();
        // Every item the game has, potions and bed colours included; a block
        // state without an item of its own counts as its block's.
        let mut of_item = HashMap::new();
        let mut shown: Vec<Option<Item>> = vec![None; item_ids.len()];
        for item in Item::all_items().chain((0..of_block.len() as u16).map(|b| Item::from(Block(b)))) {
            let id = match item {
                Item::CHARGED_CROSSBOW => "crossbow".to_string(),
                // One Java item each, told apart by a component.
                _ if item.name().starts_with("goat horn") => "goat_horn".to_string(),
                _ if item.name().starts_with("ominous bottle") => "ominous_bottle".to_string(),
                _ => crate::content::advanced_tooltip::java_id(&Stack::new(item, 1)),
            };
            let block = || blocks.get(usize::from(*of_block.get(usize::from(item.block()?.0))?))?.1;
            if let Some(i) = item_ids.get(id.as_str()).copied().or_else(block) {
                shown[usize::from(i)].get_or_insert(item);
                of_item.entry(item).or_insert(i);
            }
        }
        let of_mob = MobKind::ALL.iter().fold(vec![NONE; MobKind::ALL.len()], |mut out, &kind| {
            let id = crate::entity::draw_distance::java_name(kind);
            if let (Some(slot), Some(&i)) = (out.get_mut(kind as usize), entity_ids.get(id.as_str())) {
                *slot = i;
            }
            out
        });
        Self { items, blocks, entities, item_ids, block_ids, entity_ids, of_item, shown, of_block, of_mob }
    }

    pub fn item(&self, item: Item) -> Option<u16> {
        self.of_item.get(&item).copied()
    }

    /// The item that shows Java's item `id` (`Item.getDefaultInstance`).
    pub fn shown(&self, id: u16) -> Option<Item> {
        self.shown.get(usize::from(id)).copied().flatten()
    }

    pub fn block(&self, block: Block) -> Option<u16> {
        self.of_block.get(usize::from(block.0)).copied().filter(|&i| i != NONE)
    }

    pub fn mob(&self, kind: MobKind) -> Option<u16> {
        self.of_mob.get(kind as usize).copied().filter(|&i| i != NONE)
    }

    /// An entity type by its id (`player`, `ender_dragon`).
    pub fn entity(&self, id: &str) -> Option<u16> {
        self.entity_ids.get(id).copied()
    }
}

/// `StatsCounter`: one player's statistics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stats {
    custom: [u32; Custom::ALL.len()],
    counts: BTreeMap<(Type, u16), u32>,
    /// What a save names that this game doesn't know, kept as it is.
    unknown: BTreeMap<String, u32>,
}

impl Default for Stats {
    fn default() -> Self {
        Self { custom: [0; Custom::ALL.len()], counts: BTreeMap::new(), unknown: BTreeMap::new() }
    }
}

/// `StatsCounter.increment`: the count stops at Java's largest int.
fn raise(count: &mut u32, by: u32) {
    *count = count.saturating_add(by).min(i32::MAX as u32);
}

impl Stats {
    /// `Player.awardStat(stat, amount)`.
    pub fn add(&mut self, stat: Custom, amount: u32) {
        raise(&mut self.custom[stat as usize], amount);
    }

    /// `Player.awardStat(stat)`: one more.
    pub fn award(&mut self, stat: Custom) {
        self.add(stat, 1);
    }

    pub fn set(&mut self, stat: Custom, value: u32) {
        self.custom[stat as usize] = value;
    }

    pub fn get(&self, stat: Custom) -> u32 {
        self.custom[stat as usize]
    }

    /// Adds to entry `index` of the type's registry; nothing for a thing
    /// Java's registry doesn't have.
    pub fn count(&mut self, of: Type, index: Option<u16>, amount: u32) {
        if let Some(index) = index
            && amount > 0
        {
            raise(self.counts.entry((of, index)).or_default(), amount);
        }
    }

    pub fn counted(&self, of: Type, index: u16) -> u32 {
        self.counts.get(&(of, index)).copied().unwrap_or(0)
    }

    /// The entries of `of` counted at least once, in registry order.
    pub fn entries(&self, of: Type) -> impl Iterator<Item = (u16, u32)> + '_ {
        self.counts.range((of, 0)..=(of, NONE)).map(|(&(_, i), &n)| (i, n))
    }

    /// Counts what `event` reports.
    pub fn record(&mut self, event: &PlayerEvent) {
        let r = registry();
        match event {
            PlayerEvent::Mined(block) => self.count(Type::Mined, r.block(*block), 1),
            PlayerEvent::Crafted(item, n) => self.count(Type::Crafted, r.item(*item), *n),
            PlayerEvent::Used(item) => self.count(Type::Used, r.item(*item), 1),
            PlayerEvent::Broke(item) => self.count(Type::Broken, r.item(*item), 1),
            PlayerEvent::PickedUp(stack, n) => self.count(Type::PickedUp, r.item(stack.item), *n),
            PlayerEvent::Dropped(stack, n) => {
                self.count(Type::Dropped, r.item(stack.item), *n);
                self.award(Custom::Drop);
            }
            PlayerEvent::Killed(kind) => self.count(Type::Killed, r.mob(*kind), 1),
            PlayerEvent::KilledDragon => self.count(Type::Killed, r.entity("ender_dragon"), 1),
            PlayerEvent::KilledBy(kind) => self.count(Type::KilledBy, r.mob(*kind), 1),
            PlayerEvent::KilledByDragon => self.count(Type::KilledBy, r.entity("ender_dragon"), 1),
            PlayerEvent::KilledByPlayer => self.count(Type::KilledBy, r.entity("player"), 1),
            // Only advancements read these.
            PlayerEvent::Trigger(_) => {}
        }
    }

    /// `name=count` pairs joined by commas: custom statistics by their
    /// name (as v1.0 to v1.3 saved them), the rest as `type:name`.
    pub fn serialize(&self) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        let mut pair = |of: &str, name: &str, n: u32| {
            let comma = if out.is_empty() { "" } else { "," };
            let colon = if of.is_empty() { "" } else { ":" };
            let _ = write!(out, "{comma}{of}{colon}{name}={n}");
        };
        for &stat in Custom::ALL {
            if self.get(stat) > 0 {
                pair("", stat.id(), self.get(stat));
            }
        }
        for (&(of, index), &n) in &self.counts {
            pair(of.id(), of.name(index), n);
        }
        for (name, &n) in &self.unknown {
            pair("", name, n);
        }
        out
    }

    /// Reads [`Stats::serialize`]'s text; malformed pairs are skipped.
    pub fn parse(text: &str) -> Self {
        let mut out = Self::default();
        let word =
            |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_' || b.is_ascii_digit());
        for pair in text.split(',') {
            let Some((name, Ok(n))) = pair.split_once('=').map(|(k, v)| (k, v.parse::<u32>())) else { continue };
            let n = n.min(i32::MAX as u32);
            if let Some(&stat) = Custom::ALL.iter().find(|s| s.id() == name) {
                out.set(stat, n);
                continue;
            }
            let (of, id) = name.split_once(':').unwrap_or(("", name));
            if !word(id) || !of.is_empty() && !word(of) {
                continue;
            }
            match Type::ALL.into_iter().find(|t| t.id() == of).and_then(|t| Some((t, t.find(id)?))) {
                Some(key) => {
                    out.counts.insert(key, n);
                }
                None => {
                    out.unknown.insert(name.to_string(), n);
                }
            }
        }
        out
    }
}

/// Centimetres of a move, as `Math.round((float) Math.sqrt(..) * 100F)`.
fn centimetres(moved: DVec3) -> u32 {
    (moved.length() as f32 * 100.0).round() as u32
}

/// Further than anything carries a rider in a tick: a teleport.
const RIDE_MAX: f64 = 10.0;

impl PlayerSession {
    /// `ServerPlayer.doTick`'s time statistics.
    pub fn tick_statistics(&mut self) {
        self.stats.award(Custom::PlayTime);
        self.stats.award(Custom::TotalWorldTime);
        if !self.vitals.is_dead() {
            self.stats.award(Custom::TimeSinceDeath);
        }
        if self.player.sneaking {
            self.stats.award(Custom::SneakTime);
        }
        // The phantoms' clock is the statistic itself in Java.
        self.stats.set(Custom::TimeSinceRest, self.vitals.time_since_rest);
    }

    /// `checkMovementStatistics` for this tick's own move from `before`, or
    /// `checkRidingStatistics` for what the vehicle did since the last call.
    /// Every adapter calls it once a tick after moving the player.
    pub fn count_movement<W: crate::physics::BlockSource + ?Sized>(
        &mut self,
        before: DVec3,
        world: &W,
        entities: &Entities,
    ) {
        let p = &self.player;
        let Some(vehicle) = p.vehicle else {
            self.ridden = None;
            if p.jumped {
                self.stats.award(Custom::Jump);
            }
            let moved = self.player.pos - before;
            if moved != DVec3::ZERO {
                let flat = centimetres(moved.with_y(0.0));
                let p = &self.player;
                let (stat, distance) = if p.swimming {
                    (Custom::SwimOneCm, centimetres(moved))
                } else if p.head_in_water(world) {
                    (Custom::WalkUnderWaterOneCm, centimetres(moved))
                } else if p.in_water {
                    (Custom::WalkOnWaterOneCm, flat)
                } else if p.climbing {
                    (Custom::ClimbOneCm, (moved.y * 100.0).round().max(0.0) as u32)
                } else if p.on_ground {
                    let stat = match (p.sprinting, p.pose == crate::entity::model::PlayerPose::Crouching) {
                        (true, _) => Custom::SprintOneCm,
                        (_, true) => Custom::CrouchOneCm,
                        _ => Custom::WalkOneCm,
                    };
                    (stat, flat)
                } else if p.fall_flying {
                    (Custom::AviateOneCm, centimetres(moved))
                } else {
                    (Custom::FlyOneCm, if flat > 25 { flat } else { 0 })
                };
                self.stats.add(stat, distance);
            }
            return;
        };
        let last = self.ridden.replace((vehicle, p.pos));
        let Some(moved) = last.filter(|&(v, _)| v == vehicle).map(|(_, from)| p.pos - from) else { return };
        if moved == DVec3::ZERO || moved.length() > RIDE_MAX {
            return;
        }
        let stat = match (entities.cart(vehicle), entities.mount(vehicle)) {
            (Some(cart), _) if cart.kind.boat().is_some() => Custom::BoatOneCm,
            (Some(cart), _) if cart.kind.cushion().is_none() => Custom::MinecartOneCm,
            (_, Some(mob)) => match mob.kind {
                MobKind::Pig => Custom::PigOneCm,
                MobKind::Strider => Custom::StriderOneCm,
                MobKind::HappyGhast => Custom::HappyGhastOneCm,
                MobKind::Nautilus | MobKind::ZombieNautilus => Custom::NautilusOneCm,
                MobKind::Horse
                | MobKind::Donkey
                | MobKind::Mule
                | MobKind::SkeletonHorse
                | MobKind::ZombieHorse
                | MobKind::Llama
                | MobKind::TraderLlama
                | MobKind::Camel
                | MobKind::CamelHusk => Custom::HorseOneCm,
                _ => return,
            },
            _ => return,
        };
        self.stats.add(stat, centimetres(moved));
    }

    /// `Player.causeFallDamage`'s statistic for a fall of `blocks`.
    pub fn count_fall(&mut self, blocks: f64) {
        if blocks >= 2.0 && !self.player.can_fly {
            self.stats.add(Custom::FallOneCm, (blocks * 100.0).round() as u32);
        }
    }

    /// `ServerPlayer.die`'s statistics, once a death.
    pub(super) fn count_death(&mut self, entities: &mut Entities) {
        use crate::entity::{dragon::DRAGON_UID, trident::Owner};
        if std::mem::replace(&mut self.death_counted, true) {
            return;
        }
        match self.vitals.kill_credit() {
            Some(Owner::Player(killer)) => {
                self.record(PlayerEvent::KilledByPlayer);
                if killer != self.id {
                    entities.deeds.push(killer, Deed::Stat(Custom::PlayerKills));
                }
            }
            Some(Owner::Mob(DRAGON_UID)) => self.record(PlayerEvent::KilledByDragon),
            Some(Owner::Mob(uid)) => {
                if let Some(kind) = entities.mobs.iter().find(|m| m.uid == uid).map(|m| m.kind) {
                    self.record(PlayerEvent::KilledBy(kind));
                }
            }
            None => {}
        }
        self.stats.award(Custom::Deaths);
        self.stats.set(Custom::TimeSinceDeath, 0);
        self.stats.set(Custom::TimeSinceRest, 0);
    }
}

/// [`Deed`]s waiting for the players who did them.
#[derive(Clone, Debug, Default)]
pub struct Deeds(Vec<(crate::entity::PlayerId, Deed, u8)>);

impl Deeds {
    /// Entity updates a deed waits before it is forgotten: Java only finds
    /// players in the same level.
    const WAIT: u8 = 20;

    pub fn push(&mut self, player: crate::entity::PlayerId, deed: Deed) {
        self.0.push((player, deed, Self::WAIT));
    }

    /// `player`'s deeds, in order.
    pub fn take(&mut self, player: crate::entity::PlayerId) -> Vec<Deed> {
        if self.0.is_empty() {
            return Vec::new();
        }
        let (own, rest) = std::mem::take(&mut self.0).into_iter().partition(|&(p, ..)| p == player);
        self.0 = rest;
        own.into_iter().map(|(_, deed, _): (_, Deed, _)| deed).collect()
    }

    pub fn age(&mut self) {
        self.0.retain_mut(|(_, _, left)| {
            *left -= 1;
            *left > 0
        });
    }
}

#[cfg(test)]
mod tests;
