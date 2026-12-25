//! Nether mobs beyond the original roster: piglins and their gold, the
//! piglin brutes guarding bastion remnants, hoglins and zoglins, and
//! striders.
//!
//! Each such mob carries a [`NetherMob`] with its gear, admired gold, pocket,
//! anger and zombification timer. Per-tick movement and attacks live in
//! `mob::nether_ai`; this module holds the parts that need the whole entity
//! list: periodic sensing of players, mobs and dropped items, picking items
//! up, bartering, anger broadcasts, mob-on-mob hits, zombification and
//! saving the persistent ones. See `docs/nether-mobs.md` for the Java
//! references.

use std::f32::consts::TAU;

use glam::{DVec3, IVec3};
use serde_json::{Value, json};

use super::item::{ItemEntity, PICKUP_DELAY};
use super::{Ctx, Entities, EntityEvent, Mob, MobKind, MobSound, MobWorld, PlayerId, Rng};
use crate::inventory::Stack;
use crate::item::{ArmorMaterial, ArmorPiece, Item, Tier};
use crate::world::block::Block;
use crate::world::terrain::Dimension;

mod retreat;

/// Seconds a piglin admires gold before bartering (Java's 119 ticks).
pub const ADMIRE_TIME: f32 = 119.0 / 20.0;
/// Seconds an angered piglin holds a grudge (Java's 600 ticks).
pub const ANGER_TIME: f32 = 30.0;
/// Seconds of Java's `UNIVERSAL_ANGER` memory.
pub const UNIVERSAL_ANGER_TIME: f32 = super::neutral::PIGLIN_UNIVERSAL_ANGER_TICKS as f32 / 20.0;
/// Seconds outside the Nether before a piglin zombifies (Java's 300 ticks).
pub const ZOMBIFY_TIME: f32 = 15.0;
/// Piglins this close to a player opening a chest or breaking gold notice it
/// (Java's 16-block box), and broadcast anger to adults this close.
pub const ANGER_RANGE: f64 = 16.0;
/// After a player's hit, a piglin ignores gold for Java's 400 ticks.
const ADMIRE_DISABLED_TIME: f32 = 20.0;
/// Piglins walk to wanted items within Java's 9 blocks.
const ITEM_RANGE: f64 = 9.0;
/// Seconds before a piglin that ate a porkchop eats again (Java's 200 ticks).
const EAT_COOLDOWN: f32 = 10.0;
/// A hit baby piglin runs from its attacker for Java's 100 ticks.
const BABY_FLEE_TIME: f32 = 5.0;
/// Piglins keep Java's 6 blocks away from zombified piglins.
const AVOID_ZOMBIFIED: f64 = 6.0;
/// Seconds between a nether mob's looks around (Java's sensors run every
/// 20 ticks; this is a little quicker so thrown gold is noticed promptly).
const SENSE_INTERVAL: f32 = 0.5;
/// Java `PiglinAi.CELEBRATION_TIME`: 300 ticks.
const CELEBRATION_TIME: f32 = 15.0;
/// Java `PROBABILITY_OF_CELEBRATION_DANCE`.
const DANCE_CHANCE: f32 = 0.1;
/// Chance of each piece of golden armor (Java's 0.1), of a baby (0.2) and
/// of a crossbow instead of a sword (0.5).
const ARMOR_CHANCE: f32 = 0.1;
const BABY_CHANCE: f32 = 0.2;
const CROSSBOW_CHANCE: f32 = 0.5;
/// Bastion residents wander back once this far from home.
const HOME_RANGE: f64 = 12.0;
/// Seconds between checks for bastions that need their residents.
const RESIDENT_INTERVAL: f32 = 1.0;
/// Bastions within this many blocks of a player get their residents.
const RESIDENT_RANGE: i32 = 48;
/// Hoglins stay passive near repellents within Java's 8 blocks across and
/// 4 up or down, for 200 ticks, and look for them about once a second.
const REPEL_RANGE: (i32, i32) = (8, 4);
const PACIFY_TIME: f32 = 10.0;
const SCAN_INTERVAL: f32 = 1.0;
/// A hoglin holds a grudge for Java's 200-tick attack memory.
const HOGLIN_ANGER: f32 = 10.0;
/// Baby hoglins trail adults further than 5 blocks off (Java's 5-16).
const FOLLOW_ADULT: f64 = 5.0;
/// Most stacks a piglin's pocket holds (Java's inventory has 8 slots).
const POCKET_SLOTS: usize = 8;

/// The kind of weapon a nether mob holds in its main hand. A zombified
/// piglin's is saved by [`Weapon::name`] (`held`); new weapons are appended
/// (v1.0 gap Track 2b: the golden spear). v1.0 second gap round R12b: a
/// piglin's or brute's weapon is an item stack in its equipment's main
/// hand, of which this is the type ([`Mob::nether_weapon`]); the level file
/// still writes the type as `weapon`, which older saves hold alone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Weapon {
    None,
    GoldenSword,
    Crossbow,
    GoldenAxe,
    /// `Items.GOLDEN_SPEAR`: Java's piglins roll it in one of ten melee
    /// weapons (`Piglin.createSpawnWeapon`), zombified piglins in one of
    /// twenty (`ZombifiedPiglin.populateDefaultEquipmentSlots`).
    GoldenSpear,
    /// R12b: any other item a piglin picked up into an empty main hand.
    Other,
}

impl Weapon {
    pub(super) fn item(self) -> Option<Item> {
        match self {
            Weapon::None | Weapon::Other => None,
            Weapon::GoldenSword => Some(Item::tool(crate::item::ToolKind::Sword, Tier::Gold)),
            Weapon::Crossbow => Some(Item::CROSSBOW),
            Weapon::GoldenAxe => Some(Item::tool(crate::item::ToolKind::Axe, Tier::Gold)),
            Weapon::GoldenSpear => Some(crate::weapons::spear(Tier::Gold)),
        }
    }

    /// Attack added to the holder's base (Java's `minecraft:attack_damage`
    /// modifier: sword 3, axe 6; a crossbow adds nothing, and a golden
    /// spear's `0 + attackDamageBonus` is 0).
    pub(super) fn attack_bonus(self) -> f32 {
        match self {
            Weapon::GoldenSword => 3.0,
            Weapon::GoldenAxe => 6.0,
            Weapon::None | Weapon::Crossbow | Weapon::GoldenSpear | Weapon::Other => 0.0,
        }
    }

    /// R12b: the type of `item` held in a main hand.
    pub(crate) fn of(item: Item) -> Self {
        [Weapon::GoldenSword, Weapon::Crossbow, Weapon::GoldenAxe, Weapon::GoldenSpear]
            .into_iter()
            .find(|w| w.item() == Some(item))
            .unwrap_or(Weapon::Other)
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Weapon::None => "none",
            Weapon::GoldenSword => "golden_sword",
            Weapon::Crossbow => "crossbow",
            Weapon::GoldenAxe => "golden_axe",
            Weapon::GoldenSpear => "golden_spear",
            Weapon::Other => "other",
        }
    }

    pub(super) fn from_name(name: &str) -> Self {
        [Weapon::GoldenSword, Weapon::Crossbow, Weapon::GoldenAxe, Weapon::GoldenSpear]
            .into_iter()
            .find(|w| w.name() == name)
            .unwrap_or(Weapon::None)
    }
}

/// Who a nether mob is angry at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Foe {
    Player(PlayerId),
    /// Another mob, by [`Mob::uid`].
    Mob(u32),
}

/// SetWalkTargetAwayFrom reads a block, AVOID_TARGET or the nearest
/// adult piglin. Only the latter two move between sensor updates.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Flee {
    Repellent(DVec3),
    Threat(Foe, DVec3),
    AdultPiglin(u32, DVec3),
}

/// What a nether mob decided to do at its last look around.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Goal {
    None,
    /// Go after `foe`, last seen with its feet at `pos`.
    Attack {
        foe: Foe,
        pos: DVec3,
    },
    Flee(Flee),
    /// Walk to a wanted item lying here.
    Fetch(DVec3),
    /// Head back toward this point (a brute's bastion).
    Walk(DVec3),
}

/// A strider's running `StriderGoToLavaGoal` (`MoveToBlockGoal` state).
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct LavaGoal {
    /// The lava block it heads for.
    pub target: IVec3,
    /// `tryTicks`: ticks spent away from the target (less time spent there),
    /// which times the 20-tick replanning.
    pub try_ticks: i32,
}

/// Per-mob state for piglins and brutes.
#[derive(Clone, Debug, PartialEq)]
pub struct NetherMob {
    /// Gold held in the off hand while admiring it.
    pub offhand: Option<Stack>,
    pub admire_left: f32,
    /// Items picked up and kept; dropped on death.
    pub pocket: Vec<Stack>,
    /// Seconds spent outside the Nether.
    pub zombify: f32,
    /// Never zombifies (Java's `IsImmuneToZombification`).
    pub immune: bool,
    /// Bastion piglins don't hunt hoglins (Java's `CannotHunt`), and
    /// bastion hoglins can't be hunted (`CannotBeHunted`).
    pub cannot_hunt: bool,
    /// Where a bastion resident stays near (Java's brute `HOME` memory).
    pub home: Option<DVec3>,
    pub(super) foe: Option<Foe>,
    /// The attack target's eye height, refreshed with its position.
    pub(super) foe_eye: f64,
    pub(super) foe_left: f32,
    /// Java's `UNIVERSAL_ANGER` memory: seconds left (600 ticks).
    pub(super) universal: f32,
    /// `setAngerTargetToNearestTargetablePlayerIfFound` waiting for the next
    /// look around: the nearest visible targetable player becomes the foe.
    pub(super) universal_pick: bool,
    pub(super) flee_from: Option<Foe>,
    pub(super) flee_left: f32,
    /// Visible adult peers and the rival count used when a hit lands.
    group: retreat::Group,
    pub(super) goal: Goal,
    pub(super) sense_timer: f32,
    pub(super) admire_disabled: f32,
    pub(super) hunt_cooldown: f32,
    pub(super) ate: f32,
    /// Hoglins' remaining passive time, and both species' repellent sensor.
    pub(super) pacified: f32,
    pub(super) repellent: Option<DVec3>,
    pub(super) scan_timer: f32,
    /// Striders: shivering and slowed. Packs can warm a strider on dry land.
    pub(super) cold: bool,
    /// Actual lava underfoot, for path selection independently of warmth.
    pub(super) on_lava: bool,
    /// Striders: the running `StriderGoToLavaGoal`, and ticks until it may
    /// search again (`MoveToBlockGoal.nextStartTick`). Goal state, never saved.
    pub(super) lava_goal: Option<LavaGoal>,
    pub(super) lava_next_start: i32,
    /// Seconds spent loading the crossbow toward the next shot.
    pub(super) charge: f32,
    /// Loading plus the once-per-shot random aiming delay, in seconds.
    pub(super) aim_at: f32,
    /// Admiring is over: barter (or keep the item) at the next upkeep.
    pub(super) barter: bool,
    /// Zombified: becomes its zombie form at the next upkeep.
    pub(super) convert: bool,
    /// This corpse's carried items have already been emitted by death loot.
    loot_dropped: bool,
    /// Java's `CELEBRATE_LOCATION` memory: seconds left (300 ticks), and where the foe fell.
    pub(super) celebrate_left: f32,
    pub(super) celebrate_at: DVec3,
    /// Java's `DANCING` memory (hoglin kills only, one in ten): the piglin dances there.
    pub dancing: bool,
    /// v1.0 gap Track 2: a baby piglin's riding memories (not saved).
    pub(super) ride: super::piglin_ride::Ride,
    /// v1.0 gap Track 2b: the piglin's spear behaviours and `SPEAR_*`
    /// memories (not saved, as in Java).
    pub(crate) spear: super::mob::spear::PiglinSpear,
}

impl NetherMob {
    /// Fresh state for the kinds that use it.
    pub fn for_kind(kind: MobKind) -> Option<Box<Self>> {
        matches!(kind, MobKind::Piglin | MobKind::PiglinBrute | MobKind::Hoglin | MobKind::Zoglin | MobKind::Strider)
            .then(|| {
                Box::new(Self {
                    offhand: None,
                    admire_left: 0.0,
                    pocket: Vec::new(),
                    zombify: 0.0,
                    immune: false,
                    cannot_hunt: false,
                    home: None,
                    foe: None,
                    foe_eye: 1.2,
                    foe_left: 0.0,
                    universal: 0.0,
                    universal_pick: false,
                    flee_from: None,
                    flee_left: 0.0,
                    group: Default::default(),
                    goal: Goal::None,
                    sense_timer: 0.0,
                    admire_disabled: 0.0,
                    hunt_cooldown: 0.0,
                    ate: 0.0,
                    pacified: 0.0,
                    repellent: None,
                    scan_timer: 0.0,
                    cold: false,
                    // Before the first AI sample striders start warm.
                    on_lava: true,
                    lava_goal: None,
                    lava_next_start: 0,
                    charge: 0.0,
                    aim_at: 0.0,
                    barter: false,
                    convert: false,
                    loot_dropped: false,
                    celebrate_left: 0.0,
                    celebrate_at: DVec3::ZERO,
                    dancing: false,
                    ride: Default::default(),
                    spear: Default::default(),
                })
            })
    }

    /// Angry at `foe` for [`ANGER_TIME`].
    pub fn anger(&mut self, foe: Foe) {
        self.foe = Some(foe);
        self.foe_left = ANGER_TIME;
    }

    pub fn is_admiring(&self) -> bool {
        self.offhand.is_some()
    }

    /// Entity trackers read the current position every tick. A lost
    /// target forces a new choice before a walk, shot or hit can use it.
    fn refresh_goal(&mut self, team: Option<u16>, view: &[Seen], ctx: &Ctx) -> bool {
        let (foe, pos) = match &mut self.goal {
            Goal::Attack { foe: Foe::Player(id), .. }
                if team.is_some() && ctx.players.iter().any(|t| t.id == *id && player_allied(team, t)) =>
            {
                return false;
            }
            Goal::Flee(Flee::Threat(..)) if self.flee_left <= 0.0 => return false,
            Goal::Attack { foe, pos } | Goal::Flee(Flee::Threat(foe, pos)) => (*foe, pos),
            Goal::Flee(Flee::AdultPiglin(uid, pos)) => (Foe::Mob(*uid), pos),
            _ => return true,
        };
        let Some((current, eye)) = locate_view(foe, view, ctx) else { return false };
        *pos = current;
        self.foe_eye = eye;
        true
    }

    /// Java's "idle" piglin, the only kind a chest or gold block upsets:
    /// not admiring, fighting or running away.
    fn idle(&self) -> bool {
        self.offhand.is_none() && self.foe.is_none() && self.flee_left <= 0.0
    }
}

impl Mob {
    /// v1.0 second gap round R12b: the type of what a piglin or brute holds
    /// in its main hand (an item stack in its equipment, as Java's
    /// `getMainHandItem`).
    pub fn nether_weapon(&self) -> Weapon {
        self.equipment.main_hand().map_or(Weapon::None, |s| Weapon::of(s.item))
    }

    /// Puts a fresh `weapon` (one item, no wear) in the main hand at the
    /// slot's default drop chance, as `setItemSlot` from
    /// `populateDefaultEquipmentSlots` does.
    pub fn set_nether_weapon(&mut self, weapon: Weapon) {
        let slot = super::equipment::Slot::MainHand;
        self.equipment.set(slot, weapon.item().map(|i| Stack::new(i, 1)));
        self.equipment.set_drop_chance(slot, super::equipment::DEFAULT_DROP_CHANCE);
    }
}

/// One entry of Java's `gameplay/piglin_bartering` loot table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Barter {
    Item(Item),
    /// A potion or splash potion by Java id.
    Potion(&'static str),
    Splash(&'static str),
    /// Java's item, which doesn't exist here: the roll gives nothing.
    Missing(&'static str),
    /// The item with `enchant_randomly` limited to Soul Speed: a random
    /// level 1–3 (`Mth.nextInt(random, 1, 3)`); a book becomes an
    /// enchanted book (v1.0 Track 5).
    SoulSpeed(Item),
}

/// Java 26.3's bartering table (`gameplay/piglin_bartering`): (output,
/// weight, min count, max count).
pub const BARTERING: [(Barter, u32, u8, u8); 18] = [
    (Barter::SoulSpeed(Item::BOOK), 5, 1, 1),
    (Barter::SoulSpeed(Item::armor(ArmorPiece::Boots, ArmorMaterial::Iron)), 8, 1, 1),
    (Barter::Potion("fire_resistance"), 8, 1, 1),
    (Barter::Splash("fire_resistance"), 8, 1, 1),
    (Barter::Potion("water"), 10, 1, 1),
    (Barter::Item(Item::IRON_NUGGET), 10, 10, 36),
    (Barter::Item(Item::ENDER_PEARL), 10, 2, 4),
    (Barter::Item(Item::STRING), 20, 3, 9),
    (Barter::Item(Item::NETHER_QUARTZ), 20, 5, 12),
    (Barter::Item(Item::from_block(Block::OBSIDIAN)), 40, 1, 1),
    (Barter::Item(Item::from_block(Block::CRYING_OBSIDIAN)), 40, 1, 3),
    (Barter::Item(Item::FIRE_CHARGE), 40, 1, 1),
    (Barter::Item(Item::LEATHER), 40, 2, 4),
    (Barter::Item(Item::from_block(Block::SOUL_SAND)), 40, 2, 8),
    (Barter::Item(Item::NETHER_BRICK), 40, 2, 8),
    (Barter::Item(Item::SPECTRAL_ARROW), 40, 6, 12),
    (Barter::Item(Item::from_block(Block::GRAVEL)), 40, 8, 16),
    (Barter::Item(Item::from_block(Block::BLACKSTONE)), 40, 8, 16),
];

/// Sum of the bartering weights (Java's 459).
pub const BARTER_TOTAL: u32 = {
    let mut sum = 0;
    let mut i = 0;
    while i < BARTERING.len() {
        sum += BARTERING[i].1;
        i += 1;
    }
    sum
};

/// One bartering roll: Java's weighted pick, then a uniform count. `None`
/// for an entry whose item doesn't exist yet.
pub fn barter(rng: &mut Rng) -> Option<Stack> {
    let mut r = rng.next_int(BARTER_TOTAL);
    let &(output, _, lo, hi) = BARTERING
        .iter()
        .find(|e| {
            let hit = r < e.1;
            r -= e.1.min(r);
            hit
        })
        .unwrap_or(&BARTERING[0]);
    let count = lo + rng.next_int((hi - lo) as u32 + 1) as u8;
    let item = match output {
        Barter::Item(item) => item,
        Barter::Potion(id) => Item::potion(crate::potion::Potion::from_id(id)?),
        Barter::Splash(id) => Item::splash_potion(crate::potion::Potion::from_id(id)?),
        Barter::Missing(_) => return None,
        Barter::SoulSpeed(item) => {
            let level = 1 + rng.next_int(3) as u8;
            let item = if item == Item::BOOK { Item::ENCHANTED_BOOK } else { item };
            let mut stack = Stack::new(item, count);
            stack.enchants.set(crate::enchant::Enchantment::SoulSpeed, level);
            return Some(stack);
        }
    };
    Some(Stack::new(item, count))
}

/// The currency piglins barter for (Java's `BARTERING_ITEM`).
pub fn is_barter_currency(item: Item) -> bool {
    item == Item::GOLD_INGOT
}

/// Java's `piglin_loved` tag, for the items that exist.
pub fn is_loved(item: Item) -> bool {
    if let Some(v) = crate::datapack::game_tags::item(crate::datapack::game_tags::ItemTag::PiglinLoved, item) {
        return v;
    }
    use std::sync::OnceLock;
    // Named lookups pick up gold items other branches add later.
    static NAMED: OnceLock<Vec<Item>> = OnceLock::new();
    let named = NAMED.get_or_init(|| {
        [
            "golden apple",
            "enchanted golden apple",
            "golden carrot",
            "bell",
            "light weighted pressure plate",
            "nether gold ore",
            "golden horse armor",
            "golden dandelion",
        ]
        .into_iter()
        .filter_map(Item::from_name)
        .collect()
    });
    is_barter_currency(item)
        // v1.13 Track 1: a mod's tool only borrows its tier.
        || item.as_tool().is_some_and(|(_, tier)| tier == Tier::Gold && !crate::mods::content::owns_item(item.0))
        || item.as_armor().is_some_and(|(_, m)| m == ArmorMaterial::Gold)
        || matches!(item, Item::RAW_GOLD | Item::CLOCK | Item::GLISTERING_MELON_SLICE)
        || item.block().is_some_and(|b| {
            matches!(
                b,
                Block::GOLD_BLOCK
                    | Block::GILDED_BLACKSTONE
                    | Block::GOLD_ORE
                    | Block::DEEPSLATE_GOLD_ORE
                    | Block::RAW_GOLD_BLOCK
            )
        })
        || named.contains(&item)
}

/// Java's `piglin_food` tag.
fn is_food(item: Item) -> bool {
    if let Some(v) = crate::datapack::game_tags::item(crate::datapack::game_tags::ItemTag::PiglinFood, item) {
        return v;
    }
    matches!(item, Item::RAW_PORKCHOP | Item::COOKED_PORKCHOP)
}

/// Blocks in Java's `guarded_by_piglins` tag: opening or breaking one angers
/// idle piglins nearby.
pub fn guarded_by_piglins(block: Block) -> bool {
    if let Some(v) = crate::datapack::game_tags::block(crate::datapack::game_tags::BlockTag::GuardedByPiglins, block) {
        return v;
    }
    matches!(block.base(), Block::CHEST | Block::BARREL)
        // v0.16 Track B: `#guarded_by_piglins` lists every shulker box.
        || crate::world::shulker_box::owns(block.0)
        || matches!(
            block,
            Block::GOLD_BLOCK
                | Block::GILDED_BLACKSTONE
                | Block::GOLD_ORE
                | Block::DEEPSLATE_GOLD_ORE
                | Block::RAW_GOLD_BLOCK
                | crate::world::gen5_blocks::NETHER_GOLD_ORE
        )
}

/// Java's `isWearingGold`: any golden armor piece keeps piglins calm.
pub fn wears_gold(armor: &[Option<Stack>; 4]) -> bool {
    armor.iter().flatten().any(|s| {
        crate::datapack::game_tags::item_or(crate::datapack::game_tags::ItemTag::PiglinSafeArmor, s.item, || {
            s.item.as_armor().is_some_and(|(_, m)| m == ArmorMaterial::Gold)
        })
    })
}

/// Piglins and brutes, which stand together (Java's `AbstractPiglin`).
fn is_piglin(kind: MobKind) -> bool {
    matches!(kind, MobKind::Piglin | MobKind::PiglinBrute)
}

/// Mobs piglins run from (Java's `isZombified`).
fn is_zombified(kind: MobKind) -> bool {
    matches!(kind, MobKind::ZombifiedPiglin | MobKind::Zoglin)
}

/// Whether a mob that hit someone was a piglin or brute.
fn is_piglin_kind(kind: Option<MobKind>) -> bool {
    kind.is_some_and(is_piglin)
}

/// Kinds whose babies drop no loot (Java's baby animals).
pub(super) fn babies_drop_nothing(kind: MobKind) -> bool {
    matches!(kind, MobKind::Hoglin | MobKind::Strider)
}

/// The item that breeds `kind` in Java (crimson fungus for hoglins). There
/// is no animal breeding yet: this is the hook for when there is.
pub fn breeding_item(kind: MobKind) -> Option<&'static str> {
    match kind {
        MobKind::Hoglin => Some("crimson fungus"),
        MobKind::Strider => Some("warped fungus"),
        _ => None,
    }
}

/// Blocks in Java's `hoglin_repellents` tag: the nether portal and warped
/// fungus, plus potted fungus and respawn anchors once they exist.
pub fn is_hoglin_repellent(block: Block) -> bool {
    if let Some(v) = crate::datapack::game_tags::block(crate::datapack::game_tags::BlockTag::HoglinRepellents, block) {
        return v;
    }
    use std::sync::OnceLock;
    static NAMED: OnceLock<Vec<Block>> = OnceLock::new();
    let named = NAMED.get_or_init(|| {
        ["warped fungus", "potted warped fungus", "respawn anchor"].into_iter().filter_map(Block::from_name).collect()
    });
    block.is_nether_portal() || named.iter().any(|b| b.base() == block.base())
}

fn piglin_repellent_block(b: Block) -> bool {
    use crate::datapack::game_tags::{BlockTag, block_or};
    use crate::world::{mount_states, nether_biome_blocks as nb, utilities};
    let fire = utilities::campfire_of(b).filter(|c| c.soul);
    block_or(BlockTag::PiglinRepellents, b, || {
        matches!(b, nb::SOUL_FIRE | nb::SOUL_TORCH)
            || crate::world::wall_torches::state(b).is_some_and(|(soul, _)| soul)
            || mount_states::lantern_of(b).is_some_and(|l| l.soul)
            || fire.is_some()
    }) && fire.is_none_or(|c| c.lit)
}

/// Both sensors choose in Manhattan order. The avoid behaviour measures
/// distance and direction from the bottom centre of the chosen block.
fn find_repellent<W: MobWorld + ?Sized>(world: &W, cell: IVec3, kind: MobKind) -> Option<DVec3> {
    let test = if kind == MobKind::Hoglin { is_hoglin_repellent } else { piglin_repellent_block };
    static OFFSETS: std::sync::OnceLock<Vec<IVec3>> = std::sync::OnceLock::new();
    let (h, v) = REPEL_RANGE;
    OFFSETS
        .get_or_init(|| super::mob::manhattan_box(h, v, h).collect())
        .iter()
        .map(|&offset| cell + offset)
        .find(|&p| world.block(p).is_some_and(test))
        .map(|p| p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5))
}

/// A living mob as nether mobs see it during one update.
#[derive(Clone, Copy, Debug)]
pub(super) struct Seen {
    pub uid: u32,
    pub kind: MobKind,
    pub pos: DVec3,
    pub baby: bool,
    /// `getEyeHeight` (Track 2d).
    pub eye: f64,
    /// Range at which an observer with the normal 16-block sensor can see it.
    visible_range: f64,
    /// A hoglin piglins may hunt.
    pub huntable: bool,
    /// v1.12 Track 5: its scoreboard team (`getTeam`).
    pub team: Option<u16>,
}

impl From<&Mob> for Seen {
    fn from(m: &Mob) -> Self {
        Self {
            uid: m.uid,
            kind: m.kind,
            pos: m.pos,
            baby: m.baby,
            eye: m.eye_height(),
            visible_range: m.detection_range(ANGER_RANGE),
            huntable: m.kind == MobKind::Hoglin && m.nether.as_ref().is_some_and(|n| !n.cannot_hunt),
            team: m.team,
        }
    }
}

impl Seen {
    fn visible<W: MobWorld + ?Sized>(&self, w: &W, pos: DVec3, eye: DVec3) -> bool {
        self.pos.distance_squared(pos) <= self.visible_range * self.visible_range
            && super::mob::line_of_sight(w, eye, self.pos + DVec3::Y * self.eye)
    }
}

/// `Piglin.createSpawnWeapon` and `ZombifiedPiglin.populateDefaultEquipmentSlots`
/// draw a golden spear instead of a golden sword one time in 10 and 20.
const PIGLIN_SPEAR_ONE_IN: u32 = 10;
const ZOMBIFIED_SPEAR_ONE_IN: u32 = 20;

/// The spear roll's own random draw, seeded by the spawn, so the shared
/// stream (and every seeded spawn sequence) is unchanged, as for
/// `CanPickUpLoot`.
fn spear_roll(mob: &Mob, one_in: u32) -> bool {
    let seed = mob.pos.x.to_bits().rotate_left(29) ^ mob.pos.z.to_bits() ^ u64::from(mob.yaw.to_bits()) ^ 0x5bea;
    Rng::new(seed).next_int(one_in) == 0
}

/// `populateDefaultEquipmentSlots` for both spawns and lightning conversions.
pub(super) fn zombified_weapon(mob: &Mob) -> Weapon {
    if spear_roll(mob, ZOMBIFIED_SPEAR_ONE_IN) { Weapon::GoldenSpear } else { Weapon::GoldenSword }
}

/// Gear a freshly spawned piglin rolls (Java's `finalizeSpawn`).
pub(super) fn on_spawn(mob: &mut Mob, rng: &mut Rng) {
    if mob.kind == MobKind::ZombifiedPiglin {
        // `populateDefaultEquipmentSlots`: a golden spear one time in 20,
        // else the golden sword (babies too, as in Java).
        mob.held = Some(zombified_weapon(mob));
        return;
    }
    let spear = spear_roll(mob, PIGLIN_SPEAR_ONE_IN);
    if mob.nether.is_none() {
        return;
    }
    if mob.kind == MobKind::Hoglin {
        // Java: a fifth of spawned hoglins are babies.
        mob.baby = rng.chance(BABY_CHANCE);
        return;
    }
    if mob.kind == MobKind::PiglinBrute {
        mob.set_nether_weapon(Weapon::GoldenAxe);
        return;
    }
    if mob.kind != MobKind::Piglin {
        return;
    }
    if rng.chance(BABY_CHANCE) {
        mob.baby = true;
        return;
    }
    // `createSpawnWeapon`: a crossbow half the time, else a golden spear
    // one time in 10 and a golden sword otherwise.
    let weapon = if rng.next_f32() < CROSSBOW_CHANCE {
        Weapon::Crossbow
    } else if spear {
        Weapon::GoldenSpear
    } else {
        Weapon::GoldenSword
    };
    mob.set_nether_weapon(weapon);
    for piece in ArmorPiece::ALL {
        if rng.chance(ARMOR_CHANCE) {
            mob.equipment.wear(piece, super::armor::ArmorKind::Gold, crate::enchant::Enchants::NONE);
        }
    }
}

/// Experience for killing a nether mob (Java's piglins give 5, babies too).
pub(super) fn xp(kind: MobKind, baby: bool) -> Option<u32> {
    match kind {
        MobKind::Piglin => Some(5),
        MobKind::PiglinBrute => Some(20),
        MobKind::Hoglin if baby => Some(3),
        MobKind::Hoglin | MobKind::Zoglin => Some(5),
        // Baby animals give nothing; adults use the usual 1-3.
        MobKind::Strider if baby => Some(0),
        _ => None,
    }
}

impl Entities {
    /// Gives new mobs an identity, and lets nether mobs look around: who to
    /// fight or flee and which dropped items they want. Runs before the
    /// mobs move each update.
    pub(super) fn nether_sense<W: MobWorld + ?Sized>(&mut self, dt: f32, world: &W, ctx: &Ctx) {
        self.ensure_mob_ids();
        let any = self.mobs.iter().any(|m| m.nether.is_some());
        self.nether_view.clear();
        if !any {
            return;
        }
        let mut fallen = Vec::new();
        for m in self.mobs.iter().filter(|m| m.ticking()) {
            if m.alive() {
                self.nether_view.push(Seen::from(m));
            } else {
                fallen.push((m.uid, m.pos, m.kind));
            }
        }
        let (mobs, view, items, rng) = (&mut self.mobs, &self.nether_view, &self.items, &mut self.rng);
        let allow_pickup = self.villager_griefing;
        let mut hunts = Vec::new();
        for m in mobs.iter_mut() {
            if m.nether.is_none() || !m.alive() || m.no_ai() || !world.entity_ticking(m.pos.floor().as_ivec3()) {
                continue;
            }
            let n = m.nether.as_mut().unwrap();
            n.sense_timer -= dt;
            if n.sense_timer > 0.0 && n.refresh_goal(m.team, view, ctx) {
                continue;
            }
            // StartCelebratingIfTargetDead needs a confirmed death. A lost
            // tracker, including one outside entity-ticking chunks, is not a kill.
            if m.kind == MobKind::Piglin
                && let Goal::Attack { foe, .. } = n.goal
            {
                let death = match foe {
                    Foe::Player(id) => ctx.players.iter().find(|t| t.id == id && !t.alive).map(|t| (t.pos, false)),
                    Foe::Mob(id) => {
                        fallen.iter().find(|(u, _, _)| *u == id).map(|(_, at, k)| (*at, *k == MobKind::Hoglin))
                    }
                };
                if let Some((at, hoglin)) = death.filter(|(at, _)| at.distance_squared(m.pos) <= 32.0 * 32.0) {
                    n.celebrate_left = CELEBRATION_TIME;
                    n.celebrate_at = at;
                    n.dancing = hoglin && rng.chance(DANCE_CHANCE);
                }
            }
            // Spread the looks so the work doesn't land on one tick.
            n.sense_timer = SENSE_INTERVAL * rng.range(0.8, 1.2);
            if matches!(m.kind, MobKind::Hoglin | MobKind::Piglin) {
                n.scan_timer -= SENSE_INTERVAL;
                if n.scan_timer <= 0.0 {
                    n.scan_timer = SCAN_INTERVAL;
                    n.repellent = find_repellent(world, m.pos.floor().as_ivec3(), m.kind);
                }
                m.scan_adults(world, view);
            }
            match m.kind {
                MobKind::Hoglin => sense_hoglin(m, view, world, ctx),
                MobKind::Zoglin => sense_zoglin(m, view, world, ctx),
                MobKind::Strider => {}
                _ => {
                    if let Some(prey) = sense(m, view, items, world, ctx, rng, allow_pickup) {
                        hunts.push((m.pos, m.uid, prey));
                    }
                }
            }
            let n = m.nether.as_mut().unwrap();
            if !n.refresh_goal(m.team, view, ctx) {
                n.goal = Goal::None;
            }
        }
        // Java's `StartHuntingHoglin`: the piglins around a hunter join in
        // and none of them hunts again for a while.
        for (pos, hunter, prey) in hunts {
            self.broadcast_anger(pos, Foe::Mob(prey), hunter);
            for m in &mut self.mobs {
                if is_piglin(m.kind)
                    && !m.baby
                    && m.pos.distance_squared(pos) <= ANGER_RANGE * ANGER_RANGE
                    && let Some(n) = m.nether.as_mut()
                {
                    n.hunt_cooldown = n.hunt_cooldown.max(self.rng.range(30.0, 120.0));
                }
            }
        }
    }

    /// After the mobs have moved: mob-on-mob hits, finished admiring,
    /// item pickups and zombification.
    pub(super) fn nether_upkeep(&mut self, ctx: &Ctx, events: &mut Vec<EntityEvent>) -> super::relations::RemovedMobs {
        let mut removed = super::relations::RemovedMobs::default();
        self.resolve_mob_hits(events);
        if self.nether_view.is_empty() {
            return removed;
        }
        let mut i = 0;
        while i < self.mobs.len() {
            if !self.mobs[i].simulation_active {
                i += 1;
                continue;
            }
            let Some(n) = self.mobs[i].nether.as_mut() else {
                i += 1;
                continue;
            };
            if std::mem::take(&mut n.convert) {
                self.zombify(i, events, &mut removed);
            }
            if self.mobs[i].nether.as_ref().is_some_and(|n| n.barter) {
                self.finish_admiring(i, ctx);
            }
            if self.mobs[i].alive() && self.mobs[i].nether.as_ref().is_some_and(|n| matches!(n.goal, Goal::Fetch(_))) {
                self.pick_up(i, events);
            }
            i += 1;
        }
        removed
    }

    /// Mob melee and projectile hits share retaliation and kill attribution.
    pub fn resolve_mob_hits(&mut self, events: &mut Vec<EntityEvent>) {
        // v1.0 gap Track 2b: a mob's spear contact that deals damage is a
        // melee hit (`hurtServer` with the weapon's damage source, pushed
        // away from the attacker); its facing push and dismount follow.
        let stab_push = |s: &super::weapon_hits::MobStab, pos: Option<DVec3>| {
            let away = pos.map_or(DVec3::ZERO, |p| (p - s.origin).with_y(0.0).normalize_or_zero());
            away * 6.0 + DVec3::Y * 5.0
        };
        let hits: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                &EntityEvent::MobHit { target, attacker, damage, knockback, melee } => {
                    Some((target, attacker, damage, knockback, melee))
                }
                EntityEvent::MobStab(s) => s.damage.map(|damage| {
                    let pos = self.mobs.iter().find(|m| m.uid == s.target).map(|m| m.pos);
                    (s.target, s.attacker, damage, stab_push(s, pos), true)
                }),
                _ => None,
            })
            .collect();
        let stabs: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                EntityEvent::MobStab(s) => Some(*s),
                _ => None,
            })
            .collect();
        // v1.2 Track 7: the attackers whose hit on a mob landed, for their
        // `playAttackSound`s.
        let mut landed: Vec<(u32, u32)> = Vec::new();
        if !hits.is_empty() || !stabs.is_empty() {
            events.retain(|e| !matches!(e, EntityEvent::MobHit { .. } | EntityEvent::MobStab(_)));
            for (target, attacker, damage, knockback, melee) in hits {
                let Some(i) = self.mobs.iter().position(|m| m.uid == target && m.alive()) else { continue };
                let (kind, pos, burning) = (self.mobs[i].kind, self.mobs[i].pos, self.mobs[i].burning);
                if melee && kind == MobKind::Piglin {
                    self.hoglin_strike(attacker, target, pos);
                }
                // v0.16 Track H: `WitherBoss.hurtServer` refuses hits from
                // `#wither_friends`; any other hit feeds its `HurtByTargetGoal`.
                if kind == MobKind::Wither {
                    let friend = self.mobs.iter().any(|m| m.uid == attacker && super::wither::friend(m.kind));
                    if friend || self.mobs[i].wither.as_ref().is_some_and(|s| s.invul > 0) {
                        continue;
                    }
                }
                // `Mob.doHurtTarget`: `EnchantmentHelper.modifyDamage` adds the
                // main-hand weapon's Smite or Bane of Arthropods when the target
                // is sensitive to it (Sharpness is already in the attack).
                let weapon = if melee {
                    self.mobs
                        .iter()
                        .find(|m| m.uid == attacker)
                        .and_then(|a| a.main_hand())
                        .map(|s| s.active_enchants())
                } else {
                    None
                };
                let damage =
                    damage + weapon.map_or(0.0, |w| crate::enchant::creature_damage_bonus(w, kind.enchant_target()));
                // v1.0 gap Track 8d: a hit the hurt cooldown (or anything
                // else in `hurtServer`) refuses leaves no trace.
                self.mobs[i].hurt_server_entry();
                if self.mobs[i].gate.is_some() {
                    let kind = self.mobs.iter().find(|m| m.uid == attacker).map(|m| m.kind);
                    let shot = self.mobs[i].striker.as_ref().map(|s| s.damage);
                    let hit = kind.map_or("mob_attack", |k| super::loot_context::mob_hit_damage(k, melee));
                    self.mobs[i].expect_hit(shot.unwrap_or(hit), Some(super::trident::Owner::Mob(attacker)));
                }
                if self.mobs[i].refuses_hit(damage) {
                    continue;
                }
                landed.push((attacker, target));
                // v1.8 Track 1: the hit's damage type and entities, for the
                // death's loot context; a mob's projectile recorded its own.
                let attacker_kind = self.mobs.iter().find(|m| m.uid == attacker).map(|m| m.kind);
                let shot = self.mobs[i].striker.take();
                self.mobs[i].striker = Some(super::loot_context::Striker {
                    direct: shot.and_then(|s| s.direct).or(Some(super::loot_context::Direct::Attacker)),
                    ..super::loot_context::Striker::mob(
                        attacker,
                        shot.map(|s| s.damage).unwrap_or_else(|| {
                            attacker_kind.map_or("mob_attack", |k| super::loot_context::mob_hit_damage(k, melee))
                        }),
                    )
                });
                // v1.4: a tamed wolf's hit counts as its owner's.
                let owner = self.mobs.iter().find(|m| m.uid == attacker && m.kind == MobKind::Wolf);
                if let Some(owner) = owner.and_then(|m| m.animal.as_ref()).and_then(|a| a.owner) {
                    self.mobs[i].credit(owner);
                }
                let anger = self.mobs[i].provocation();
                let before = self.mobs[i].health;
                // v1.0 second gap round R3: `Mob.doHurtTarget`'s knockback on
                // a mob: `hurtServer`'s push away from the attacker, then
                // `getKnockback` (`attack_knockback` plus its weapon's
                // Knockback, over two) along its facing. Hoglins and zoglins
                // toss (`throwTarget`) and iron golems lift instead, in their
                // own impulses.
                let java = self
                    .mobs
                    .iter()
                    .find(|m| m.uid == attacker)
                    .filter(|a| melee && !matches!(a.kind, MobKind::Hoglin | MobKind::Zoglin | MobKind::IronGolem))
                    .map(|a| {
                        let level = u32::from(crate::mining::weapon_extras(a.main_hand()).0);
                        (a.pos, crate::knockback::attack_strength(a.attack_knockback(), level, false))
                    });
                let killed = match java {
                    Some((from, extra)) => {
                        let dir = (pos - from).with_y(0.0).normalize_or(DVec3::X);
                        let yaw = (-dir.x).atan2(dir.z).to_degrees() as f32;
                        let facing = (extra > 0.0).then(|| crate::knockback::Push::facing(f64::from(extra), yaw));
                        let hurt = Some(crate::knockback::Push::hurt(from, pos));
                        self.mobs[i].damage_knocked(damage, hurt, facing.as_slice(), &mut self.rng)
                    }
                    None => self.mobs[i].damage(damage, Some(knockback), &mut self.rng),
                };
                // `doPostAttackEffects` on a hit that hurt: Bane's Slowness IV.
                if let Some(w) = weapon
                    && self.mobs[i].health < before
                {
                    self.bane_slowness(i, w);
                }
                if kind == MobKind::Enderman
                    && self.mobs.iter().any(|m| m.uid == attacker && m.kind == MobKind::Endermite)
                {
                    self.mobs[i].set_provocation(anger);
                }
                self.hurt_by_mob(i, attacker, true);
                // R16b: a pufferfish's sting poisons and sounds once it hurts.
                self.pufferfish_stung(i, attacker, events);
                // R12d: the wither skeleton's and cave spider's
                // `doHurtTarget` effects on a mob, as on players.
                if melee {
                    self.hostile_melee_effects(i, attacker);
                }
                // R11d: a bee's sting that hurt (`Bee.doHurtTarget`).
                self.bee_stung_mob(i, attacker, events);
                let wolf_kill = self.mobs.iter().any(|m| {
                    m.uid == attacker && m.kind == MobKind::Wolf && m.animal.as_ref().is_some_and(|a| a.owner.is_some())
                });
                if killed {
                    self.drop_loot_with_fire(kind, pos, 0, burning, wolf_kill);
                    self.creeper_disc(kind, pos, attacker);
                }
            }
            for stab in stabs {
                self.finish_mob_stab(stab);
            }
        }
        // v1.2 Track 7: `playAttackSound` after a hit on a mob that landed;
        // one that didn't is silent. Hits on players are the game's to
        // resolve (`AttackSound` with a player target goes on).
        events.retain(|e| match *e {
            EntityEvent::AttackSound { attacker, target: Foe::Mob(target), .. } => landed.contains(&(attacker, target)),
            _ => true,
        });
        for e in events.iter_mut() {
            if let EntityEvent::AttackSound { target: Foe::Mob(_), sound, pos, .. } = *e {
                *e = EntityEvent::Sound { sound, pos };
            }
        }
    }

    /// What mob `attacker`'s damage to mob `i` leaves behind
    /// (`setLastHurtByMob`, read by each mob's `HurtByTargetGoal` and
    /// brain): the warden's, nether mobs', polar bears', pandas',
    /// armadillos', endermites' and raiders' anger, and a tamed animal's
    /// owner's wolves. `direct` as for [`Entities::warden_hurt`].
    pub(super) fn hurt_by_mob(&mut self, i: usize, attacker: u32, direct: bool) {
        // R12b: `setLastHurtByMob`'s timestamp; R12c: and the attacker.
        self.mobs[i].set_last_hurt_by(super::mob::goals::Foe::Mob(attacker));
        self.warden_hurt(i, crate::world::vibration::EntityRef::Mob(attacker), direct);
        self.nether_hurt(i, Foe::Mob(attacker));
        self.polar_hurt(i, Foe::Mob(attacker));
        self.panda_hurt(i, Foe::Mob(attacker));
        self.armadillo_hurt(i, Foe::Mob(attacker));
        self.endermite_hurt(i, Foe::Mob(attacker));
        self.illager_hurt(i, Foe::Mob(attacker));
        // R11: a wolf's own `lastHurtByMob`, for its `HurtByTargetGoal`
        // (`mob::wolf`); Java's other wolves answer only their owner's hurt.
        self.player_hurts = self.player_hurts.wrapping_add(1);
        let stamp = self.player_hurts;
        self.mobs[i].wolf_hurt_by(super::mob::goals::Foe::Mob(attacker), stamp);
        // R11c: a llama's own `getLastHurtByMob` (`mob::llama`), and a
        // wandering trader's, which its trader llamas defend it from.
        self.mobs[i].llama_hurt_by(super::mob::goals::Foe::Mob(attacker), stamp);
        if self.mobs[i].kind == MobKind::WanderingTrader
            && let Some(id) = self.mobs[i].villager.as_ref().map(|v| v.id)
        {
            self.trader_hurt_by.insert(id, (super::mob::goals::Foe::Mob(attacker), stamp));
        }
    }

    /// A player opened a container or broke a block piglins guard at `at`:
    /// idle piglins within 16 blocks turn on them (only those that can see
    /// it happen when `only_if_seen`, as for opening a chest).
    pub fn piglins_notice<W: MobWorld + ?Sized>(&mut self, player: PlayerId, at: DVec3, only_if_seen: bool, world: &W) {
        // v1.12 Track 5: `setAngerTarget` refuses a teammate.
        let team = self.player_team(player);
        for m in &mut self.mobs {
            if m.kind != MobKind::Piglin || !m.alive() || (at - m.pos).abs().cmpgt(DVec3::splat(ANGER_RANGE)).any() {
                continue;
            }
            if m.team.is_some() && m.team == team {
                continue;
            }
            let eye = m.look_eye();
            let Some(n) = m.nether.as_mut() else { continue };
            if n.idle() && (!only_if_seen || super::mob::line_of_sight(world, eye, at + DVec3::Y * 1.5)) {
                n.anger(Foe::Player(player));
                n.sense_timer = 0.0;
                // `angerNearbyPiglins` under `universal_anger`: the nearest
                // visible player instead, if there is one.
                if self.neutral_universal_anger {
                    n.universal = UNIVERSAL_ANGER_TIME;
                    n.universal_pick = true;
                }
            }
        }
    }

    /// Java's `wasHurtBy` for the mob at `index`, hurt by `foe`: it drops
    /// what it was admiring, then a baby runs and alerts the adults while an
    /// adult fights back alongside the adults around it.
    pub(super) fn nether_hurt(&mut self, index: usize, foe: Foe) {
        let seen = match foe {
            Foe::Mob(a) => self.nether_view.iter().find(|s| s.uid == a).copied(),
            Foe::Player(_) => None,
        };
        let attacker = seen.map(|s| s.kind);
        // v1.12 Track 5: `Sensor.isEntityAttackable` (the hoglin's
        // `maybeRetaliate`) and `isEntityAttackableIgnoringLineOfSight` (the
        // piglin's) refuse an attacker the mob `isAlliedTo`.
        let attackable = self.mobs.get(index).is_some_and(|m| !self.nether_allied(m.team, foe));
        let Some(m) = self.mobs.get_mut(index) else { return };
        let (kind, pos, baby, uid, alive) = (m.kind, m.pos, m.baby, m.uid, m.alive());
        let Some(n) = m.nether.as_mut() else { return };
        if foe == Foe::Mob(uid) {
            return;
        }
        match kind {
            MobKind::Zoglin => {
                n.anger(foe);
                n.sense_timer = 0.0;
                return;
            }
            MobKind::Hoglin => {
                n.pacified = 0.0;
                n.sense_timer = 0.0;
                if baby {
                    m.start_retreat(foe, &mut self.rng);
                } else if attacker == Some(MobKind::Piglin) && n.flee_left > 0.0 {
                    return;
                } else if attacker != Some(MobKind::Hoglin) && attackable {
                    n.anger(foe);
                    n.foe_left = HOGLIN_ANGER;
                    self.broadcast_hoglins(index, foe);
                }
                return;
            }
            k if !is_piglin(k) => return,
            _ => {}
        }
        if is_piglin_kind(attacker) {
            return;
        }
        // Java `wasHurtBy` erases `CELEBRATE_LOCATION` and `DANCING`.
        n.celebrate_left = 0.0;
        n.dancing = false;
        // Interrupted admiring: no barter; anything but currency is kept.
        // A lethal hit leaves the offhand intact for the death-loot path.
        let interrupted = if alive { n.offhand.take() } else { None };
        let overflow = if let Some(stack) = interrupted {
            n.admire_left = 0.0;
            if !is_barter_currency(stack.item) { pocket(n, stack) } else { None }
        } else {
            None
        };
        if matches!(foe, Foe::Player(_)) {
            n.admire_disabled = ADMIRE_DISABLED_TIME;
        }
        if kind == MobKind::Piglin
            && !baby
            && n.group.outnumbered()
            && let Some(s) = seen.filter(|s| s.kind == MobKind::Hoglin)
        {
            self.retreat_together(index, foe, s.pos);
            if let Some(stack) = overflow {
                self.throw_from_mob(stack, pos, None);
            }
            return;
        }
        // `maybeRetaliate` under `universal_anger`: angry at the nearest
        // visible player (the attacker if none), and every adult piglin
        // around turns on the player nearest it.
        let universal = !baby && attackable && matches!(foe, Foe::Player(_)) && self.neutral_universal_anger;
        if baby {
            n.flee_from = Some(foe);
            n.flee_left = BABY_FLEE_TIME;
            n.foe = None;
        } else if attackable {
            n.anger(foe);
        }
        if universal {
            n.universal = UNIVERSAL_ANGER_TIME;
            n.universal_pick = true;
        }
        n.sense_timer = 0.0;
        if baby {
            m.stop_brain_walk();
        }
        if let Some(stack) = overflow {
            self.throw_from_mob(stack, pos, None);
        }
        if universal {
            self.broadcast_universal_anger(pos, uid);
        } else if attackable {
            self.broadcast_anger(pos, foe, uid);
        }
    }

    /// v1.12 Track 5: `Entity.isAlliedTo` between a nether mob on `team`
    /// and `foe`: both on one scoreboard team.
    fn nether_allied(&self, team: Option<u16>, foe: Foe) -> bool {
        self.allied_teams(foe)(team)
    }

    /// v1.12 Track 5: whether a mob on a team `isAlliedTo` `foe` (the
    /// foe's scoreboard team, read once).
    fn allied_teams(&self, foe: Foe) -> impl Fn(Option<u16>) -> bool + use<> {
        let other = match foe {
            Foe::Player(id) => self.player_team(id),
            Foe::Mob(uid) => self
                .nether_view
                .iter()
                .find(|s| s.uid == uid)
                .map_or_else(|| self.mobs.iter().find(|m| m.uid == uid).and_then(|m| m.team), |s| s.team),
        };
        move |team| team.is_some() && team == other
    }

    /// Java's `broadcastUniversalAnger`: each adult piglin around `pos`
    /// turns on the nearest player it can see, if any, at its next look.
    fn broadcast_universal_anger(&mut self, pos: DVec3, except: u32) {
        let r2 = ANGER_RANGE * ANGER_RANGE;
        for m in &mut self.mobs {
            if !is_piglin(m.kind) || m.baby || m.uid == except || !m.alive() || m.pos.distance_squared(pos) > r2 {
                continue;
            }
            if let Some(n) = m.nether.as_mut() {
                n.universal_pick = true;
                n.sense_timer = 0.0;
            }
        }
    }

    /// Java's hoglin `broadcastAttackTarget`: visible adult hoglins
    /// that aren't pacified or busy join the attack.
    fn broadcast_hoglins(&mut self, index: usize, foe: Foe) {
        let allied = self.allied_teams(foe);
        self.for_visible_peers(index, |m, _| {
            if !allied(m.team)
                && let Some(n) = m.nether.as_mut()
                && n.foe.is_none()
                && n.pacified <= 0.0
            {
                n.anger(foe);
                n.foe_left = HOGLIN_ANGER;
                n.sense_timer = 0.0;
            }
        });
    }

    /// Java's `broadcastAngerTarget`: adult piglins around `pos` that aren't
    /// already angry take up the fight.
    fn broadcast_anger(&mut self, pos: DVec3, foe: Foe, except: u32) {
        let r2 = ANGER_RANGE * ANGER_RANGE;
        // v1.12 Track 5: `setAngerTarget` (`isEntityAttackableIgnoringLineOfSight`)
        // on each piglin, which won't turn on its own team.
        let allied = self.allied_teams(foe);
        for m in &mut self.mobs {
            if !is_piglin(m.kind) || m.baby || m.uid == except || !m.alive() {
                continue;
            }
            if m.pos.distance_squared(pos) <= r2
                && !allied(m.team)
                && let Some(n) = m.nether.as_mut()
                && n.foe.is_none()
                && !n.is_admiring()
            {
                n.anger(foe);
                n.sense_timer = 0.0;
            }
        }
    }

    /// Admiring is over. Adults barter gold ingots away; other loved items
    /// (and babies' gold) are kept.
    fn finish_admiring(&mut self, index: usize, ctx: &Ctx) {
        let m = &mut self.mobs[index];
        let (pos, baby) = (m.pos, m.baby);
        let Some(n) = m.nether.as_mut() else { return };
        n.barter = false;
        let Some(stack) = n.offhand.take() else { return };
        // Java `stopHoldingOffHandItem`: an adult equips an admired item
        // that isn't the barter currency if it may (`equipItemIfPossible`:
        // `canReplaceCurrentItem`, the replaced piece dropping when
        // `max(nextFloat − 0.1, 0)` falls under its slot's drop chance, the
        // new one's drop guaranteed), else pockets it. v1.0 second gap round
        // R12b: weapons too (a golden axe over a golden sword, a crossbow
        // kept), and a baby equips what it can, else holds it in its main
        // hand (pocketing a loved item it held there, throwing anything else).
        if baby || !is_barter_currency(stack.item) {
            let m = &self.mobs[index];
            if let Some(slot) = piglin_equip_slot(m, &stack) {
                if let Some(old) = self.piglin_equip(index, slot, stack) {
                    self.items.push(ItemEntity::new(
                        old,
                        pos + DVec3::Y * 0.5,
                        DVec3::ZERO,
                        PICKUP_DELAY,
                        &mut self.rng,
                    ));
                }
                return;
            }
            if baby {
                let m = &mut self.mobs[index];
                let main = m.equipment.take(super::equipment::Slot::MainHand);
                let thrown = match main {
                    Some(held) if is_loved(held.item) => pocket(m.nether.as_mut().unwrap(), held),
                    other => other,
                };
                // `holdInMainHand`: `setItemSlotAndDropWhenKilled`, persistent.
                m.equipment.set(super::equipment::Slot::MainHand, Some(stack));
                m.equipment.set_guaranteed_drop(super::equipment::Slot::MainHand);
                m.persistent = true;
                if let Some(thrown) = thrown {
                    self.throw_from_mob(thrown, pos, None);
                }
                return;
            }
            let n = self.mobs[index].nether.as_mut().unwrap();
            if let Some(overflow) = pocket(n, stack) {
                self.throw_from_mob(overflow, pos, None);
            }
            return;
        }
        // Java throws the loot toward the nearest player in view, otherwise
        // somewhere random.
        let toward = ctx
            .players
            .iter()
            .filter(|t| t.alive && t.pos.distance_squared(pos) < ANGER_RANGE * ANGER_RANGE)
            .min_by(|a, b| a.pos.distance_squared(pos).total_cmp(&b.pos.distance_squared(pos)))
            .map(|t| t.pos);
        // v1.7 Track 2: a pack's `gameplay/piglin_bartering` rolls instead.
        let piglin = self.mobs.iter().position(|m| m.pos == pos && m.kind == MobKind::Piglin);
        match self.pack_gift("minecraft:gameplay/piglin_bartering", piglin, pos) {
            Some(stacks) => {
                for stack in stacks {
                    self.throw_from_mob(stack, pos, toward);
                }
            }
            None => {
                if let Some(stack) = barter(&mut self.rng) {
                    self.throw_from_mob(stack, pos, toward);
                }
            }
        }
    }

    /// Java's `BehaviorUtils.throwItem`: tossed from the mob's chest at 0.3
    /// blocks a tick toward `toward` (or a random direction).
    fn throw_from_mob(&mut self, stack: Stack, pos: DVec3, toward: Option<DVec3>) {
        let from = pos + DVec3::Y * 1.2;
        let dir = match toward {
            Some(t) => (t + DVec3::Y - from).normalize_or(DVec3::X),
            None => {
                let a = self.rng.range(0.0, TAU) as f64;
                DVec3::new(a.cos(), 0.3, a.sin()).normalize()
            }
        };
        let vel = dir * 6.0 + DVec3::Y * 1.0;
        self.items.push(ItemEntity::new(stack, from, vel, PICKUP_DELAY * 4.0, &mut self.rng));
    }

    /// A fetching piglin picks up the wanted item it reached.
    fn pick_up(&mut self, index: usize, events: &mut Vec<EntityEvent>) {
        // The shared flag follows the world's mobGriefing gamerule.
        if !self.villager_griefing {
            return;
        }
        let m = &self.mobs[index];
        let reach = m.shape().half_width + 1.0;
        let Some(j) = self.items.iter().position(|it| {
            let d = it.pos - m.pos;
            it.pickup_delay <= 0.0
                && d.x.abs() <= reach
                && d.z.abs() <= reach
                && (-0.5..m.shape().height + 0.5).contains(&d.y)
                && piglin_wants(m, &it.stack)
        }) else {
            return;
        };
        let item = self.items[j].stack.item;
        let take = if item == Item::GOLD_NUGGET { self.items[j].stack.count } else { 1 };
        let carried = Stack { count: take, ..self.items[j].stack };
        // `PiglinAi.pickUpItem`: a loved item is admired, food eaten, and
        // anything else equipped if `equipItemIfPossible` takes it (R12:
        // armor; R12b: weapons and the rest), else pocketed.
        let equip =
            (!is_food(item) && !is_loved(item)).then(|| piglin_equip_slot(&self.mobs[index], &carried)).flatten();
        let mut overflow = None;
        if let Some(slot) = equip {
            overflow = self.piglin_equip(index, slot, carried);
        }
        let thrower = self.items[j].thrower;
        let m = &mut self.mobs[index];
        m.took_thrown(thrower, self.items[j].stack);
        let Some(n) = m.nether.as_mut() else { return };
        if is_food(item) {
            n.ate = EAT_COOLDOWN;
        } else if is_loved(item) {
            n.offhand = Some(carried);
            n.admire_left = ADMIRE_TIME;
            events.push(EntityEvent::Sound { sound: MobSound::Ambient(m.kind), pos: m.pos + DVec3::Y * 1.6 });
        } else if equip.is_none() {
            overflow = pocket(n, carried);
        }
        let n = m.nether.as_mut().unwrap();
        n.goal = Goal::None;
        n.sense_timer = 0.0;
        // Java marks mobs that pick items up persistent.
        m.persistent = true;

        let pos = m.pos;
        let stack = &mut self.items[j].stack;
        if stack.count <= take {
            self.items.swap_remove(j);
        } else {
            stack.count -= take;
        }
        if let Some(stack) = overflow {
            self.throw_from_mob(stack, pos, None);
        }
    }

    /// `AbstractPiglin.finishConversion` and `Hoglin.finishConversion`.
    /// Piglin inventory and the admired item drop before the replacement
    /// takes over the other gear.
    fn zombify(&mut self, index: usize, events: &mut Vec<EntityEvent>, removed: &mut super::relations::RemovedMobs) {
        let old = &self.mobs[index];
        let into = match old.kind {
            MobKind::Piglin | MobKind::PiglinBrute => MobKind::ZombifiedPiglin,
            MobKind::Hoglin => MobKind::Zoglin,
            _ => return,
        };
        let carried: Vec<Stack> =
            old.nether.as_ref().map(|n| n.pocket.iter().copied().chain(n.offhand).collect()).unwrap_or_default();
        let pos = old.pos;
        let weapon = (into == MobKind::ZombifiedPiglin && old.nether.is_some()).then(|| old.nether_weapon());
        // R16c: `finishConversion`'s `makeSound(…_CONVERTED_TO_ZOMBIFIED)`
        // at the voice pitch (the new mob's call stood in).
        let cue = match old.kind {
            MobKind::Piglin => crate::event_cues::Cue::PiglinConvertedToZombified,
            MobKind::PiglinBrute => crate::event_cues::Cue::PiglinBruteConvertedToZombified,
            _ => crate::event_cues::Cue::HoglinConvertedToZombified,
        };
        let sound = if old.baby { MobSound::EventWith(cue, 1000, 1500) } else { MobSound::Event(cue) };
        if !old.silent() {
            events.push(EntityEvent::Sound { sound, pos });
        }
        self.convert_mob_in_batch(index, into, removed);
        let mob = &mut self.mobs[index];
        mob.held = weapon;
        mob.effects.add(crate::simulation::effects::Effect::Nausea, 0, 200);
        for stack in carried {
            self.items.push(ItemEntity::new(stack, pos + DVec3::Y * 0.5, DVec3::ZERO, PICKUP_DELAY, &mut self.rng));
        }
    }

    /// Pocket and admired-item drops for a nether mob that died at `pos`:
    /// carried items always. Worn armor and (R12b) the weapon are in
    /// [`Mob::equipment`] and drop with every other mob's
    /// (`Mob.dropCustomDeathLoot`).
    pub(super) fn equipment_drops(&mut self, kind: MobKind, pos: DVec3, _looting: u8, _player_kill: bool) {
        let Some(m) = self.mobs.iter_mut().find(|m| {
            m.kind == kind
                && !m.alive()
                && m.pos.distance_squared(pos) < 0.01
                && m.nether.as_ref().is_some_and(|n| !n.loot_dropped)
        }) else {
            return;
        };
        let n = m.nether.as_mut().unwrap();
        n.loot_dropped = true;
        let mut out: Vec<Stack> = n.pocket.clone();
        out.extend(n.offhand);
        for stack in out {
            let vel = DVec3::new(self.rng.range(-1.5, 1.5) as f64, 4.0, self.rng.range(-1.5, 1.5) as f64);
            self.items.push(ItemEntity::new(stack, pos + DVec3::Y * 0.5, vel, PICKUP_DELAY, &mut self.rng));
        }
    }

    /// Persistent nether mobs, as JSON for the level file.
    pub fn nether_mobs_to_string(&self) -> String {
        // v1.12 Track 6: a vehicle is saved with its riders, as Java saves
        // passengers with their vehicle.
        let ridden: rustc_hash::FxHashSet<u32> = self
            .mobs
            .iter()
            .chain(self.storage.mobs())
            .filter_map(|m| m.riding.filter(|v| v & super::mounts::MOB_VEHICLE != 0))
            .map(|v| v & !super::mounts::MOB_VEHICLE)
            .collect();
        let mobs: Vec<Value> = self
            .mobs
            .iter()
            .chain(self.storage.mobs())
            .filter(|m| {
                // Breedable mobs (natural axolotls and hoglins too) keep being saved
                // although natural ones no longer require persistence.
                (m.persistent
                    || m.came_from_bucket()
                    || m.uuid.is_some()
                    // v1.4 Track 5: a tagged mob keeps its tags.
                    || !m.tags.is_empty()
                    || m.custom_data.is_some()
                    || !m.flags.is_empty()
                    || m.name.as_str().is_some()
                    || m.can_pick_up_loot
                    || m.portal_cooldown > 0
                    || m.lightning_charged
                    || m.ignited
                    || m.kind.never_distance_despawns()
                    || m.kind.has_animal_state()
                    || super::camel_husk::mob_mount(m.kind)
                    || m.riding.is_some()
                    || m.player_passenger.is_some()
                    || (m.uid != 0 && ridden.contains(&m.uid))
                    || matches!(m.kind, MobKind::Zombie | MobKind::Husk | MobKind::Drowned | MobKind::Frostbite)
                    || matches!(m.kind, MobKind::Stray | MobKind::Bogged | MobKind::Phantom)
                    || m.kind == MobKind::Bat
                    // `Lifetime` keeps counting across a restart.
                    || m.kind == MobKind::Endermite
                    // Java saves every sulfur cube with its chunk.
                    || m.kind == MobKind::SulfurCube
                    // Raid membership, spells, a vex's life and owner.
                    || m.illager.is_some()
                    // A heart's protector keeps its binding across a restart.
                    || m.creaking.as_ref().is_some_and(|s| s.home.is_some())
                    || m.freezing.as_ref().is_some_and(|f| f.exposure > 0 || f.conversion.is_some()))
                    && m.alive()
                    && m.villager.is_none()
                    && !matches!(m.kind, MobKind::IronGolem | MobKind::SnowGolem | MobKind::TraderLlama)
            })
            .map(save_mob)
            .collect();
        let mut bastions: Vec<[i32; 3]> = self.bastions_populated.iter().map(|p| p.to_array()).collect();
        bastions.sort_unstable();
        let mut structures: Vec<_> = self.structures_populated.iter().map(|p| p.to_array()).collect();
        structures.sort_unstable();
        let mut generation: Vec<_> = self.generation_populated.iter().map(|p| p.to_array()).collect();
        generation.sort_unstable();
        json!({ "mobs": mobs, "bastions": bastions, "structures": structures,
            "generation": generation, "spawn_ticks": self.spawn_ticks })
        .to_string()
    }

    /// Restores [`Entities::nether_mobs_to_string`], skipping bad entries.
    pub fn load_nether_mobs(&mut self, text: &str) {
        let Ok(root) = serde_json::from_str::<Value>(text) else { return };
        self.spawn_ticks = root["spawn_ticks"].as_u64().unwrap_or(0);
        if let Some(done) = root["generation"].as_array() {
            self.generation_populated.extend(done.iter().filter_map(|p| {
                let p = p.as_array()?;
                Some(glam::IVec2::new(
                    i32::try_from(p.first()?.as_i64()?).ok()?,
                    i32::try_from(p.get(1)?.as_i64()?).ok()?,
                ))
            }));
        }
        if let Some(done) = root["bastions"].as_array() {
            self.bastions_populated.extend(done.iter().filter_map(|p| {
                let p = p.as_array()?;
                let c = |i: usize| p.get(i)?.as_i64().and_then(|v| i32::try_from(v).ok());
                Some(IVec3::new(c(0)?, c(1)?, c(2)?))
            }));
        }
        if let Some(done) = root["structures"].as_array() {
            self.structures_populated.extend(done.iter().filter_map(|p| {
                let p = p.as_array()?;
                Some(IVec3::new(
                    i32::try_from(p.first()?.as_i64()?).ok()?,
                    i32::try_from(p.get(1)?.as_i64()?).ok()?,
                    i32::try_from(p.get(2)?.as_i64()?).ok()?,
                ))
            }));
        }
        let Some(mobs) = root["mobs"].as_array() else { return };
        // Saves from before generation herds have no markers. Their animals came
        // from the old continuous spawner around the player's path, so columns
        // within two of a saved animal count as populated rather than gaining a second herd.
        let legacy = root.get("generation").is_none();
        for mut mob in mobs.iter().filter_map(load_mob) {
            if mob.uid == 0 || self.mobs.iter().any(|m| m.uid == mob.uid) {
                self.next_uid = self.next_uid.max(1);
                mob.uid = self.next_uid;
            }
            self.next_uid = self.next_uid.max(mob.uid.saturating_add(1));
            // Skeleton horses can't wear horse armor (`#can_wear_horse_armor`);
            // armor an older build let one wear drops beside it.
            if !super::mounts::wears_horse_armor(mob.kind)
                && let Some(s) = mob.mount.as_mut()
                && let Some(stack) = s.slots[1].take_if(|s| {
                    s.item.body_armor().is_some_and(|(fits, _)| fits == crate::equipment::BodyArmor::Horse)
                })
            {
                self.scatter(stack, mob.pos);
            }
            if legacy && mob.kind.category() == super::category::MobCategory::Creature {
                let c = glam::IVec2::new((mob.pos.x / 16.0).floor() as i32, (mob.pos.z / 16.0).floor() as i32);
                for dz in -2..=2 {
                    for dx in -2..=2 {
                        self.generation_populated.insert(c + glam::IVec2::new(dx, dz));
                    }
                }
            }
            self.mobs.push(mob);
        }
    }
}

impl Entities {
    /// Bastion remnants come with residents (Java places them as the
    /// structure generates): once a bastion near a player has loaded, its
    /// piglins and brutes spawn, persistent and staying near their piece.
    /// Populated bastions are remembered in the level file.
    pub(super) fn populate_bastions<W: MobWorld + ?Sized>(&mut self, dt: f32, world: &W, ctx: &Ctx) {
        // An Overworld made of a Nether biome has bastions too.
        if ctx.dimension == Dimension::End {
            return;
        }
        self.bastion_timer -= dt;
        if self.bastion_timer > 0.0 {
            return;
        }
        self.bastion_timer = RESIDENT_INTERVAL;
        for p in ctx.players.iter().map(|t| t.pos.floor().as_ivec3()) {
            for b in world.bastions_near(p, RESIDENT_RANGE) {
                let key = b.bounds.min;
                let (lo, hi) = (b.bounds.min, b.bounds.max);
                let mid = (lo + hi) / 2;
                let loaded = [lo, hi, mid, IVec3::new(lo.x, mid.y, hi.z), IVec3::new(hi.x, mid.y, lo.z)]
                    .into_iter()
                    .all(|c| world.loaded(c));
                let loaded = loaded
                    && b.template_residents.as_ref().is_none_or(|residents| {
                        residents.iter().all(|r| world.loaded(r.at - IVec3::Y) && world.loaded(r.at + IVec3::Y))
                    });
                if !loaded || !self.bastions_populated.insert(key) {
                    continue;
                }
                // Each bastion rolls its own residents, whoever finds it.
                let seed = crate::world::noise::hash3(key.x, key.y, key.z, world.seed() ^ 0xB1_6110);
                let mut rng = Rng::new(seed);
                if let Some(residents) = &b.template_residents {
                    for resident in residents {
                        let at = resident.at;
                        let Some(pos) = floor_in(world, resident.kind, at.x, at.z, at.y - 1, at.y - 1) else {
                            continue;
                        };
                        let mut mob = Mob::new(resident.kind, pos, rng.range(0.0, TAU));
                        mob.persistent = true;
                        if let Some(n) = mob.nether.as_mut() {
                            n.home = Some(pos);
                            n.hunt_cooldown = rng.range(30.0, 120.0);
                            n.cannot_hunt = resident.kind == MobKind::Hoglin;
                        }
                        if is_piglin(resident.kind) {
                            mob.set_nether_weapon(resident.weapon);
                        }
                        self.mobs.push(mob);
                    }
                    continue;
                }
                for piece in &b.pieces {
                    for &kind in residents(piece.kind) {
                        self.place_resident(world, kind, &piece.bounds, &mut rng);
                    }
                }
            }
        }
    }

    /// Puts one resident on a free floor spot inside `bounds`.
    fn place_resident<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        kind: Option<MobKind>,
        bounds: &crate::world::structure::Bounds,
        rng: &mut Rng,
    ) {
        let Some(kind) = kind else { return };
        for _ in 0..10 {
            let x = bounds.min.x + 1 + rng.next_int((bounds.max.x - bounds.min.x - 1).max(1) as u32) as i32;
            let z = bounds.min.z + 1 + rng.next_int((bounds.max.z - bounds.min.z - 1).max(1) as u32) as i32;
            let Some(pos) = floor_in(world, kind, x, z, bounds.min.y, bounds.max.y - 1) else { continue };
            let mut mob = Mob::new(kind, pos, rng.range(0.0, TAU));
            mob.persistent = true;
            if let Some(n) = mob.nether.as_mut() {
                n.home = Some(pos);
                // Java's bastion mob pools: melee 1, sword 4, crossbow 4.
                let weapon = match kind {
                    MobKind::PiglinBrute => Weapon::GoldenAxe,
                    _ => match rng.next_int(9) {
                        0 => Weapon::None,
                        1..=4 => Weapon::GoldenSword,
                        _ => Weapon::Crossbow,
                    },
                };
                // Java's `initMemories`: no hunting for the first 30-120 s.
                n.hunt_cooldown = rng.range(30.0, 120.0);
                // Stable hoglins can't be hunted.
                n.cannot_hunt = kind == MobKind::Hoglin;
                if is_piglin(kind) {
                    mob.set_nether_weapon(weapon);
                }
            }
            self.mobs.push(mob);
            return;
        }
    }
}

/// Residents of one bastion piece: Java fills its pieces from mob pools
/// with an empty option (`None`), roughly one or two piglins per room,
/// brutes guarding housing, towers, the treasure and the rampart, and
/// hoglins penned in the stables.
fn residents(kind: crate::world::bastion::PieceKind) -> &'static [Option<MobKind>] {
    use crate::world::bastion::PieceKind;
    const P: Option<MobKind> = Some(MobKind::Piglin);
    const B: Option<MobKind> = Some(MobKind::PiglinBrute);
    const H: Option<MobKind> = Some(MobKind::Hoglin);
    match kind {
        PieceKind::Housing => &[P, P, None, B],
        PieceKind::Court => &[P, P, None],
        PieceKind::Stable => &[P, P, None, H, H, H, H],
        PieceKind::Tower => &[P, B],
        PieceKind::Treasure => &[B, B, P, P],
        PieceKind::Bridge => &[P, None],
        PieceKind::Face => &[P, P, B],
    }
}

/// Feet position on a solid floor in column (x, z) between `lo` and `hi`,
/// out of lava and with room for `kind`.
fn floor_in<W: MobWorld + ?Sized>(world: &W, kind: MobKind, x: i32, z: i32, lo: i32, hi: i32) -> Option<DVec3> {
    let floor = (lo..=hi).rev().find(|&y| {
        world.block(IVec3::new(x, y, z)).is_some_and(|b| b.is_solid())
            && world.block(IVec3::new(x, y + 1, z)).is_some_and(|b| !b.is_solid() && !b.is_fluid())
    })?;
    let pos = DVec3::new(x as f64 + 0.5, floor as f64 + 1.0, z as f64 + 0.5);
    let shape = kind.shape();
    let clear = world.loaded(pos.floor().as_ivec3())
        && !crate::physics::overlaps_solid(world, pos, shape)
        && !crate::physics::touches_block(world, pos, shape, Block::is_fluid);
    clear.then_some(pos)
}

/// Adds a stack to a piglin's eight-slot inventory. Any remainder is
/// returned so the caller can throw it rather than losing existing items.
fn pocket(n: &mut NetherMob, mut stack: Stack) -> Option<Stack> {
    for slot in &mut n.pocket {
        if slot.stacks_with(&stack) {
            let moved = (slot.max() - slot.count).min(stack.count);
            slot.count += moved;
            stack.count -= moved;
            if stack.count == 0 {
                return None;
            }
        }
    }
    if n.pocket.len() < POCKET_SLOTS {
        n.pocket.push(stack);
        None
    } else {
        Some(stack)
    }
}

/// v1.0 second gap round R12: `Mob.canReplaceEqualItem`: more
/// enchantments, then less wear, then a custom name over none.
fn replaces_equal(new: &Stack, current: &Stack) -> bool {
    let (a, b) = (new.enchants.iter().count(), current.enchants.iter().count());
    if a != b {
        return a > b;
    }
    if new.damage != current.damage {
        return new.damage < current.damage;
    }
    new.name.as_str().is_some() && current.name.as_str().is_none()
}

/// v1.0 second gap round R12: `Piglin.canReplaceCurrentItem` for an armor
/// `stack` against what the piglin wears in its slot (`None` for anything
/// that isn't armor); [`piglin_can_replace`] for every slot.
#[cfg(test)]
pub(super) fn piglin_replaces_armor(m: &Mob, stack: &Stack) -> Option<bool> {
    let (piece, _) = stack.item.as_armor()?;
    Some(piglin_can_replace(m, stack, super::equipment::Slot::of_piece(piece)))
}

/// `#piglin_preferred_weapons` (a crossbow, a golden spear), which
/// `Piglin.getPreferredWeaponType` names for adults only.
fn piglin_preferred(m: &Mob, item: Item) -> bool {
    m.kind == MobKind::Piglin && !m.baby && (item == Item::CROSSBOW || item == crate::weapons::spear(Tier::Gold))
}

/// v1.0 second gap round R12b: `Piglin.canReplaceCurrentItem(new, current,
/// slot)`. Nothing replaces a piece with Curse of Binding
/// (`PREVENT_ARMOR_CHANGE`); a wanted item (loved, or an adult's preferred
/// weapon) replaces one that isn't and is never replaced by one; otherwise
/// `Mob.canReplaceCurrentItem`: an empty slot takes anything, armor by
/// `compareArmor` (`armor`, then `armor_toughness`), the main hand by
/// `compareWeapons` (the preferred weapon, then attack damage), ties by
/// [`replaces_equal`]. A brute (an `AbstractPiglin`, not a `Piglin`) keeps
/// `Mob`'s rule, with no preferred weapon.
pub(super) fn piglin_can_replace(m: &Mob, new: &Stack, slot: super::equipment::Slot) -> bool {
    let current = m.equipment.get(slot);
    if m.kind == MobKind::Piglin {
        if current.is_some_and(|c| c.enchants.has(crate::enchant::Enchantment::BindingCurse)) {
            return false;
        }
        let wanted = |s: &Stack| is_loved(s.item) || piglin_preferred(m, s.item);
        let (nw, cw) = (wanted(new), current.is_some_and(wanted));
        if nw != cw {
            return nw;
        }
    }
    let Some(current) = current else { return true };
    if slot.is_armor() {
        return super::mob_combat::can_replace(m.kind, new, Some(current), slot);
    }
    if slot != super::equipment::Slot::MainHand {
        return false;
    }
    // `compareWeapons`.
    if m.kind == MobKind::Piglin && !m.baby {
        let (np, cp) = (piglin_preferred(m, new.item), piglin_preferred(m, current.item));
        if np != cp {
            return np;
        }
    }
    let (na, ca) = (super::mob_combat::attack_modifier(new), super::mob_combat::attack_modifier(current));
    if na != ca { na > ca } else { replaces_equal(new, current) }
}

/// `Mob.equipItemIfPossible` for a piglin: the slot `stack` goes in, or
/// `None`. An armor piece its slot won't take goes in an empty main hand.
pub(super) fn piglin_equip_slot(m: &Mob, stack: &Stack) -> Option<super::equipment::Slot> {
    use super::equipment::Slot;
    let mut slot = super::mob_combat::slot_for(m.kind, stack);
    let mut replace = piglin_can_replace(m, stack, slot);
    if slot.is_armor() && !replace {
        slot = Slot::MainHand;
        replace = m.equipment.get(slot).is_none();
    }
    replace.then_some(slot)
}

/// `#piglin_repellents`: soul torches, soul lanterns and soul campfires.
fn is_piglin_repellent(item: Item) -> bool {
    if let Some(v) = crate::datapack::game_tags::item(crate::datapack::game_tags::ItemTag::PiglinRepellents, item) {
        return v;
    }
    use std::sync::OnceLock;
    static NAMED: OnceLock<Vec<Item>> = OnceLock::new();
    NAMED
        .get_or_init(|| {
            ["soul torch", "soul lantern", "soul campfire"].into_iter().filter_map(Item::from_name).collect()
        })
        .contains(&item)
}

/// R12b: `PiglinAi.wantsToPickup` for piglin `m`: [`wants`], then its
/// last branch: an item that isn't loved, food, a nugget or the currency
/// is wanted if `canReplaceCurrentItem` takes it.
pub(super) fn piglin_wants(m: &Mob, stack: &Stack) -> bool {
    let Some(n) = m.nether.as_deref() else { return false };
    let item = stack.item;
    if wants(n, m.baby, item) {
        return true;
    }
    m.kind == MobKind::Piglin
        && !(m.baby && ignored_by_babies(item))
        && !is_piglin_repellent(item)
        && !(n.admire_disabled > 0.0 && n.foe.is_some())
        && !is_barter_currency(item)
        && !is_loved(item)
        && item != Item::GOLD_NUGGET
        && !is_food(item)
        && piglin_can_replace(m, stack, super::mob_combat::slot_for(m.kind, stack))
}

impl Entities {
    /// `equipItemIfPossible`'s equip for piglin `index`: `stack` goes in
    /// `slot` (`setItemSlotAndDropWhenKilled`: its drop guaranteed) and the
    /// piglin turns persistent. Returns the replaced item when it drops
    /// (`max(nextFloat − 0.1, 0)` under the slot's old drop chance).
    fn piglin_equip(&mut self, index: usize, slot: super::equipment::Slot, stack: Stack) -> Option<Stack> {
        let m = &mut self.mobs[index];
        let chance = m.equipment.drop_chance(slot);
        let old = m.equipment.get(slot).copied();
        m.equipment.set(slot, Some(stack));
        m.equipment.set_guaranteed_drop(slot);
        m.persistent = true;
        old.filter(|_| (self.rng.next_f32() - super::mob_combat::REPLACE_DROP_OFFSET).max(0.0) < chance)
    }
}

/// `#ignored_by_piglin_babies`: leather.
fn ignored_by_babies(item: Item) -> bool {
    crate::datapack::game_tags::item_or(crate::datapack::game_tags::ItemTag::IgnoredByPiglinBabies, item, || {
        item == Item::LEATHER
    })
}

/// Java's `wantsToPickup` for a piglin.
fn wants(n: &NetherMob, baby: bool, item: Item) -> bool {
    if baby && ignored_by_babies(item) {
        return false;
    }
    if n.admire_disabled > 0.0 && n.foe.is_some() {
        return false;
    }
    if is_barter_currency(item) || is_loved(item) {
        return n.offhand.is_none();
    }
    if item == Item::GOLD_NUGGET {
        return n.pocket.len() < POCKET_SLOTS;
    }
    is_food(item) && n.ate <= 0.0
}

/// One look around for the piglin or brute `m`: picks its goal. Returns the
/// adult hoglin it started hunting, if it did.
fn sense<W: MobWorld + ?Sized>(
    m: &mut Mob,
    view: &[Seen],
    items: &[ItemEntity],
    world: &W,
    ctx: &Ctx,
    rng: &mut Rng,
    allow_pickup: bool,
) -> Option<u32> {
    let (pos, baby, kind, uid, team) = (m.pos, m.baby, m.kind, m.uid, m.team);
    let brute = kind == MobKind::PiglinBrute;
    let eye = m.look_eye();
    let n = m.nether.as_mut()?;
    let locate = |foe: Foe| locate(foe, view, ctx);
    // `setAngerTargetToNearestTargetablePlayerIfFound`, which also sets
    // `UNIVERSAL_ANGER` (only `universal_anger` asks for it).
    if std::mem::take(&mut n.universal_pick)
        && !baby
        && let Some(t) = visible_player(ctx, world, pos, eye, team)
    {
        n.anger(Foe::Player(t.id));
        n.universal = UNIVERSAL_ANGER_TIME;
    }
    // Grudges end when the foe is gone or far away.
    if let Some(foe) = n.foe
        && locate(foe).is_none_or(|p| p.distance_squared(pos) > 32.0 * 32.0)
    {
        n.foe = None;
    }
    if n.offhand.is_some() {
        n.goal = Goal::None;
        return None;
    }
    // Gold first: a piglin sees gold even mid-fight unless a player's hit
    // put it off gold for a while. Brutes don't care for gold.
    // R12b: `wantsToPickup` with its last branch (`canReplaceCurrentItem`).
    let foe_free = n.foe.is_none();
    let fetch = items
        .iter()
        .filter(|_| !brute && allow_pickup)
        .filter(|it| {
            let d = it.pos - pos;
            d.x * d.x + d.z * d.z <= ITEM_RANGE * ITEM_RANGE && d.y.abs() <= 4.0 && piglin_wants(m, &it.stack)
        })
        .filter(|it| foe_free || is_barter_currency(it.stack.item) || is_loved(it.stack.item))
        .min_by(|a, b| a.pos.distance_squared(pos).total_cmp(&b.pos.distance_squared(pos)))
        .map(|it| it.pos);
    let n = m.nether.as_mut()?;
    if let Some(at) = fetch {
        n.goal = Goal::Fetch(at);
        return None;
    }
    let distance = |s: &&Seen| s.pos.distance_squared(pos);
    let nearest = |kind: fn(MobKind) -> bool| {
        view.iter()
            .filter(|s| s.uid != uid && kind(s.kind) && s.visible(world, pos, eye))
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
    };
    let zombified = if brute { None } else { nearest(is_zombified) };
    if n.flee_left > 0.0
        && let Some(foe) = n.flee_from
    {
        // PiglinAi.wantsToStopFleeing reads the same visible memories
        // that started the retreat, including the identities of undead.
        let stop = match foe {
            Foe::Mob(id) => view.iter().find(|s| s.uid == id).is_none_or(|s| {
                is_zombified(s.kind) && zombified.is_none_or(|z| z.uid != id)
                    || s.kind == MobKind::Hoglin && !n.group.outnumbered()
            }),
            Foe::Player(_) => false,
        };
        if !stop && let Some(at) = locate(foe) {
            n.goal = Goal::Flee(Flee::Threat(foe, at));
            return None;
        }
        n.flee_left = 0.0;
        n.flee_from = None;
    }
    let nemesis = nearest(|kind| matches!(kind, MobKind::WitherSkeleton | MobKind::Wither));
    let avoid = zombified.filter(|s| s.pos.distance_squared(pos) < AVOID_ZOMBIFIED.powi(2)).or(if baby {
        nemesis
    } else {
        None
    });
    if let Some(s) = avoid {
        let foe = Foe::Mob(s.uid);
        n.flee_from = Some(foe);
        n.flee_left = (100 + rng.next_int(41)) as f32 / 20.0;
        n.goal = Goal::Flee(Flee::Threat(foe, s.pos));
        return None;
    }
    // v1.12 Track 5: `findNearestValidAttackTarget` passes over an
    // `ANGRY_AT` the piglin `isAlliedTo` (`isEntityAttackableIgnoringLineOfSight`).
    if let Some(foe) = n.foe
        && !baby
        && !foe_allied(team, foe, view, ctx)
        && let Some(at) = locate(foe)
    {
        n.goal = Goal::Attack { foe, pos: at };
        return None;
    }
    if !baby {
        // `findNearestValidAttackTarget`: with `UNIVERSAL_ANGER`, a piglin
        // goes for the nearest visible player, gold or not (brutes don't).
        if !brute
            && n.universal > 0.0
            && let Some(t) = visible_player(ctx, world, pos, eye, team)
        {
            n.goal = Goal::Attack { foe: Foe::Player(t.id), pos: t.pos };
            return None;
        }
        // Regular piglins put a visible nemesis before an unarmoured
        // player. Brutes check players first.
        if !brute && let Some(s) = nemesis {
            n.goal = Goal::Attack { foe: Foe::Mob(s.uid), pos: s.pos };
            return None;
        }
        // Players in sight: for piglins, only those without gold armor
        // (v1.12 Track 5: and, through `isEntityAttackable`, not on its
        // team).
        let player = ctx
            .players
            .iter()
            .filter(|t| {
                attackable_player(t)
                    && !player_allied(team, t)
                    && (brute || !t.gold_armor)
                    && t.pos.distance_squared(pos)
                        <= t.detection_range_for(
                            ANGER_RANGE,
                            if brute { MobKind::PiglinBrute } else { MobKind::Piglin },
                        )
                        .powi(2)
                    && super::mob::line_of_sight(world, eye, t.eye())
            })
            .min_by(|a, b| a.pos.distance_squared(pos).total_cmp(&b.pos.distance_squared(pos)));
        if let Some(t) = player {
            n.goal = Goal::Attack { foe: Foe::Player(t.id), pos: t.pos };
            return None;
        }
        if let Some(s) = nemesis {
            n.goal = Goal::Attack { foe: Foe::Mob(s.uid), pos: s.pos };
            return None;
        }
        // Java's `StartHuntingHoglin`: adults hunt adult hoglins now and then.
        if !brute
            && !n.cannot_hunt
            && n.hunt_cooldown <= 0.0
            && let Some(s) = view
                .iter()
                .filter(|s| s.kind == MobKind::Hoglin && !s.baby && s.huntable && s.visible(world, pos, eye))
                .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        {
            n.anger(Foe::Mob(s.uid));
            n.hunt_cooldown = rng.range(30.0, 120.0);
            n.goal = Goal::Attack { foe: Foe::Mob(s.uid), pos: s.pos };
            return Some(s.uid);
        }
    }
    if let Some(r) = n.repellent.filter(|r| r.distance_squared(pos) < 8.0 * 8.0) {
        n.goal = Goal::Flee(Flee::Repellent(r));
        return None;
    }
    // The celebrate activity: walk to where the foe fell (2 blocks of slack, 4 while dancing).
    if n.celebrate_left > 0.0 && !brute {
        let slack = if n.dancing { 4.0 } else { 2.0 };
        n.goal =
            if n.celebrate_at.distance_squared(pos) > slack * slack { Goal::Walk(n.celebrate_at) } else { Goal::None };
        return None;
    }
    // v1.0 gap Track 2f: a brute strolls back to and around its `HOME` in
    // its idle `RunOne` (`StrollToPoi`, `StrollAroundPoi`) instead.
    n.goal = match n.home {
        Some(home) if !brute && home.distance_squared(pos) > HOME_RANGE * HOME_RANGE => Goal::Walk(home),
        _ => Goal::None,
    };
    None
}

/// v1.12 Track 5: `Entity.isAlliedTo` between a mob on `team` and player `t`.
fn player_allied(team: Option<u16>, t: &super::Target) -> bool {
    team.is_some() && t.team.map(|(i, _)| i) == team
}

/// v1.12 Track 5: `Entity.isAlliedTo` between a mob on `team` and `foe`.
fn foe_allied(team: Option<u16>, foe: Foe, view: &[Seen], ctx: &Ctx) -> bool {
    team.is_some()
        && match foe {
            Foe::Player(id) => ctx.players.iter().any(|t| t.id == id && player_allied(team, t)),
            Foe::Mob(u) => view.iter().any(|s| s.uid == u && s.team == team),
        }
}

/// Where a foe is now: a targetable player, or a living mob in `view`.
fn locate(foe: Foe, view: &[Seen], ctx: &Ctx) -> Option<DVec3> {
    locate_view(foe, view, ctx).map(|(at, _)| at)
}

fn attackable_player(t: &super::Target) -> bool {
    t.targetable && t.alive && !t.spectator && !t.invulnerable
}

fn locate_view(foe: Foe, view: &[Seen], ctx: &Ctx) -> Option<(DVec3, f64)> {
    match foe {
        Foe::Player(id) => {
            ctx.players.iter().find(|t| t.id == id && attackable_player(t)).map(|t| (t.pos, t.eye_height()))
        }
        Foe::Mob(u) => view.iter().find(|s| s.uid == u).map(|s| (s.pos, s.eye)),
    }
}

/// The nearest targetable player within 16 blocks that `eye` can see
/// (`NEAREST_VISIBLE_ATTACKABLE_PLAYER`; v1.12 Track 5: `isEntityAttackable`
/// leaves out a player on the mob's `team`).
fn visible_player<'a, W: MobWorld + ?Sized>(
    ctx: &'a Ctx,
    world: &W,
    pos: DVec3,
    eye: DVec3,
    team: Option<u16>,
) -> Option<&'a super::Target> {
    ctx.players
        .iter()
        .filter(|t| {
            attackable_player(t)
                && !player_allied(team, t)
                && t.pos.distance_squared(pos) <= t.detection_range(ANGER_RANGE).powi(2)
                && super::mob::line_of_sight(world, eye, t.eye())
        })
        .min_by(|a, b| a.pos.distance_squared(pos).total_cmp(&b.pos.distance_squared(pos)))
}

/// A hoglin's active retreat and its slower idle avoidance of adult
/// piglins are separate behaviours.
fn sense_hoglin<W: MobWorld + ?Sized>(m: &mut Mob, view: &[Seen], world: &W, ctx: &Ctx) {
    let (pos, baby, uid, team) = (m.pos, m.baby, m.uid, m.team);
    let eye = m.look_eye();
    let Some(n) = m.nether.as_mut() else { return };
    if let Some(foe) = n.foe
        && locate(foe, view, ctx).is_none_or(|p| p.distance_squared(pos) > 32.0 * 32.0)
    {
        n.foe = None;
    }
    if let Some(r) = n.repellent {
        // BecomePassiveIfMemoryPresent requires PACIFIED to be absent.
        if n.pacified <= 0.0 {
            n.pacified = PACIFY_TIME;
            n.foe = None;
        }
        n.goal = Goal::Flee(Flee::Repellent(r));
        return;
    }
    if n.flee_left > 0.0 {
        if (baby || n.group.outnumbered())
            && let Some(foe) = n.flee_from
            && let Some(at) = locate(foe, view, ctx)
        {
            n.goal = Goal::Flee(Flee::Threat(foe, at));
            return;
        }
        n.flee_left = 0.0;
        n.flee_from = None;
    }
    if n.pacified <= 0.0 {
        if let Some(foe) = n.foe
            && !foe_allied(team, foe, view, ctx)
            && let Some(at) = locate(foe, view, ctx)
        {
            n.goal = Goal::Attack { foe, pos: at };
            return;
        }
        if let Some(t) = visible_player(ctx, world, pos, eye, team) {
            n.goal = Goal::Attack { foe: Foe::Player(t.id), pos: t.pos };
            return;
        }
    }
    n.goal = Goal::None;
    if !baby
        && let Some(s) = view
            .iter()
            .filter(|s| {
                s.kind == MobKind::Piglin
                    && !s.baby
                    && s.pos.distance_squared(pos) < 8.0 * 8.0
                    && s.visible(world, pos, eye)
            })
            .min_by(|a, b| a.pos.distance_squared(pos).total_cmp(&b.pos.distance_squared(pos)))
    {
        n.goal = Goal::Flee(Flee::AdultPiglin(s.uid, s.pos));
    }
    if baby
        && let Some(adult) = view
            .iter()
            .filter(|s| s.kind == MobKind::Hoglin && !s.baby && s.uid != uid && s.visible(world, pos, eye))
            .min_by(|a, b| a.pos.distance_squared(pos).total_cmp(&b.pos.distance_squared(pos)))
        && (FOLLOW_ADULT * FOLLOW_ADULT..=ANGER_RANGE * ANGER_RANGE).contains(&adult.pos.distance_squared(pos))
    {
        n.goal = Goal::Walk(adult.pos);
    }
}

/// Feet position on a lava sea's surface in column (x, z): Java's strider
/// rule wants open air right above the lava.
#[cfg(test)]
pub(super) fn lava_spot<W: MobWorld + ?Sized>(world: &W, x: i32, z: i32) -> Option<DVec3> {
    let sea = crate::world::nether::LAVA_SEA;
    let y = (sea - 8..=sea + 8).rev().find(|&y| {
        world.block(IVec3::new(x, y, z)).is_some_and(|b| b.is_lava())
            && world.block(IVec3::new(x, y + 1, z)) == Some(Block::AIR)
    })?;
    let pos = DVec3::new(x as f64 + 0.5, y as f64 + super::mob::STABLE_LAVA_HEIGHT, z as f64 + 0.5);
    (!crate::physics::overlaps_solid(world, pos, MobKind::Strider.shape())).then_some(pos)
}

/// One look around for the zoglin `m`: anything alive within the 16-block
/// follow range (in all three axes, as the nearest-entities sensor boxes it)
/// but creepers and other zoglins is a target (Java's `Zoglin.isTargetable`).
fn sense_zoglin<W: MobWorld + ?Sized>(m: &mut Mob, view: &[Seen], world: &W, ctx: &Ctx) {
    let (pos, uid, team) = (m.pos, m.uid, m.team);
    let eye = m.look_eye();
    let Some(n) = m.nether.as_mut() else { return };
    if let Some(foe) = n.foe
        && !foe_allied(team, foe, view, ctx)
        && let Some(at) = locate(foe, view, ctx).filter(|p| p.distance_squared(pos) <= 32.0 * 32.0)
    {
        n.goal = Goal::Attack { foe, pos: at };
        return;
    }
    n.foe = None;
    let mob = view
        .iter()
        .filter(|s| {
            s.uid != uid
                && !matches!(s.kind, MobKind::Zoglin | MobKind::Creeper | MobKind::Ghast)
                // v1.12 Track 5: `Sensor.isEntityAttackable`'s `isAlliedTo`.
                && !(team.is_some() && s.team == team)
                && s.visible(world, pos, eye)
        })
        .min_by(|a, b| a.pos.distance_squared(pos).total_cmp(&b.pos.distance_squared(pos)))
        .map(|s| (Foe::Mob(s.uid), s.pos));
    let player = visible_player(ctx, world, pos, eye, team).map(|t| (Foe::Player(t.id), t.pos));
    let target = [mob, player]
        .into_iter()
        .flatten()
        .min_by(|a, b| a.1.distance_squared(pos).total_cmp(&b.1.distance_squared(pos)));
    n.goal = target.map_or(Goal::None, |(foe, pos)| Goal::Attack { foe, pos });
}

pub(crate) fn save_mob(m: &Mob) -> Value {
    let n = m.nether.as_deref();
    let mut v = json!({
        "persistence_required": m.persistent,
        "uid": m.uid,
        "riding": m.riding,
        "mount": m.mount.as_ref().map(|s|s.save()),
        "variant": m.aquatic.as_ref().map(|a| a.variant),
        "color": m.wool_color as u8,
        "kind": m.kind.name(),
        "pos": m.pos.to_array(),
        "yaw": m.yaw,
        "health": m.health,
        "effects": m.effects.serialize(),
        "baby": m.baby,
        "grow": m.grow,
        "age": m.age,
        "egg_timer": m.egg_timer,
        "sheared": m.sheared,
        "animal": m.animal.as_deref().map(super::animals::save),
        "identity": super::leash::save(m),
        // R12b: the weapon itself is the equipment's main hand (saved with
        // the equipment below, only when held); its type stays here for
        // the records older games read.
        "weapon": if n.is_some() { m.nether_weapon().name() } else { "none" },
        "held": m.held.map(Weapon::name),
        "offhand": n.and_then(|n| n.offhand).map(|s| crate::inventory::stack_to_string(Some(s))),
        "admire": n.map_or(0.0, |n| n.admire_left),
        "pocket": n.map_or(String::new(), |n| {
            n.pocket.iter().map(|s| crate::inventory::stack_to_string(Some(*s))).collect::<Vec<_>>().join(",")
        }),
        "zombify": n.map_or(0.0, |n| n.zombify),
        "immune": n.is_some_and(|n| n.immune),
        "cannot_hunt": n.is_some_and(|n| n.cannot_hunt),
        "home": n.and_then(|n| n.home).map(|h| h.to_array()),
        "celebrate": n.filter(|n| n.celebrate_left > 0.0).map(|n| json!([n.celebrate_left, n.celebrate_at.to_array(), n.dancing])),
    });
    // Java writes `AgeLocked` with the age; older saves have neither.
    if m.age_locked {
        v["age_locked"] = true.into();
    }
    if m.exhibit {
        v["exhibit"] = true.into();
    }
    // v1.0 gap Track 3b: `ForcedAge`, written only once a feeding forced it.
    if m.forced_age != 0 {
        v["forced_age"] = m.forced_age.into();
    }
    // v1.0 second gap round R3: `Entity.saveWithoutId`'s `Motion`, in
    // blocks a tick, so a mob knocked back and saved mid-flight reloads
    // still flying; written only while it moves.
    if m.vel != DVec3::ZERO && m.vel.is_finite() {
        v["motion"] = json!((m.vel / crate::knockback::TICK_RATE).to_array());
    }
    // v1.2 Track 3: `OnGround`, which a walker's first tick reads for its
    // friction and speed (`travelInAir`); written only while airborne, so
    // a record without it (every older one) loads standing.
    if !m.on_ground {
        v["on_ground"] = false.into();
    }

    // Optional additions preserve legacy records byte-for-byte when absent.
    // v0.15 Track D: a chicken's, cow's or pig's variant by registry name.
    if super::animals::has_farm_variant(m.kind) && m.farm_variant() != Default::default() {
        v["farm_variant"] = json!(m.farm_variant().name());
    }
    if m.water_conversion != super::lightning::WaterConversion::default() {
        v["water_conversion"] = m.water_conversion.save();
    }
    if m.lightning_charged {
        v["lightning_charged"] = json!(true);
    }
    // v1.14 Track 5: `Creeper.addAdditionalSaveData`'s `ignited`.
    if m.ignited {
        v["ignited"] = json!(true);
    }
    // v1.9 Track 3: Java's `TicksFrozen`, kept only while frozen.
    if m.ticks_frozen > 0 {
        v["ticks_frozen"] = json!(m.ticks_frozen);
    }
    if m.attributes() != super::zombie::Attrs::default() {
        v["attributes"] = m.attrs.save();
    }
    if m.undead_mount != super::undead_mounts::State::default() {
        v["undead_mount"] = m.undead_mount.save();
    }
    // v0.14: `equipment` and `drop_chances` replace `armor`, `armor_materials`,
    // `armor_glint`, `skeleton_bow`, `main_hand` and `keeps_equipment`.
    m.equipment.save_into(&mut v, m.kind.is_bow_skeleton());
    if let Some(s) = m.bee {
        v["bee"] = s.save();
    }
    // `NeutralMob`'s `anger_end_time` and `angry_at` for the kinds whose
    // anger lives on the mob; bees and polar bears keep theirs in their state.
    let timer = matches!(m.kind, MobKind::Wolf | MobKind::Enderman | MobKind::ZombifiedPiglin);
    if m.neutral_universal || timer && (m.provoked > 0.0 || m.angry_player.is_some()) {
        v["neutral_anger"] = json!({
            "left": if timer { m.provoked } else { 0.0 },
            "player": if timer { m.angry_player.map(|p| p.0) } else { None },
            "all_players": m.neutral_universal,
        });
        // R11: a wolf's `angry_at` may be a mob (its uid), written only then;
        // R12d: an enderman's too.
        if let Some(uid) = m.wolf_angry_mob().or(m.enderman_angry_mob().filter(|_| m.kind == MobKind::Enderman)) {
            v["neutral_anger"]["mob"] = json!(uid);
        }
    }
    // v1.0 second gap round R12d: `Enderman.addAdditionalSaveData`'s
    // `carriedBlockState` (the block's state id, append-only), written only
    // while it carries one.
    if let Some(b) = m.carried_block.filter(|_| m.kind == MobKind::Enderman) {
        // v1.13 Track 1: a mod's block by name.
        v["carried_block"] = match crate::mods::content::owns_state(b.0) {
            true => json!(crate::mods::content::saved::block_text(b)),
            false => json!(b.0),
        };
    }
    if let Some(p) = &m.phantom {
        v["phantom"] = p.save();
    }
    if let Some(f) = &m.freezing {
        v["freezing"] = f.save();
    }
    if let Some(stack) = m.wolf_armor.as_ref().and_then(|s| s.armor) {
        v["wolf_armor"] = json!(crate::inventory::stack_to_string(Some(stack)));
    }
    if let Some(s) = &m.sniffer {
        v["sniffer"] = s.save();
    }
    if let Some(s) = &m.breeze {
        v["breeze"] = s.save();
    }
    if let Some(s) = &m.creaking {
        v["creaking"] = s.save();
    }
    if let Some(s) = &m.allay {
        v["allay"] = s.save();
    }
    if let Some(s) = &m.warden {
        v["warden"] = s.save();
    }
    if let Some(s) = &m.endermite {
        s.save_into(&mut v);
    }
    if let Some(s) = &m.shulker {
        v["shulker"] = s.save();
    }
    // v1.1 Track 3: `AbstractCubeMob` saves `Size` (one less than the
    // size); slimes and magma cubes used to reload at size 1.
    if matches!(m.kind, MobKind::Slime | MobKind::MagmaCube) {
        v["size"] = (m.size - 1).into();
    }
    if let Some(s) = &m.sulfur_cube {
        s.save_into(&mut v);
        // `AbstractCubeMob` saves `Size` (one less than the size).
        v["sulfur_cube"]["size"] = (m.size - 1).into();
    }
    if let Some(s) = &m.illager {
        v["illager"] = s.save();
    }
    if m.can_pick_up_loot || m.kind == MobKind::PiglinBrute {
        v["can_pick_up_loot"] = m.can_pick_up_loot.into();
    }
    if let Some(s) = &m.happy_ghast {
        v["happy_ghast"] = s.save();
    }
    // v0.16 Track C: `WitherBoss.addAdditionalSaveData` (`Invul`).
    if let Some(s) = &m.wither {
        v["wither"] = s.save();
    }
    if let Some(s) = &m.nautilus {
        v["nautilus"] = s.save();
    }
    if let Some(s) = &m.copper_golem {
        v["copper_golem"] = s.save();
    }
    if let Some(s) = &m.ocelot {
        v["ocelot"] = json!({"trusting":s.trusting});
    }
    // v1.0 gap Track 2e: `Fox`'s `Sleeping`, `Sitting` and `Crouching`, only when set.
    if let Some(s) = &m.fox {
        s.save_into(&mut v, m.animal.as_ref().is_some_and(|a| a.sleeping));
    }
    if let Some(s) = &m.armadillo {
        v["armadillo"] = s.save();
    }
    if let Some(s) = &m.panda {
        v["panda"] = s.save();
    }
    if let Some(s) = &m.polar_bear {
        v["polar_bear"] = s.save();
    }
    if let Some(s) = &m.frog {
        v["frog"] = s.save();
    }
    if let Some(s) = &m.bat {
        v["bat_resting"] = json!(s.resting);
    }
    if let Some(s) = &m.mooshroom {
        v["mooshroom"] = s.save();
    }
    // Written only when set, so other mobs save as before: `Mob.homePosition`
    // and `homeRadius`, and the dolphin's `GotFish` and main hand.
    if let Some((p, r)) = m.restrict {
        v["restrict"] = json!([p.x, p.y, p.z, r]);
    }
    if let Some(d) = m.dolphin() {
        if d.got_fish {
            v["got_fish"] = json!(true);
        }
        if let Some(s) = d.hand {
            v["hand"] = json!(crate::inventory::stack_to_string(Some(s)));
        }
    }
    // v1.0 gap Track 1: Java's `fall_distance`, written only mid-fall.
    let fall = m.saved_fall_distance();
    if fall > 0.0 {
        v["fall_distance"] = json!(fall);
    }
    // R9: Java's `PortalCooldown`, written only while it runs.
    if m.portal_cooldown > 0 {
        v["portal_cooldown"] = json!(m.portal_cooldown);
    }
    // R16b: `Pufferfish`'s `PuffState`, written only while puffed.
    if m.kind == MobKind::Pufferfish
        && let Some(a) = m.aquatic.as_ref().filter(|a| a.puff > 0)
    {
        v["puff_state"] = json!(a.puff);
    }
    super::aquatic::variant::save(m, &mut v);
    v
}

pub(crate) fn load_mob(v: &Value) -> Option<Mob> {
    let kind = MobKind::from_name(v["kind"].as_str()?)?;
    let p = v["pos"].as_array()?;
    let pos = DVec3::new(p.first()?.as_f64()?, p.get(1)?.as_f64()?, p.get(2)?.as_f64()?);
    if !pos.is_finite() {
        return None;
    }
    let mut m = Mob::new(kind, pos, v["yaw"].as_f64().unwrap_or(0.0) as f32);
    // v1.0 second gap round R3: `Motion`, blocks a tick (absent: at rest).
    if let Some(motion) = v["motion"]
        .as_array()
        .and_then(|a| Some(DVec3::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?)))
        && motion.is_finite()
    {
        // `Entity.load`: a component over 10 blocks a tick loads as 0 (v1.2
        // integration, review S7: the swept collision scan stays bounded).
        let motion = DVec3::from_array(motion.to_array().map(|v| if v.abs() > 10.0 { 0.0 } else { v }));
        m.vel = motion * crate::knockback::TICK_RATE;
    }
    // v1.2 Track 3: `OnGround` (absent: standing).
    m.on_ground = v["on_ground"].as_bool().unwrap_or(true);
    super::leash::load(&mut m, &v["identity"]);
    // A name tag sets persistence, a CustomName in command data needn't.
    m.persistent = v["persistence_required"].as_bool().unwrap_or(true);
    m.uid =
        v["uid"].as_u64().and_then(|u| u32::try_from(u).ok()).filter(|u| *u < super::mounts::MOB_VEHICLE).unwrap_or(0);
    m.riding = v["riding"].as_u64().and_then(|u| u32::try_from(u).ok());
    if kind == MobKind::Bee {
        m.bee = Some(super::bee::State::load(&v["bee"]));
    }
    if v["mount"].is_object() && super::mounts::rideable(kind) {
        m.mount = Some(Box::new(super::mounts::State::load(kind, &v["mount"])?));
    }
    if let Some(a) = &mut m.aquatic {
        a.variant = v["variant"].as_u64().unwrap_or(0).min(255) as u8;
        // R16b: `readAdditionalSaveData`: `min(PuffState, 2)`.
        if kind == MobKind::Pufferfish {
            a.puff = v["puff_state"].as_u64().unwrap_or(0).min(2) as u8;
        }
        super::aquatic::variant::load(kind, a, v);
    }
    m.undead_mount = super::undead_mounts::State::load(&v["undead_mount"]);
    m.lightning_charged = v["lightning_charged"] == true;
    m.ignited = kind == MobKind::Creeper && v["ignited"] == true;
    m.ticks_frozen = v["ticks_frozen"].as_u64().map_or(0, |t| t.min(140) as u16);
    m.water_conversion = super::lightning::WaterConversion::load(&v["water_conversion"]);
    // Before health, which the leader's max health bounds.
    m.attrs = super::zombie::Attrs::load(&v["attributes"]);
    m.baby = v["baby"].as_bool().unwrap_or(false);
    m.age_locked = v["age_locked"] == true;
    m.exhibit = v["exhibit"] == true;
    let (youngest, oldest) = match kind {
        // A map maker's bucket can carry the full signed Age.
        MobKind::Axolotl | MobKind::SulfurCube => (i64::from(i32::MIN), i64::from(i32::MAX)),
        // Snifflets take twice as long as other babies to grow up.
        MobKind::Sniffer => (-48000, 6000),
        // A forced dolphin comes of age at up to 24000 (v1.0 gap Track 3b).
        MobKind::Dolphin => (-24000, 24000),
        _ => (-24000, 6000),
    };
    m.age = v["age"].as_i64().unwrap_or(if m.baby && kind.is_breedable() { -24000 } else { 0 }).clamp(youngest, oldest)
        as i32;
    m.forced_age = v["forced_age"].as_i64().unwrap_or(0).clamp(0, 24000) as i32;
    if matches!(kind, MobKind::Frog | MobKind::Tadpole) {
        m.baby = false;
        m.age = m.age.max(0);
    }
    if kind == MobKind::Chicken {
        m.egg_timer =
            v["egg_timer"].as_f64().filter(|t| t.is_finite() && *t >= 0.0).unwrap_or(m.egg_timer as f64).min(600.0)
                as f32;
    }
    if let Some(p) = &mut m.phantom {
        p.load(&v["phantom"]);
    }
    let anger = &v["neutral_anger"];
    if anger.is_object() && super::neutral::is_neutral(kind) && kind != MobKind::PolarBear {
        if matches!(kind, MobKind::Wolf | MobKind::Enderman | MobKind::ZombifiedPiglin) {
            m.provoked = anger["left"].as_f64().filter(|t| t.is_finite()).unwrap_or(0.0).clamp(0.0, 60.0) as f32;
            m.angry_player = anger["player"].as_u64().and_then(|p| u32::try_from(p).ok()).map(PlayerId);
        }
        // R11: `readPersistentAngerSaveData` also makes the anger target the
        // wolf's target.
        if kind == MobKind::Wolf {
            let mob = anger["mob"].as_u64().and_then(|u| u32::try_from(u).ok());
            m.set_wolf_angry_mob(mob);
            let target = m.angry_player.map(super::mob::goals::Foe::Player).or(mob.map(super::mob::goals::Foe::Mob));
            if target.is_some() {
                m.set_wolf_target(target);
            }
        }
        m.neutral_universal = anger["all_players"] == true;
        // R12d: an enderman's mob anger target, and `readPersistentAngerSaveData`'s
        // `setTarget` to the persistent target.
        if kind == MobKind::Enderman {
            let mob = anger["mob"].as_u64().and_then(|u| u32::try_from(u).ok());
            m.set_enderman_angry_mob(mob);
            let target = m.angry_player.map(super::mob::goals::Foe::Player).or(mob.map(super::mob::goals::Foe::Mob));
            if target.is_some() {
                m.set_hostile_target(target);
            }
        }
    }
    // R12d: the carried block, kept only when it is one an enderman can
    // carry (a state id from another build that isn't is dropped).
    if kind == MobKind::Enderman {
        m.carried_block = v["carried_block"]
            .as_u64()
            .and_then(|id| u16::try_from(id).ok())
            .and_then(|id| super::mob::hostile::holdable_blocks().iter().copied().find(|b| b.0 == id))
            .or_else(|| {
                let b = crate::mods::content::saved::block_from_text(v["carried_block"].as_str()?)?;
                crate::mods::content::owns_state(b.0).then_some(b)
            });
    }
    m.sheared = v["sheared"].as_bool().unwrap_or(false);
    // v1.9 Track 4: every kind with a freezing tracker (26.4's zombies too).
    if super::frostbite::freezing_conversion(kind).is_some() && v["freezing"].is_object() {
        m.freezing = Some(super::hostiles::Freezing::load(&v["freezing"]));
    }
    if let Some(s) = &mut m.wolf_armor {
        s.load(v["wolf_armor"].as_str());
    }
    if let Some(s) = &mut m.sniffer {
        s.load(&v["sniffer"]);
    }
    if let Some(s) = &mut m.breeze {
        **s = super::breeze::State::load(&v["breeze"]);
    }
    if let Some(s) = &mut m.creaking {
        s.load(&v["creaking"]);
    }
    if let Some(s) = &mut m.allay {
        **s = super::allay::State::load(&v["allay"]);
    }
    if let Some(s) = &mut m.warden {
        **s = super::warden::State::load(&v["warden"]);
    }
    if let Some(s) = &mut m.endermite {
        s.load(v);
    }
    if let Some(s) = &mut m.shulker {
        **s = super::shulker::State::load(&v["shulker"]);
    }
    if let Some(s) = &mut m.sulfur_cube {
        s.load(v);
        let size = v["sulfur_cube"]["size"].as_u64().map_or(super::sulfur_cube::ADULT_SIZE, |n| n.min(1) as u8 + 1);
        let (baby, age) = (m.baby, m.age);
        m.set_sulfur_size(size);
        if baby {
            m.baby = true;
            m.age = age.min(-1);
        }
    }
    // v0.15 Track E: a raid witch keeps its raider state.
    if kind == MobKind::Witch && v["illager"].is_object() {
        m.illager = Some(Box::default());
    }
    if let Some(s) = &mut m.illager {
        s.load(&v["illager"]);
    }
    // `Pillager.readAdditionalSaveData` turns `CanPickUpLoot` on.
    // R12b: `AbstractPiglin` reads `CanPickUpLoot` with a default of true.
    m.can_pick_up_loot = v["can_pick_up_loot"] == true
        || kind == MobKind::Pillager
        || kind == MobKind::PiglinBrute && v["can_pick_up_loot"] != false;
    if let Some(s) = &mut m.happy_ghast {
        **s = super::happy_ghast::State::load(&v["happy_ghast"]);
    }
    if let Some(s) = &mut m.wither {
        **s = super::wither::State::load(&v["wither"]);
    }
    if let Some(s) = &mut m.nautilus {
        **s = super::nautilus::State::load(&v["nautilus"]);
    }
    if let Some(s) = &mut m.copper_golem {
        s.load(&v["copper_golem"]);
    }
    if let Some(s) = &mut m.ocelot {
        s.trusting = v["ocelot"]["trusting"].as_bool().unwrap_or(false);
    }
    if let Some(s) = &mut m.fox
        && s.load(v)
        && let Some(a) = &mut m.animal
    {
        a.sleeping = true;
    }
    if let Some(s) = &mut m.armadillo {
        s.load(&v["armadillo"]);
    }
    if let Some(s) = &mut m.panda {
        s.load(&v["panda"]);
    }
    if let Some(s) = &mut m.polar_bear {
        s.load(&v["polar_bear"]);
    }
    if let Some(s) = &mut m.frog {
        s.load(&v["frog"]);
    }
    if let Some(s) = &mut m.bat {
        s.resting = v["bat_resting"].as_bool().unwrap_or(true);
    }
    if let Some(s) = m.mooshroom.as_mut() {
        s.load(&v["mooshroom"]);
    }
    if let Some(a) = m.animal.as_mut() {
        super::animals::load(a, &v["animal"]);
        // R16b: the variant by kind (a wolf's `big` isn't a pig's).
        a.sound_variant =
            v["animal"]["sound_variant"].as_str().and_then(|n| super::animals::FarmVoice::for_kind(kind, n));
        if kind == MobKind::Cat {
            a.variant = v["animal"]["variant"].as_u64().unwrap_or(0).min(10) as u8;
        }
    }
    if super::animals::has_farm_variant(kind) {
        // Older saves (and temperate animals) have no name: temperate.
        let variant = v["farm_variant"]
            .as_str()
            .and_then(crate::content::farm_variant::FarmVariant::from_name)
            .unwrap_or_default();
        m.set_farm_variant(variant);
    }
    m.effects = crate::simulation::effects::Effects::deserialize(v["effects"].as_str().unwrap_or(""));
    m.grow = v["grow"].as_f64().filter(|g| g.is_finite() && *g >= 0.0).unwrap_or(0.0) as f32;
    m.wool_color = crate::color::DyeColor::ALL.get(v["color"].as_u64().unwrap_or(0).min(15) as usize).copied().unwrap();
    // v1.1 Track 3: `readAdditionalSaveData`'s `setSize(Size + 1, false)`;
    // records from before v1.1 have none (size 1, as they loaded then).
    if matches!(kind, MobKind::Slime | MobKind::MagmaCube)
        && let Some(size) = v["size"].as_u64()
    {
        m.set_size(size.min(126) as u8 + 1);
    }
    if let Some(h) = v["health"].as_f64().filter(|h| *h > 0.0) {
        // v1.7 Track 6 review: a mount's maximum with `/attribute`'s base and
        // modifiers, which the identity record loaded above.
        m.health = (h as f32).min(m.max_health());
    }
    let fresh = std::mem::take(&mut m.equipment);
    m.equipment = super::equipment::load_mob_equipment(v, fresh, &super::equipment::Legacy::nether(v, kind));
    // A pillager saved before v0.15 shot from an implied crossbow; its record
    // has no `illager` state, and the v0.15 attack needs one in hand.
    if kind == MobKind::Pillager
        && v["illager"].is_null()
        && m.equipment.get(super::equipment::Slot::MainHand).is_none()
    {
        m.equipment.set(super::equipment::Slot::MainHand, Some(crate::inventory::Stack::new(Item::CROSSBOW, 1)));
    }
    m.held = v["held"].as_str().map(Weapon::from_name);
    m.restrict = v["restrict"].as_array().filter(|a| a.len() == 4).and_then(|a| {
        let n = |i: usize| a[i].as_i64().and_then(|n| i32::try_from(n).ok());
        Some((IVec3::new(n(0)?, n(1)?, n(2)?), n(3)?.max(0)))
    });
    if let Some(d) = m.dolphin_mut() {
        d.got_fish = v["got_fish"].as_bool().unwrap_or(false);
        d.hand = v["hand"].as_str().and_then(|s| crate::inventory::stack_from_str(s).flatten());
    }
    // R12b: a record from before the weapon moved into the main hand has
    // only its type: a fresh one at the default drop chance (append-only;
    // a main hand saved with the equipment wins).
    if is_piglin(kind) && m.equipment.main_hand().is_none() {
        m.set_nether_weapon(Weapon::from_name(v["weapon"].as_str().unwrap_or("none")));
    }
    if let Some(n) = m.nether.as_mut() {
        n.offhand = v["offhand"].as_str().and_then(|s| crate::inventory::stack_from_str(s).flatten()).or_else(|| {
            // Earlier v0.5 saves kept only the numeric item id.
            let id = u16::try_from(v["offhand"].as_u64()?).ok()?;
            // v1.13 Track 1: never a mod's, whose items have no saved number.
            let own = !crate::mods::content::owns_item(id) && !crate::mods::content::owns_block_item(Item(id));
            (own && Item(id).is_valid()).then(|| Stack::new(Item(id), 1))
        });
        n.admire_left = v["admire"].as_f64().unwrap_or(0.0) as f32;
        if n.offhand.is_some() && n.admire_left <= 0.0 {
            n.admire_left = ADMIRE_TIME;
        }
        n.pocket = v["pocket"]
            .as_str()
            .unwrap_or("")
            .split(',')
            .filter_map(|s| crate::inventory::stack_from_str(s).flatten())
            .take(POCKET_SLOTS)
            .collect();
        n.zombify = v["zombify"].as_f64().unwrap_or(0.0) as f32;
        n.immune = v["immune"].as_bool().unwrap_or(false);
        n.cannot_hunt = v["cannot_hunt"].as_bool().unwrap_or(false);
        if let Some(c) = v["celebrate"].as_array()
            && let (Some(left), Some(at)) = (c.first().and_then(Value::as_f64), c.get(1).and_then(Value::as_array))
            && at.len() == 3
        {
            let at =
                DVec3::new(at[0].as_f64().unwrap_or(0.0), at[1].as_f64().unwrap_or(0.0), at[2].as_f64().unwrap_or(0.0));
            if at.is_finite() {
                n.celebrate_left = (left as f32).clamp(0.0, CELEBRATION_TIME);
                n.celebrate_at = at;
                n.dancing = n.celebrate_left > 0.0 && c.get(2).and_then(Value::as_bool).unwrap_or(false);
            }
        }
        n.home = v["home"].as_array().and_then(|h| {
            let h = DVec3::new(h.first()?.as_f64()?, h.get(1)?.as_f64()?, h.get(2)?.as_f64()?);
            h.is_finite().then_some(h)
        });
    }
    m.restore_fall_distance(v["fall_distance"].as_f64().unwrap_or(0.0));
    m.portal_cooldown = super::portal_travel::saved_cooldown(&v["portal_cooldown"]);
    m.free_itself_after_loading();
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Target, item::THROWN_PICKUP_DELAY};
    use crate::physics::test_util::Grid;
    use crate::world::terrain::Dimension;

    /// v1.7 Track 6 review follow-up (b): a mount's `/attribute` max health
    /// survives a save, and the health above its rolled maximum with it.
    #[test]
    fn a_mounts_changed_max_health_survives_a_reload() {
        use crate::entity::attributes::by_id;
        let mut e = super::super::Entities::new(1);
        e.spawn(MobKind::Horse, DVec3::new(0.5, 64.0, 0.5));
        let m = &mut e.mobs[0];
        let rolled = m.mount.as_ref().unwrap().max_health;
        assert_eq!(m.max_health(), rolled, "the horse's own maximum is its rolled one");
        m.attributes.get_or_insert_with(Default::default).set_base(by_id("max_health").unwrap(), 60.0);
        m.health = 55.0;
        let back = load_mob(&save_mob(m)).unwrap();
        assert_eq!((back.health, back.max_health()), (55.0, 60.0));
        assert_eq!(back.attribute_holder().default_base(by_id("max_health").unwrap()), Some(f64::from(rolled)));
    }

    fn nether(players: Vec<Target>) -> Ctx {
        Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::NIGHT,
            players,
            daylight: 0.0,
            spawning: false,
            raining: false,
            dimension: Dimension::Nether,
        }
    }

    fn player(at: DVec3) -> Target {
        Target::new(PlayerId::HOST, at, true)
    }

    /// `Entity.load`: a saved motion component over 10 blocks a tick loads
    /// as 0; the others load as saved (v1.2 integration, review S7).
    #[test]
    fn saved_motion_over_ten_blocks_a_tick_loads_as_zero() {
        let mut v = save_mob(&Mob::new(MobKind::Zombie, DVec3::new(0.5, 64.0, 0.5), 0.0));
        v["motion"] = serde_json::json!([1.0e6, 0.5, -10.0]);
        let m = load_mob(&v).unwrap();
        assert_eq!(m.vel / crate::knockback::TICK_RATE, DVec3::new(0.0, 0.5, -10.0));
    }

    #[test]
    fn melee_and_sweep_anger_piglins_at_the_attacker_not_a_closer_player() {
        let mut e = Entities::new(9);
        let hitter = PlayerId(2);
        e.player_spots = vec![(PlayerId::HOST, DVec3::new(0.5, 10.0, 0.5)), (hitter, DVec3::new(2.5, 10.0, 0.5))];
        let target = swordsman(&mut e);
        for x in [1.0, 5.0] {
            let i = swordsman(&mut e);
            e.mobs[i].pos.x = x;
        }
        e.nether_sense(0.0, &Grid::flat(10), &nether(vec![]));
        let sword = Stack::new(Item::tool(crate::item::ToolKind::Sword, Tier::Wood), 1);
        e.melee_for(target, DVec3::Z, Some(sword), 0.0, false, Some(DVec3::new(2.5, 10.0, 0.5)), hitter);
        for m in &e.mobs {
            assert_eq!(m.nether.as_ref().unwrap().foe, Some(Foe::Player(hitter)));
        }
        assert!(e.mobs[1].health < MobKind::Piglin.max_health(), "the sweep also hit a piglin");
        assert_eq!(e.mobs[2].health, MobKind::Piglin.max_health(), "the broadcast reached an unharmed piglin");
    }

    #[test]
    fn player_projectiles_anger_piglins_at_their_owner() {
        let world = Grid::flat(10);
        let hitter = PlayerId(2);
        for potion in [false, true] {
            let mut e = Entities::new(9);
            let target = swordsman(&mut e);
            e.mobs[target].pos.x = 3.5;
            let ally = swordsman(&mut e);
            e.mobs[ally].pos.x = 6.5;
            let mut bystander = player(DVec3::new(3.5, 10.0, 2.5));
            bystander.gold_armor = true;
            let mut attacker = Target::new(hitter, DVec3::new(0.5, 10.0, 0.5), true);
            attacker.gold_armor = true;
            let ctx = nether(vec![bystander, attacker]);
            if potion {
                e.potions.push(crate::entity::potion::ThrownPotion::new(
                    crate::potion::Potion::from_id("harming").unwrap(),
                    Some(hitter),
                    e.mobs[target].pos + DVec3::Y,
                    DVec3::ZERO,
                ));
            } else {
                // Creative/Infinity arrows still have an owner despite being unrecoverable.
                e.shoot_enchanted_for(DVec3::new(0.5, 11.0, 0.5), DVec3::X, 0.5, false, Default::default(), hitter);
            }
            let events = run(&mut e, &world, &ctx, 0.3);
            assert!(events.iter().any(|e| matches!(e, EntityEvent::MobShot { owner: Some(id), .. } if *id == hitter)));
            for m in &e.mobs {
                assert_eq!(m.nether.as_ref().unwrap().foe, Some(Foe::Player(hitter)));
            }
        }
    }

    #[test]
    fn piglin_crossbow_hits_keep_the_piglin_death_message() {
        let world = Grid::flat(10);
        let mut e = Entities::new(9);
        let i = swordsman(&mut e);
        e.mobs[i].set_nether_weapon(Weapon::Crossbow);
        let ctx = nether(vec![player(DVec3::new(6.5, 10.0, 0.5))]);
        let events = run(&mut e, &world, &ctx, 10.0);
        let causes: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                EntityEvent::PlayerHit { cause, .. } => Some(*cause),
                _ => None,
            })
            .collect();
        assert!(!causes.is_empty(), "the crossbow hit the player");
        // v1.0 gap Track 8g: naming the piglin that shot it.
        let piglin = |c: crate::simulation::damage::Cause| crate::simulation::damage::Cause { by: None, ..c };
        assert!(causes.iter().all(|&c| piglin(c) == crate::simulation::damage::Cause::PIGLIN_ARROW), "{causes:?}");
    }

    /// One adult piglin with a golden sword at the origin of a flat floor.
    fn swordsman(e: &mut Entities) -> usize {
        e.mobs.push(Mob::new(MobKind::Piglin, DVec3::new(0.5, 10.0, 0.5), 0.0));
        let i = e.mobs.len() - 1;
        e.mobs[i].set_nether_weapon(Weapon::GoldenSword);
        i
    }

    fn run<W: MobWorld>(e: &mut Entities, world: &W, ctx: &Ctx, secs: f32) -> Vec<EntityEvent> {
        let mut all = Vec::new();
        for _ in 0..(secs * 20.0) as usize {
            all.extend(e.update(0.05, world, ctx));
        }
        all
    }

    fn hits(events: &[EntityEvent]) -> usize {
        events.iter().filter(|e| matches!(e, EntityEvent::PlayerHit { .. })).count()
    }

    /// v1.0 Track 5: the table's first two entries carry Soul Speed I–III
    /// (`enchant_randomly` with `options: minecraft:soul_speed`).
    #[test]
    fn bartering_gives_soul_speed_books_and_iron_boots() {
        use crate::enchant::Enchantment;
        let mut rng = Rng::new(7);
        let (mut books, mut boots) = ([0u32; 4], [0u32; 4]);
        for _ in 0..20_000 {
            let Some(s) = barter(&mut rng) else { panic!("no empty rolls") };
            let level = s.enchants.level(Enchantment::SoulSpeed) as usize;
            if s.item == Item::ENCHANTED_BOOK {
                books[level] += 1;
            } else if s.item == Item::armor(ArmorPiece::Boots, ArmorMaterial::Iron) {
                boots[level] += 1;
            } else {
                assert_eq!(level, 0, "{:?}", s.item);
            }
        }
        for counts in [books, boots] {
            assert_eq!(counts[0], 0, "always enchanted");
            for level in 1..=3 {
                assert!(counts[level] > 0, "level {level}: {counts:?}");
            }
        }
        // 5 and 8 of 459.
        let (b, o): (u32, u32) = (books.iter().sum(), boots.iter().sum());
        assert!((150..290).contains(&b), "{b}");
        assert!((260..440).contains(&o), "{o}");
    }

    #[test]
    fn bartering_uses_javas_weights_and_counts_deterministically() {
        assert_eq!(BARTER_TOTAL, 459);
        let weights: Vec<u32> = BARTERING.iter().map(|e| e.1).collect();
        assert_eq!(weights, [5, 8, 8, 8, 10, 10, 10, 20, 20, 40, 40, 40, 40, 40, 40, 40, 40, 40]);
        // Same seed, same trades.
        let a: Vec<_> = (0..64)
            .map({
                let mut r = Rng::new(42);
                move |_| barter(&mut r)
            })
            .collect();
        let b: Vec<_> = (0..64)
            .map({
                let mut r = Rng::new(42);
                move |_| barter(&mut r)
            })
            .collect();
        assert_eq!(a, b);
        let mut rng = Rng::new(7);
        let rolls = 45_900;
        let mut obsidian = 0;
        let mut pearls = 0;
        let mut empty = 0;
        for _ in 0..rolls {
            match barter(&mut rng) {
                Some(s) if s.item == Item::from_block(Block::OBSIDIAN) => {
                    assert_eq!(s.count, 1);
                    obsidian += 1;
                }
                Some(s) if s.item == Item::ENDER_PEARL => {
                    assert!((2..=4).contains(&s.count));
                    pearls += 1;
                }
                Some(s) if s.item == Item::IRON_NUGGET => assert!((10..=36).contains(&s.count)),
                Some(s) if s.item == Item::from_block(Block::GRAVEL) => assert!((8..=16).contains(&s.count)),
                Some(_) => {}
                None => empty += 1,
            }
        }
        // Expected 4000 obsidian and 1000 pearls; no roll is empty since
        // v1.0 Track 5 registered Soul Speed for the book.
        assert!((3700..4300).contains(&obsidian), "{obsidian}");
        assert!((850..1150).contains(&pearls), "{pearls}");
        assert_eq!(empty, 0);
        // Every existing output is a real item.
        let mut rng = Rng::new(1);
        assert!((0..2000).filter_map(|_| barter(&mut rng)).all(|s| s.item.is_valid()));
    }

    #[test]
    fn piglins_attack_players_without_gold_armor_only() {
        let world = Grid::flat(10);
        let mut e = Entities::new(3);
        swordsman(&mut e);
        let mut gold = player(DVec3::new(3.5, 10.0, 0.5));
        gold.gold_armor = true;
        let calm = run(&mut e, &world, &nether(vec![gold]), 4.0);
        assert_eq!(hits(&calm), 0, "a golden helmet keeps piglins neutral");
        let bare = run(&mut e, &world, &nether(vec![player(DVec3::new(3.5, 10.0, 0.5))]), 4.0);
        let damage = bare.iter().find_map(|e| match e {
            EntityEvent::PlayerHit { damage, .. } => Some(*damage),
            _ => None,
        });
        assert_eq!(damage, Some(8.0), "golden sword: 5 + 3");
        assert!(wears_gold(&[
            None,
            Some(Stack::new(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Gold), 1)),
            None,
            None
        ]));
        assert!(!wears_gold(&[
            Some(Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Iron), 1)),
            None,
            None,
            None
        ]));
    }

    #[test]
    fn chests_and_gold_anger_idle_piglins_and_hits_are_broadcast() {
        let world = Grid::flat(10);
        let mut gold = player(DVec3::new(4.5, 10.0, 0.5));
        gold.gold_armor = true;
        let ctx = nether(vec![gold]);
        let mut e = Entities::new(5);
        let a = swordsman(&mut e);
        let b = swordsman(&mut e);
        e.mobs[b].pos.x = 30.0;
        e.update(0.05, &world, &ctx);
        assert!(guarded_by_piglins(Block::CHEST) && guarded_by_piglins(Block::GOLD_BLOCK));
        assert!(!guarded_by_piglins(Block::STONE));
        assert!(guarded_by_piglins(crate::world::gen5_blocks::NETHER_GOLD_ORE));
        e.piglins_notice(PlayerId::HOST, gold.pos, true, &world);
        assert_eq!(e.mobs[a].nether.as_ref().unwrap().foe, Some(Foe::Player(PlayerId::HOST)));
        assert_eq!(e.mobs[b].nether.as_ref().unwrap().foe, None, "too far away to notice");
        assert!(hits(&run(&mut e, &world, &ctx, 3.0)) > 0, "gold armor doesn't calm an angry piglin");

        // An admiring piglin isn't idle, so opening a chest doesn't upset it.
        let mut e = Entities::new(5);
        let a = swordsman(&mut e);
        e.mobs[a].nether.as_mut().unwrap().offhand = Some(Stack::new(Item::GOLD_INGOT, 1));
        e.piglins_notice(PlayerId::HOST, gold.pos, false, &world);
        assert_eq!(e.mobs[a].nether.as_ref().unwrap().foe, None);

        // Hitting one piglin turns the adults around it; a hit baby runs.
        let mut e = Entities::new(6);
        let a = swordsman(&mut e);
        let b = swordsman(&mut e);
        e.mobs[b].pos.x = 8.0;
        e.mobs.push(Mob::new(MobKind::Piglin, DVec3::new(-6.0, 10.0, 0.5), 0.0));
        e.mobs[2].baby = true;
        e.update(0.05, &world, &ctx);
        e.attack(a, DVec3::X, 1.0);
        for i in [a, b, 2] {
            assert_eq!(e.mobs[i].nether.as_ref().unwrap().foe, (i != 2).then_some(Foe::Player(PlayerId::HOST)));
        }
        e.attack(2, DVec3::X, 1.0);
        let baby = e.mobs[2].nether.as_ref().unwrap();
        assert!(baby.flee_left > 0.0 && baby.foe.is_none());
    }

    #[test]
    fn thrown_gold_is_admired_then_bartered_and_babies_keep_it() {
        let world = Grid::flat(10);
        let mut gold = player(DVec3::new(6.5, 10.0, 0.5));
        gold.gold_armor = true;
        let ctx = nether(vec![gold]);
        let mut e = Entities::new(9);
        swordsman(&mut e);
        let mut rng = Rng::new(1);
        let ingot = Stack::new(Item::GOLD_INGOT, 2);
        e.items.push(ItemEntity::new(ingot, DVec3::new(3.5, 10.0, 0.5), DVec3::ZERO, THROWN_PICKUP_DELAY, &mut rng));
        run(&mut e, &world, &ctx, 3.5);
        let n = e.mobs[0].nether.as_ref().unwrap();
        assert_eq!(n.offhand, Some(Stack::new(Item::GOLD_INGOT, 1)), "walked over and picked one up");
        assert!(e.mobs[0].persistent);
        assert_eq!(e.items.iter().find(|i| i.stack.item == Item::GOLD_INGOT).map(|i| i.stack.count), Some(1));
        // Admiring takes about six seconds; the second ingot follows.
        run(&mut e, &world, &ctx, 3.0);
        assert!(e.mobs[0].nether.as_ref().unwrap().is_admiring(), "still admiring after 3 s");
        run(&mut e, &world, &ctx, 12.0);
        assert!(e.items.iter().all(|i| i.stack.item != Item::GOLD_INGOT), "both ingots traded");
        assert!(!e.mobs[0].nether.as_ref().unwrap().pocket.iter().any(|s| s.item == Item::GOLD_INGOT));

        let mut e = Entities::new(9);
        swordsman(&mut e);
        e.mobs[0].baby = true;
        e.items.push(ItemEntity::new(
            Stack::new(Item::GOLD_INGOT, 1),
            DVec3::new(2.5, 10.0, 0.5),
            DVec3::ZERO,
            0.0,
            &mut rng,
        ));
        run(&mut e, &world, &ctx, 10.0);
        // R12b: a baby holds the admired ingot in its main hand
        // (`stopHoldingOffHandItem`'s `holdInMainHand`).
        assert_eq!(e.mobs[0].main_hand().map(|s| s.item), Some(Item::GOLD_INGOT), "babies don't barter");
    }

    #[test]
    fn mob_griefing_disables_piglin_item_pickup_and_bartering() {
        let world = Grid::flat(10);
        let mut gold = player(DVec3::new(6.5, 10.0, 0.5));
        gold.gold_armor = true;
        let ctx = nether(vec![gold]);
        let mut e = Entities::new(19);
        swordsman(&mut e);
        e.villager_griefing = false;
        let gift = Stack::new(Item::GOLD_INGOT, 1);
        e.items.push(ItemEntity::new(gift, e.mobs[0].pos, DVec3::ZERO, 0.0, &mut e.rng));
        run(&mut e, &world, &ctx, 10.0);
        assert_eq!(e.items.len(), 1);
        assert_eq!(e.items[0].stack, gift);
        assert!(!e.mobs[0].persistent);
        assert!(!e.mobs[0].nether.as_ref().unwrap().is_admiring());
        e.villager_griefing = true;
        e.mobs[0].pos = e.items[0].pos;
        e.mobs[0].vel = DVec3::ZERO;
        e.mobs[0].nether.as_mut().unwrap().sense_timer = 0.0;
        run(&mut e, &world, &ctx, 1.0);
        assert!(e.mobs[0].nether.as_ref().unwrap().is_admiring());
        assert!(e.items.is_empty());
    }

    #[test]
    fn admired_gold_gear_keeps_components_through_pickup_save_and_death() {
        let mut e = Entities::new(21);
        let i = swordsman(&mut e);
        let mut gift =
            Stack::new(Item::tool(crate::item::ToolKind::Sword, Tier::Gold), 1).with_name("Named gift").unwrap();
        gift.damage = 12;
        gift.repair_cost = 3;
        gift.enchants = crate::enchant::Enchants::NONE.with(crate::enchant::Enchantment::Sharpness, 2);
        e.items.push(ItemEntity::new(gift, e.mobs[i].pos, DVec3::ZERO, 0.0, &mut e.rng));
        e.pick_up(i, &mut Vec::new());
        assert_eq!(e.mobs[i].nether.as_ref().unwrap().offhand, Some(gift));
        let saved = e.nether_mobs_to_string();
        let mut loaded = Entities::new(21);
        loaded.load_nether_mobs(&saved);
        assert_eq!(loaded.mobs[0].nether.as_ref().unwrap().offhand, Some(gift));
        loaded.finish_admiring(0, &nether(vec![]));
        // R12b: `equipItemIfPossible`: the enchanted sword replaces the
        // spawn one (equal attack damage, more enchantments), its drop
        // guaranteed, so it keeps its wear when the piglin dies.
        assert_eq!(loaded.mobs[0].main_hand(), Some(gift));
        assert!(loaded.mobs[0].nether.as_ref().unwrap().pocket.is_empty());
        loaded.attack(0, DVec3::X, 100.0);
        loaded.drop_loot(MobKind::Piglin, loaded.mobs[0].pos);
        assert!(loaded.items.iter().any(|i| i.stack == gift));

        // The first v0.5 saves represented the admired item by its numeric id.
        let mut old: Value = serde_json::from_str(&saved).unwrap();
        old["mobs"][0]["offhand"] = json!(Item::GOLD_INGOT.0);
        let mut loaded = Entities::new(21);
        loaded.load_nether_mobs(&old.to_string());
        assert_eq!(loaded.mobs[0].nether.as_ref().unwrap().offhand, Some(Stack::new(Item::GOLD_INGOT, 1)));
    }

    #[test]
    fn adults_equip_admired_gold_armor_into_empty_slots_only() {
        let mut e = Entities::new(23);
        let i = swordsman(&mut e);
        e.mobs[i].equipment = Default::default();
        // R12b: the weapon is in the equipment; it keeps the main hand, which
        // would otherwise take armor its slot refuses (`equipItemIfPossible`).
        e.mobs[i].set_nether_weapon(Weapon::GoldenSword);
        let mut boots = Stack::new(Item::armor(ArmorPiece::Boots, ArmorMaterial::Gold), 1);
        boots.damage = 5;
        e.mobs[i].nether.as_mut().unwrap().offhand = Some(boots);
        e.finish_admiring(i, &nether(vec![]));
        // The admired stack itself goes on, its drop guaranteed (`setItemSlotAndDropWhenKilled`).
        let feet = super::super::equipment::Slot::Feet;
        assert_eq!(e.mobs[i].equipment.get(feet), Some(&boots));
        assert!(e.mobs[i].equipment.is_preserved(feet));
        assert!(e.mobs[i].nether.as_ref().unwrap().pocket.is_empty() && e.items.is_empty());
        // The slot is now taken: a second pair goes to the pocket.
        e.mobs[i].nether.as_mut().unwrap().offhand = Some(boots);
        e.finish_admiring(i, &nether(vec![]));
        assert_eq!(e.mobs[i].nether.as_ref().unwrap().pocket, vec![boots]);
        // R12b: babies equip too (`stopHoldingOffHandItem`'s baby branch:
        // `equipItemIfPossible`, else the main hand).
        let b = swordsman(&mut e);
        e.mobs[b].baby = true;
        e.mobs[b].equipment = Default::default();
        e.mobs[b].nether.as_mut().unwrap().offhand = Some(boots);
        e.finish_admiring(b, &nether(vec![]));
        assert_eq!(e.mobs[b].equipment.get(feet), Some(&boots));
    }

    /// v1.0 second gap round R12: `Piglin.canReplaceCurrentItem` and
    /// `Mob.compareArmor`: gold beats any other material and never loses to
    /// one; between equals, enchantments, then less wear, then a name; a
    /// cursed piece stays. A piglin picks up armor it would wear (a
    /// diamond helmet on a bare head) and puts it on, but not a piece it
    /// wouldn't (iron over its gold).
    #[test]
    fn piglins_replace_worn_armor_as_java_compares_it() {
        use super::super::equipment::Slot;
        let mut e = Entities::new(24);
        let i = swordsman(&mut e);
        e.mobs[i].equipment = Default::default();
        let gold = |piece| Stack::new(Item::armor(piece, ArmorMaterial::Gold), 1);
        let iron = Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Iron), 1);
        let diamond = Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Diamond), 1);
        let m = &mut e.mobs[i];
        assert_eq!(piglin_replaces_armor(m, &Stack::new(Item::GOLD_INGOT, 1)), None);
        assert_eq!(piglin_replaces_armor(m, &iron), Some(true), "an empty slot takes anything");
        m.equipment.set(Slot::Head, Some(iron));
        assert_eq!(piglin_replaces_armor(m, &diamond), Some(true), "more armor");
        assert_eq!(piglin_replaces_armor(m, &gold(ArmorPiece::Helmet)), Some(true), "gold is loved");
        m.equipment.set(Slot::Head, Some(gold(ArmorPiece::Helmet)));
        assert_eq!(piglin_replaces_armor(m, &diamond), Some(false), "never over gold");
        let mut worn = gold(ArmorPiece::Helmet);
        worn.damage = 9;
        m.equipment.set(Slot::Head, Some(worn));
        assert_eq!(piglin_replaces_armor(m, &gold(ArmorPiece::Helmet)), Some(true), "less wear");
        let mut enchanted = gold(ArmorPiece::Helmet);
        enchanted.enchants.set(crate::enchant::Enchantment::Protection, 1);
        m.equipment.set(Slot::Head, Some(gold(ArmorPiece::Helmet)));
        assert_eq!(piglin_replaces_armor(m, &enchanted), Some(true), "more enchantments");
        let mut cursed = iron;
        cursed.enchants.set(crate::enchant::Enchantment::BindingCurse, 1);
        m.equipment.set(Slot::Head, Some(cursed));
        assert_eq!(piglin_replaces_armor(m, &gold(ArmorPiece::Helmet)), Some(false), "Curse of Binding");

        // An admired gold helmet goes on over the iron one.
        m.equipment.set(Slot::Head, Some(iron));
        m.nether.as_mut().unwrap().offhand = Some(gold(ArmorPiece::Helmet));
        e.finish_admiring(i, &nether(vec![]));
        assert_eq!(e.mobs[i].equipment.get(Slot::Head), Some(&gold(ArmorPiece::Helmet)));

        // Picking up: a bare head takes a diamond helmet lying in reach.
        e.villager_griefing = true;
        e.mobs[i].equipment = Default::default();
        let at = e.mobs[i].pos;
        e.items.push(ItemEntity::new(diamond, at, DVec3::ZERO, 0.0, &mut e.rng));
        let mut events = Vec::new();
        e.pick_up(i, &mut events);
        assert_eq!(e.mobs[i].equipment.get(Slot::Head), Some(&diamond));
        assert!(e.items.is_empty());
        // Over its gold it leaves an iron one where it lies.
        e.mobs[i].equipment.set(Slot::Head, Some(gold(ArmorPiece::Helmet)));
        e.items.push(ItemEntity::new(iron, at, DVec3::ZERO, 0.0, &mut e.rng));
        e.pick_up(i, &mut events);
        assert_eq!(e.items.len(), 1);
    }

    /// v1.0 second gap round R12b: a piglin's weapon is its main-hand item
    /// stack, compared as `Piglin.canReplaceCurrentItem` does (a wanted
    /// item first: loved, or the preferred crossbow or golden spear; then
    /// `compareWeapons`: the preferred type, attack damage, then
    /// enchantments and wear); a brute picks up only a better golden axe
    /// (`PiglinBrute.wantsToPickUp`, `Mob.compareWeapons`). Save and reload:
    /// the stacks and their drop chances come back, and a record from
    /// before the move, with only the `weapon` type, loads that weapon.
    #[test]
    fn piglin_weapons_are_stacks_compared_as_java_does_and_saved() {
        use super::super::equipment::{DEFAULT_DROP_CHANCE, GUARANTEED_DROP_CHANCE, Slot};
        use crate::enchant::Enchantment;
        use crate::item::ToolKind;
        let mut e = Entities::new(31);
        e.villager_griefing = true;
        let i = swordsman(&mut e);
        let sword = Stack::new(Item::tool(ToolKind::Sword, Tier::Gold), 1);
        let axe = Stack::new(Item::tool(ToolKind::Axe, Tier::Gold), 1);
        let crossbow = Stack::new(Item::CROSSBOW, 1);
        let iron_sword = Stack::new(Item::tool(ToolKind::Sword, Tier::Iron), 1);
        let m = &e.mobs[i];
        assert_eq!(m.main_hand(), Some(sword), "the spawn weapon is a stack");
        assert!(!piglin_can_replace(m, &iron_sword, Slot::MainHand), "never a loved sword for an unloved one");
        assert!(!piglin_wants(m, &iron_sword));
        assert!(piglin_can_replace(m, &crossbow, Slot::MainHand), "the preferred crossbow");
        assert!(piglin_can_replace(m, &axe, Slot::MainHand), "both loved: more attack damage");
        let mut sharp = sword;
        sharp.enchants.set(Enchantment::Sharpness, 1);
        assert!(piglin_can_replace(m, &sharp, Slot::MainHand), "equal damage: more enchantments");
        assert!(!piglin_can_replace(m, &sword, Slot::MainHand), "an equal one stays");

        // The crossbow lying in reach is picked up and held, its drop
        // guaranteed; the sword it replaced drops by the slot's 8.5%.
        let at = m.pos;
        e.items.push(ItemEntity::new(crossbow, at, DVec3::ZERO, 0.0, &mut e.rng));
        let mut events = Vec::new();
        e.pick_up(i, &mut events);
        let m = &e.mobs[i];
        assert_eq!((m.nether_weapon(), m.main_hand()), (Weapon::Crossbow, Some(crossbow)));
        assert_eq!(m.equipment.drop_chance(Slot::MainHand), GUARANTEED_DROP_CHANCE);
        assert!(!e.items.iter().any(|it| it.stack == crossbow));
        // Holding the preferred crossbow, an admired golden axe is pocketed.
        assert!(!piglin_can_replace(m, &axe, Slot::MainHand));
        e.mobs[i].nether.as_mut().unwrap().offhand = Some(axe);
        e.finish_admiring(i, &nether(vec![]));
        assert_eq!(e.mobs[i].nether_weapon(), Weapon::Crossbow);
        assert!(e.mobs[i].nether.as_ref().unwrap().pocket.contains(&axe));
        // A baby prefers no weapon: it holds an admired golden sword.
        let mut baby = Mob::new(MobKind::Piglin, DVec3::new(-5.5, 10.0, 0.5), 0.0);
        baby.baby = true;
        assert!(!piglin_preferred(&baby, Item::CROSSBOW) && piglin_preferred(&e.mobs[i], Item::CROSSBOW));
        e.mobs.push(baby);
        let k = e.mobs.len() - 1;
        e.mobs[k].nether.as_mut().unwrap().offhand = Some(sword);
        e.finish_admiring(k, &nether(vec![]));
        assert_eq!(e.mobs[k].main_hand(), Some(sword));

        // A brute picks up a golden axe with Sharpness, not a worn one or a sword.
        e.items.clear();
        e.mobs.push(Mob::new(MobKind::PiglinBrute, DVec3::new(5.5, 10.0, 0.5), 0.0));
        let b = e.mobs.len() - 1;
        e.mobs[b].set_nether_weapon(Weapon::GoldenAxe);
        assert!(e.mobs[b].can_pick_up_loot, "`AbstractPiglin` picks up loot");
        let bpos = e.mobs[b].pos;
        let mut worn = axe;
        worn.damage = 20;
        let mut sharp_axe = axe;
        sharp_axe.enchants.set(Enchantment::Sharpness, 2);
        e.items.push(ItemEntity::new(worn, bpos, DVec3::ZERO, 0.0, &mut e.rng));
        e.items.push(ItemEntity::new(sword, bpos, DVec3::ZERO, 0.0, &mut e.rng));
        e.mobs_pick_up_loot(&mut events);
        assert_eq!(e.mobs[b].main_hand(), Some(axe));
        assert_eq!(e.items.len(), 2);
        e.items.push(ItemEntity::new(sharp_axe, bpos, DVec3::ZERO, 0.0, &mut e.rng));
        e.mobs_pick_up_loot(&mut events);
        assert_eq!(e.mobs[b].main_hand(), Some(sharp_axe));
        assert_eq!(e.mobs[b].equipment.drop_chance(Slot::MainHand), GUARANTEED_DROP_CHANCE);
        let brute_attack = e.mobs[b].weapon_attack_bonus();
        assert!(brute_attack > 6.0, "Sharpness adds to the axe's 6: {brute_attack}");

        // Save and reload.
        for m in &mut e.mobs {
            m.persistent = true;
        }
        let text = e.nether_mobs_to_string();
        let mut back = Entities::new(32);
        back.load_nether_mobs(&text);
        let find = |e: &Entities, pos: DVec3| e.mobs.iter().position(|m| m.pos == pos).unwrap();
        for (j, m) in e.mobs.iter().enumerate() {
            let loaded = &back.mobs[find(&back, m.pos)];
            assert_eq!(loaded.main_hand(), m.main_hand(), "mob {j}");
            assert_eq!(
                loaded.equipment.drop_chance(Slot::MainHand),
                m.equipment.drop_chance(Slot::MainHand),
                "mob {j}"
            );
            assert_eq!(loaded.nether_weapon(), m.nether_weapon());
            assert_eq!(loaded.can_pick_up_loot, m.can_pick_up_loot);
        }
        // A record from before R12b: `weapon` alone, no main hand.
        let mut old = save_mob(&e.mobs[i]);
        assert_eq!(old["weapon"], "crossbow", "the type is still written");
        old["equipment"].as_object_mut().unwrap().remove("mainhand");
        old.as_object_mut().unwrap().remove("drop_chances");
        let loaded = load_mob(&old).unwrap();
        assert_eq!(loaded.main_hand(), Some(Stack::new(Item::CROSSBOW, 1)));
        assert_eq!(loaded.equipment.drop_chance(Slot::MainHand), DEFAULT_DROP_CHANCE);
        // A brute saved before R12b picks up loot too.
        let mut old_brute = save_mob(&e.mobs[b]);
        old_brute.as_object_mut().unwrap().remove("can_pick_up_loot");
        assert!(load_mob(&old_brute).unwrap().can_pick_up_loot);
    }

    #[test]
    fn full_piglin_pockets_throw_overflow_without_destroying_older_items() {
        let mut e = Entities::new(22);
        let i = swordsman(&mut e);
        let kept: Vec<_> = (0..POCKET_SLOTS)
            .map(|j| Stack::new(Item::GOLD_NUGGET, 1).with_name(&format!("Nugget {j}")).unwrap())
            .collect();
        let gift = Stack::new(Item::CLOCK, 1).with_name("Overflow").unwrap();
        let n = e.mobs[i].nether.as_mut().unwrap();
        n.pocket = kept.clone();
        n.offhand = Some(gift);
        e.finish_admiring(i, &nether(vec![]));
        assert_eq!(e.mobs[i].nether.as_ref().unwrap().pocket, kept);
        assert_eq!(e.items.len(), 1);
        assert_eq!(e.items[0].stack, gift);

        // Same item ids with different components use separate slots.
        let n = e.mobs[i].nether.as_mut().unwrap();
        n.pocket.truncate(1);
        let distinct = Stack::new(Item::GOLD_NUGGET, 1).with_name("Different name").unwrap();
        assert_eq!(pocket(n, distinct), None);
        assert_eq!(n.pocket, vec![kept[0], distinct]);
    }

    #[test]
    fn nether_melee_attacks_trigger_thorns_and_credit_its_kills() {
        let world = Grid::flat(10);
        for kind in [MobKind::Piglin, MobKind::PiglinBrute, MobKind::Hoglin, MobKind::Zoglin] {
            let mut e = Entities::new(23);
            e.mobs.push(Mob::new(kind, DVec3::new(0.5, 10.0, 0.5), 0.0));
            let mut target = player(DVec3::new(1.5, 10.0, 0.5));
            // A test-only level above VI makes a retaliation certain.
            target.thorns = [7, 0, 0, 0];
            let ctx = nether(vec![target]);
            let events = e.update(0.05, &world, &ctx);
            assert_eq!(hits(&events), 1, "{kind:?} struck the player");
            let hurt = kind.max_health() - e.mobs[0].health;
            assert!((1.0..5.0).contains(&hurt), "{kind:?} took Thorns damage: {hurt}");

            let mut e = Entities::new(23);
            e.mobs.push(Mob::new(kind, DVec3::new(0.5, 10.0, 0.5), 0.0));
            e.mobs[0].health = 0.5;
            let pocket_stack = Stack::new(Item::GOLD_NUGGET, 3);
            e.mobs[0].nether.as_mut().unwrap().pocket.push(pocket_stack);
            e.mobs[0].pos = DVec3::new(0.5, 10.0, 0.5);
            // Strong existing upward knockback moves the corpse beyond the
            // loot lookup tolerance during the same tick as lethal Thorns.
            let struck_at = e.mobs[0].pos;
            e.mobs[0].vel = DVec3::Y * 20.0;
            e.update(0.05, &world, &ctx);
            assert!(e.mobs[0].pos.distance(struck_at) > 0.1);
            assert!(!e.mobs[0].alive(), "{kind:?} killed by Thorns");
            assert!(!e.orbs.is_empty(), "{kind:?} kill awarded player experience");
            assert!(e.items.iter().any(|i| i.stack == pocket_stack), "{kind:?} kill spilled inventory");
        }
    }

    #[test]
    fn lethal_hits_drop_the_ingot_a_piglin_is_admiring() {
        let mut e = Entities::new(25);
        let i = swordsman(&mut e);
        let gift = Stack::new(Item::GOLD_INGOT, 1).with_name("Last gift").unwrap();
        e.mobs[i].nether.as_mut().unwrap().offhand = Some(gift);
        e.attack(i, DVec3::X, 100.0);
        e.drop_loot(MobKind::Piglin, e.mobs[i].pos);
        assert!(e.items.iter().any(|i| i.stack == gift));
    }

    #[test]
    fn colocated_piglin_deaths_drop_each_inventory_once() {
        let mut e = Entities::new(26);
        let pos = DVec3::new(0.5, 10.0, 0.5);
        let gifts = [
            Stack::new(Item::CLOCK, 1).with_name("First piglin").unwrap(),
            Stack::new(Item::CLOCK, 1).with_name("Second piglin").unwrap(),
        ];
        for gift in gifts {
            let i = swordsman(&mut e);
            e.mobs[i].nether.as_mut().unwrap().pocket.push(gift);
            e.attack(i, DVec3::X, 100.0);
        }
        // Death events identify mobs by kind and position. Co-located corpses
        // must each be consumed once instead of duplicating the first pocket.
        for _ in 0..2 {
            e.drop_loot(MobKind::Piglin, pos);
        }
        for gift in gifts {
            assert_eq!(e.items.iter().filter(|i| i.stack == gift).count(), 1);
        }
    }

    #[test]
    fn baby_zoglins_drop_rotten_flesh() {
        let mut e = Entities::new(24);
        let mut m = Mob::new(MobKind::Zoglin, DVec3::new(0.5, 10.0, 0.5), 0.0);
        m.baby = true;
        e.mobs.push(m);
        e.attack(0, DVec3::X, 100.0);
        e.drop_loot(MobKind::Zoglin, e.mobs[0].pos);
        let flesh: u32 =
            e.items.iter().filter(|i| i.stack.item == Item::ROTTEN_FLESH).map(|i| i.stack.count as u32).sum();
        assert!((1..=3).contains(&flesh));
    }

    #[test]
    fn piglins_zombify_after_fifteen_seconds_outside_the_nether() {
        let world = Grid::flat(10);
        let far = player(DVec3::new(60.0, 10.0, 0.5));
        let mut e = Entities::new(2);
        swordsman(&mut e);
        e.mobs[0].baby = true;
        run(&mut e, &world, &nether(vec![far]), 20.0);
        assert_eq!(e.mobs[0].kind, MobKind::Piglin, "safe in the Nether");
        let overworld = Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::NIGHT,
            dimension: Dimension::Overworld,
            daylight: 0.0,
            ..nether(vec![far])
        };
        run(&mut e, &world, &overworld, 14.5);
        assert_eq!(e.mobs[0].kind, MobKind::Piglin);
        let pocket_stack = Stack::new(Item::CLOCK, 1).with_name("Kept clock").unwrap();
        let admired = Stack::new(Item::GOLD_INGOT, 1).with_name("Gift").unwrap();
        let n = e.mobs[0].nether.as_mut().unwrap();
        n.pocket.push(pocket_stack);
        n.offhand = Some(admired);
        n.admire_left = 2.0;
        run(&mut e, &world, &overworld, 1.0);
        assert_eq!(e.mobs[0].kind, MobKind::ZombifiedPiglin);
        assert!(e.items.iter().any(|i| i.stack == pocket_stack), "conversion spills its inventory");
        assert!(e.items.iter().any(|i| i.stack == admired), "conversion cancels admiring and drops the gift");
        assert!(e.mobs[0].baby, "keeps its age");
        let mut e = Entities::new(2);
        swordsman(&mut e);
        e.mobs[0].nether.as_mut().unwrap().immune = true;
        run(&mut e, &world, &overworld, 20.0);
        assert_eq!(e.mobs[0].kind, MobKind::Piglin, "immune piglins stay");
    }

    #[test]
    fn a_custom_type_can_keep_piglins_brutes_and_hoglins_safe_on_overworld_land() {
        use crate::world::{custom_dimension::Registry, world_type::WorldKind};
        let level = |zombify: bool| {
            let stem = serde_json::json!({"test:plain":{
                "generator":WorldKind::Default.to_json(),
                "type":{
                    "has_skylight":true, "has_ceiling":false, "has_ender_dragon_fight":false,
                    "min_y":-64, "height":384, "logical_height":384, "coordinate_scale":1,
                    "infiniburn":[], "ambient_light":0, "monster_spawn_block_light_limit":0,
                    "monster_spawn_light_level":7, "attributes":{"gameplay/piglins_zombify":zombify}
                }
            }});
            Registry::from_text(&stem.to_string()).unwrap().custom()[0]
        };
        let world = Grid::flat(10);
        let mut ctx = nether(vec![player(DVec3::new(60.0, 10.0, 0.5))]);
        for (kind, after) in [
            (MobKind::Piglin, MobKind::ZombifiedPiglin),
            (MobKind::PiglinBrute, MobKind::ZombifiedPiglin),
            (MobKind::Hoglin, MobKind::Zoglin),
        ] {
            let mut entities = Entities::new(2);
            entities.spawn(kind, DVec3::new(0.5, 10.0, 0.5));
            let n = entities.mobs[0].nether.as_mut().unwrap();
            n.immune = false;
            n.zombify = ZOMBIFY_TIME - 0.01;
            ctx.dimension = level(false);
            run(&mut entities, &world, &ctx, 0.5);
            assert_eq!(entities.mobs[0].kind, kind);
            assert_eq!(entities.mobs[0].nether.as_ref().unwrap().zombify, 0.0);
            ctx.dimension = level(true);
            entities.mobs[0].nether.as_mut().unwrap().zombify = ZOMBIFY_TIME - 0.01;
            run(&mut entities, &world, &ctx, 0.5);
            assert_eq!(entities.mobs[0].kind, after);
        }
    }

    #[test]
    fn zombified_piglins_keep_the_converted_main_hand_and_its_damage() {
        let world = Grid::flat(10);
        let overworld = Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::NIGHT,
            dimension: Dimension::Overworld,
            daylight: 0.0,
            ..nether(vec![player(DVec3::new(60.0, 10.0, 0.5))])
        };
        // Java's convertTo copies equipment: a crossbow adds no attack, an
        // axe adds 6 and the spawn sword 3, all on the base 5.
        for (weapon, attack) in [(Weapon::Crossbow, 5.0), (Weapon::GoldenAxe, 11.0), (Weapon::GoldenSword, 8.0)] {
            let mut e = Entities::new(2);
            swordsman(&mut e);
            e.mobs[0].set_nether_weapon(weapon);
            let n = e.mobs[0].nether.as_mut().unwrap();
            n.zombify = ZOMBIFY_TIME - 0.01;
            run(&mut e, &world, &overworld, 1.0);
            assert_eq!(e.mobs[0].kind, MobKind::ZombifiedPiglin);
            assert_eq!(e.mobs[0].held, Some(weapon));
            assert_eq!(e.mobs[0].melee_attack().0, attack, "{weapon:?}");
            e.mobs[0].persistent = true;
            let text = e.nether_mobs_to_string();
            let mut back = Entities::new(2);
            back.load_nether_mobs(&text);
            assert_eq!(back.mobs[0].held, Some(weapon), "saved with the level");
        }
        // Natural zombified piglins (and old saves) default to the sword.
        let natural = Mob::new(MobKind::ZombifiedPiglin, DVec3::ZERO, 0.0);
        assert_eq!(natural.held, None);
        assert_eq!(natural.melee_attack().0, 8.0);
    }

    #[test]
    fn persistent_piglins_round_trip_through_the_level_file() {
        let mut e = Entities::new(4);
        swordsman(&mut e);
        e.spawn(MobKind::Zombie, DVec3::ZERO);
        let m = &mut e.mobs[0];
        m.persistent = true;
        m.health = 11.0;
        m.equipment.wear(ArmorPiece::Helmet, super::super::armor::ArmorKind::Gold, crate::enchant::Enchants::NONE);
        m.set_nether_weapon(Weapon::Crossbow);
        let n = m.nether.as_mut().unwrap();
        n.offhand = Some(Stack::new(Item::GOLD_INGOT, 1));
        n.admire_left = 2.5;
        n.pocket = vec![Stack::new(Item::GOLD_NUGGET, 12), Stack::new(Item::CLOCK, 1)];
        n.zombify = 4.0;
        n.cannot_hunt = true;
        n.celebrate_left = 9.0;
        n.celebrate_at = DVec3::new(3.5, 10.0, -2.5);
        n.dancing = true;
        let text = e.nether_mobs_to_string();
        let mut loaded = Entities::new(4);
        loaded.load_nether_mobs(&text);
        assert_eq!(loaded.mobs.len(), 2, "persistent piglins and conversion-capable natural zombies save");
        assert_eq!(loaded.mobs.iter().filter(|m| m.kind == MobKind::Piglin).count(), 1);
        assert!(loaded.mobs.iter().any(|m| m.kind == MobKind::Zombie && !m.persistent));
        let (a, b) = (&e.mobs[0], &loaded.mobs[0]);
        assert_eq!((a.kind, a.pos, a.health, a.baby, &a.equipment), (b.kind, b.pos, b.health, b.baby, &b.equipment));
        let (na, nb) = (a.nether.as_ref().unwrap(), b.nether.as_ref().unwrap());
        assert_eq!(
            (a.nether_weapon(), na.offhand, na.admire_left, &na.pocket, na.zombify, na.cannot_hunt),
            (b.nether_weapon(), nb.offhand, nb.admire_left, &nb.pocket, nb.zombify, nb.cannot_hunt)
        );
        assert!(b.persistent);
        assert_eq!(
            (nb.celebrate_left, nb.celebrate_at, nb.dancing),
            (9.0, DVec3::new(3.5, 10.0, -2.5), true),
            "the celebration is saved"
        );
        // Old levels without the key, and junk, load nothing.
        loaded.load_nether_mobs("");
        loaded.load_nether_mobs("{\"mobs\":[{\"kind\":\"dragon\"},{\"kind\":\"piglin\",\"pos\":[1,\"x\",2]}]}");
        assert_eq!(loaded.mobs.len(), 2, "malformed entries do not add to the restored piglin and zombie");
    }

    #[test]
    fn piglins_spawn_in_the_nether_with_javas_gear_rolls() {
        assert!(MobKind::Piglin.spawns_in(Dimension::Nether));
        assert!(!MobKind::Piglin.spawns_in(Dimension::Overworld));
        assert_eq!(MobKind::from_name("piglin"), Some(MobKind::Piglin));
        let mut e = Entities::new(11);
        for _ in 0..2000 {
            e.spawn(MobKind::Piglin, DVec3::ZERO);
        }
        let babies = e.mobs.iter().filter(|m| m.baby).count();
        assert!((340..460).contains(&babies), "20% babies: {babies}");
        assert!(e.mobs.iter().filter(|m| m.baby).all(|m| m.nether_weapon() == Weapon::None));
        let crossbows = e.mobs.iter().filter(|m| m.nether_weapon() == Weapon::Crossbow).count();
        assert!((700..900).contains(&crossbows), "half the adults: {crossbows}");
        let helmets = e.mobs.iter().filter(|m| m.equipment.armor_kind(ArmorPiece::Helmet).is_some()).count();
        assert!((120..200).contains(&helmets), "10% of adults: {helmets}");
        assert_eq!(MobKind::Piglin.max_health(), 16.0);
    }

    #[test]
    fn dead_piglins_drop_their_pocket_and_sometimes_their_gear() {
        let mut e = Entities::new(12);
        swordsman(&mut e);
        e.mobs[0].nether.as_mut().unwrap().pocket.push(Stack::new(Item::GOLD_NUGGET, 5));
        assert!(e.attack(0, DVec3::X, 100.0).is_some());
        e.drop_loot(MobKind::Piglin, e.mobs[0].pos);
        assert!(e.items.iter().any(|i| i.stack == Stack::new(Item::GOLD_NUGGET, 5)));
        let swords = (0..2000)
            .filter(|_| {
                let mut e = Entities::new(e.rng.next_int(u32::MAX) as u64);
                swordsman(&mut e);
                e.attack(0, DVec3::X, 100.0);
                e.drop_loot_with(MobKind::Piglin, e.mobs[0].pos, 0);
                e.items.iter().any(|i| i.stack.item.as_tool().is_some())
            })
            .count();
        assert!((120..230).contains(&swords), "8.5%: {swords}");
    }

    /// The weapon's wear is `Mob.dropCustomDeathLoot`'s reroll, `max -
    /// nextInt(1 + nextInt(max - 3))`: for a golden sword (32) the mean wear
    /// is 32 - 28/4 = 25 (the old `max/4 + nextInt(max/2 + 1)` averaged 16).
    #[test]
    fn dropped_piglin_weapons_take_the_java_wear() {
        let mut damage = Vec::new();
        let mut e = Entities::new(41);
        while damage.len() < 400 {
            let seed = e.rng.next_int(u32::MAX) as u64;
            let mut one = Entities::new(seed);
            swordsman(&mut one);
            one.attack(0, DVec3::X, 100.0);
            one.drop_loot_with(MobKind::Piglin, one.mobs[0].pos, 3);
            damage.extend(
                one.items.iter().filter(|i| i.stack.item.as_tool().is_some()).map(|i| f64::from(i.stack.damage)),
            );
        }
        let max = f64::from(Item::tool(crate::item::ToolKind::Sword, crate::item::Tier::Gold).durability().unwrap());
        assert!(damage.iter().all(|d| (4.0..=max).contains(d)), "{damage:?}");
        let mean = damage.iter().sum::<f64>() / damage.len() as f64;
        assert!((mean - (max - (max - 4.0) / 4.0)).abs() < 1.5, "{mean}");
    }

    /// A flat Nether floor at y = 33 under one generated bastion.
    struct Remnant(Grid, std::sync::Arc<crate::world::bastion::Bastion>);

    impl crate::physics::BlockSource for Remnant {
        fn block(&self, p: IVec3) -> Option<Block> {
            self.0.block(p)
        }
    }

    impl MobWorld for Remnant {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            None
        }
        fn exposed(&self, _: IVec3) -> bool {
            false
        }
        fn bastions_near(&self, _: IVec3, _: i32) -> Vec<std::sync::Arc<crate::world::bastion::Bastion>> {
            vec![self.1.clone()]
        }
    }

    fn remnant() -> Remnant {
        use crate::world::bastion::{Bastion, Kind};
        let b = Bastion::generate(77, glam::IVec2::new(0, 0), Kind::Housing, crate::world::block::Facing::South);
        Remnant(Grid::flat(34), std::sync::Arc::new(b))
    }

    #[test]
    fn brutes_hit_hard_even_players_in_gold_and_never_spawn_naturally() {
        let world = Grid::flat(10);
        let mut e = Entities::new(3);
        e.spawn(MobKind::PiglinBrute, DVec3::new(0.5, 10.0, 0.5));
        assert_eq!(e.mobs[0].health, 50.0);
        assert_eq!(e.mobs[0].nether_weapon(), Weapon::GoldenAxe);
        let mut gold = player(DVec3::new(3.5, 10.0, 0.5));
        gold.gold_armor = true;
        let events = run(&mut e, &world, &nether(vec![gold]), 4.0);
        let damage = events.iter().find_map(|e| match e {
            EntityEvent::PlayerHit { damage, .. } => Some(*damage),
            _ => None,
        });
        assert_eq!(damage, Some(13.0), "golden axe: 7 + 6");
        assert!(!MobKind::PiglinBrute.spawns_in(Dimension::Nether));
        assert_eq!(xp(MobKind::PiglinBrute, false), Some(20));
        // Gold thrown at a brute stays on the floor.
        let mut e = Entities::new(3);
        e.spawn(MobKind::PiglinBrute, DVec3::new(0.5, 10.0, 0.5));
        let mut rng = Rng::new(2);
        e.items.push(ItemEntity::new(
            Stack::new(Item::GOLD_INGOT, 1),
            DVec3::new(2.5, 10.0, 0.5),
            DVec3::ZERO,
            0.0,
            &mut rng,
        ));
        run(&mut e, &world, &nether(vec![player(DVec3::new(60.0, 10.0, 0.5))]), 4.0);
        assert_eq!(e.items.len(), 1);
        assert!(!e.mobs[0].nether.as_ref().unwrap().is_admiring());
    }

    #[test]
    fn bastions_get_their_residents_once_and_remember_it() {
        let world = remnant();
        let bounds = world.1.bounds;
        let centre = ((bounds.min + bounds.max) / 2).as_dvec3();
        let mut far = player(DVec3::new(centre.x, 34.0, bounds.max.z as f64 + 40.0));
        far.targetable = false;
        let ctx = nether(vec![far]);
        let mut e = Entities::new(8);
        e.update(0.05, &world, &ctx);
        let residents = e.mobs.len();
        assert!(residents >= 10, "a housing bastion is well populated: {residents}");
        let brutes = e.count(MobKind::PiglinBrute);
        assert!(brutes >= 2, "{brutes} brutes");
        for m in &e.mobs {
            assert!(m.persistent && m.nether.as_ref().unwrap().home.is_some());
            assert!(bounds.contains(m.pos.floor().as_ivec3()), "{:?} outside at {:?}", m.kind, m.pos);
            assert!(!m.baby);
        }
        assert!(e.mobs.iter().all(|m| m.kind != MobKind::PiglinBrute || m.nether_weapon() == Weapon::GoldenAxe));
        run(&mut e, &world, &ctx, 3.0);
        assert_eq!(e.mobs.len(), residents, "no second batch");
        // The same bastion rolls the same residents in another world copy.
        let mut again = Entities::new(99);
        again.update(0.05, &world, &ctx);
        assert_eq!(again.mobs.len(), residents);
        // A saved level knows the bastion is done, and keeps its residents.
        let text = e.nether_mobs_to_string();
        let mut loaded = Entities::new(8);
        loaded.load_nether_mobs(&text);
        assert_eq!(loaded.mobs.len(), residents);
        assert!(loaded.mobs.iter().all(|m| m.nether.as_ref().unwrap().home.is_some()));
        run(&mut loaded, &world, &ctx, 2.0);
        assert_eq!(loaded.mobs.len(), residents);
        // No residents in the End, or on Peaceful.
        let mut e = Entities::new(8);
        let end = Ctx { dimension: Dimension::End, ..nether(vec![far]) };
        e.update(0.05, &world, &end);
        e.update_difficulty(0.05, &world, &ctx, crate::simulation::difficulty::Difficulty::Peaceful);
        assert!(e.mobs.is_empty());
    }

    #[test]
    fn template_residents_spawn_at_markers_with_selected_weapons_and_persist_once() {
        use crate::world::{
            bastion::Bastions,
            chunk::{CHUNK_VOLUME, chunk_of, index},
        };
        let bastions = Bastions::new(42);
        let b =
            (-2..=2).flat_map(|z| (-2..=2).map(move |x| glam::IVec2::new(x, z))).find_map(|r| bastions.get(r)).unwrap();
        let mut grid = Grid::flat(-64);
        let lo = chunk_of(b.bounds.min);
        let hi = chunk_of(b.bounds.max);
        for x in lo.x..=hi.x {
            for z in lo.z..=hi.z {
                for y in lo.y..=hi.y {
                    let base = IVec3::new(x, y, z) * 32;
                    let mut blocks = Box::new([Block::AIR; CHUNK_VOLUME]);
                    bastions.paint(&mut blocks, base);
                    for x in 0..32 {
                        for z in 0..32 {
                            for y in 0..32 {
                                grid.set(base + IVec3::new(x, y, z), blocks[index(x as usize, y as usize, z as usize)]);
                            }
                        }
                    }
                }
            }
        }
        let world = Remnant(grid, b.clone());
        let ctx = nether(vec![player(((b.bounds.min + b.bounds.max) / 2).as_dvec3())]);
        let mut e = Entities::new(8);
        e.populate_bastions(1.0, &world, &ctx);
        let residents = b.template_residents.as_ref().unwrap();
        assert!(!residents.is_empty());
        assert_eq!(e.mobs.len(), residents.len());
        for r in residents {
            let m = e.mobs.iter().find(|m| m.pos.floor().as_ivec3() == r.at).unwrap();
            assert_eq!(m.kind, r.kind);
            assert_eq!(m.nether_weapon(), r.weapon);
            assert!(m.persistent);
        }
        let saved = e.nether_mobs_to_string();
        let mut loaded = Entities::new(9);
        loaded.load_nether_mobs(&saved);
        loaded.populate_bastions(2.0, &world, &ctx);
        assert_eq!(loaded.mobs.len(), residents.len());
        loaded.mobs.clear();
        loaded.populate_bastions(2.0, &world, &ctx);
        assert!(loaded.mobs.is_empty(), "dead residents do not regenerate");
    }

    #[test]
    fn residents_wander_back_home() {
        let world = Grid::flat(10);
        let mut e = Entities::new(4);
        e.spawn(MobKind::PiglinBrute, DVec3::new(20.5, 10.0, 0.5));
        e.mobs[0].nether.as_mut().unwrap().home = Some(DVec3::new(0.5, 10.0, 0.5));
        let mut away = player(DVec3::new(60.0, 10.0, 0.5));
        away.targetable = false;
        // v1.2 Track 3: walkers move at Java's ground speed, so the stroll
        // takes longer than the game's older eased walk did.
        let c = nether(vec![away]);
        let mut track = Vec::new();
        for _ in 0..30 {
            run(&mut e, &world, &c, 1.0);
            track.push(e.mobs[0].pos.x);
        }
        assert!(track.iter().any(|&x| x < 13.0), "walked home: {track:?}");
    }

    fn hoglin_at(e: &mut Entities, x: f64, baby: bool) -> usize {
        e.mobs.push(Mob::new(MobKind::Hoglin, DVec3::new(x, 10.0, 0.5), 0.0));
        let i = e.mobs.len() - 1;
        e.mobs[i].baby = baby;
        i
    }

    #[test]
    fn hoglins_charge_players_and_toss_them() {
        let world = Grid::flat(10);
        let mut e = Entities::new(5);
        hoglin_at(&mut e, 0.5, false);
        assert_eq!(e.mobs[0].health, 40.0);
        let mut gold = player(DVec3::new(3.5, 10.0, 0.5));
        gold.gold_armor = true;
        let events = run(&mut e, &world, &nether(vec![gold]), 7.0);
        let blows: Vec<(f32, f32)> = events
            .iter()
            .filter_map(|e| match e {
                EntityEvent::PlayerHit { damage, knockback, .. } => Some((*damage, knockback.y)),
                _ => None,
            })
            .collect();
        assert!((3..=4).contains(&blows.len()), "one charge every two seconds: {blows:?}");
        assert!(blows.iter().all(|&(d, _)| (3.0..=8.0).contains(&d)), "{blows:?}");
        assert!(blows.iter().all(|&(_, up)| up >= 5.0), "thrown upward: {blows:?}");
        // Babies nip for half a heart and don't toss.
        let mut e = Entities::new(5);
        hoglin_at(&mut e, 0.5, true);
        let events = run(&mut e, &world, &nether(vec![player(DVec3::new(2.0, 10.0, 0.5))]), 3.0);
        assert!(events.iter().any(|e| matches!(e, EntityEvent::PlayerHit { damage, .. } if *damage == 0.5)));
        // Knockback resistance: a hoglin barely budges.
        let mut e = Entities::new(5);
        hoglin_at(&mut e, 0.5, false);
        e.mobs.push(Mob::new(MobKind::Pig, DVec3::new(9.5, 10.0, 0.5), 0.0));
        e.attack(0, DVec3::X, 1.0);
        e.attack(1, DVec3::X, 1.0);
        assert!((e.mobs[0].vel.x - e.mobs[1].vel.x * 0.4).abs() < 1e-6);
    }

    #[test]
    fn hoglins_shun_portals_and_outnumbering_piglins() {
        assert!(is_hoglin_repellent(Block::NETHER_PORTAL) && !is_hoglin_repellent(Block::STONE));
        assert!(is_hoglin_repellent(crate::world::nether_biome_blocks::WARPED_FUNGUS));
        let mut world = Grid::flat(10);
        world.set(IVec3::new(-3, 10, 0), Block::NETHER_PORTAL);
        let mut e = Entities::new(6);
        hoglin_at(&mut e, 0.5, false);
        let events = run(&mut e, &world, &nether(vec![player(DVec3::new(3.5, 10.0, 0.5))]), 4.0);
        assert_eq!(hits(&events), 0, "pacified by the portal");
        assert!(e.mobs[0].pos.x > 1.5, "backed away from it: {}", e.mobs[0].pos.x);

        let world = Grid::flat(10);
        let mut e = Entities::new(6);
        hoglin_at(&mut e, 0.5, false);
        for z in [3.0, 5.0] {
            e.mobs.push(Mob::new(MobKind::Piglin, DVec3::new(4.5, 10.0, z), 0.0));
        }
        let mut gold = player(DVec3::new(30.0, 10.0, 0.5));
        gold.gold_armor = true;
        run(&mut e, &world, &nether(vec![gold]), 3.0);
        assert!(e.mobs[0].pos.x < 0.0, "ran from two piglins: {}", e.mobs[0].pos.x);
    }

    #[test]
    fn attacks_track_moving_targets_between_scans_and_clear_invalid_ones() {
        use crate::entity::mob::brain_walk::WalkTo;
        let w = Grid::flat(10);
        let mut e = Entities::new(19);
        let i = swordsman(&mut e);
        e.mobs[i].set_nether_weapon(Weapon::Crossbow);
        e.mobs[i].on_ground = true;
        let mut c = nether(vec![player(DVec3::new(10.5, 10., 0.5))]);
        e.update(0.05, &w, &c);
        assert!(matches!(e.mobs[i].walking.walk.map(|w| w.to), Some(WalkTo::Player(_))));
        c.players[0].pos.z += 4.;
        e.nether_sense(0.05, &w, &c);
        assert!(matches!(e.mobs[i].nether.as_ref().unwrap().goal,
            Goal::Attack { pos, .. } if pos == c.players[0].pos));
        c.players[0].spectator = true;
        e.update(0.05, &w, &c);
        assert_eq!(e.mobs[i].nether.as_ref().unwrap().goal, Goal::None);
        assert!(!matches!(e.mobs[i].walking.walk.map(|w| w.to), Some(WalkTo::Player(_))));

        e.spawn(MobKind::WitherSkeleton, DVec3::new(4.5, 10., 0.5));
        e.nether_sense(1., &w, &c);
        let uid = e.mobs[1].uid;
        let foe = Foe::Mob(uid);
        assert_eq!(e.mobs[i].nether.as_ref().unwrap().foe_eye, e.mobs[1].eye_height());
        e.mobs[1].pos.z += 2.;
        e.nether_sense(0.05, &w, &c);
        assert_eq!(e.mobs[i].nether.as_ref().unwrap().goal, Goal::Attack { foe, pos: e.mobs[1].pos });
        e.mobs.pop();
        e.nether_sense(0.05, &w, &c);
        let n = e.mobs[i].nether.as_ref().unwrap();
        assert_eq!(n.goal, Goal::None);
        assert_eq!(n.celebrate_left, 0.0);
    }

    #[test]
    fn zoglin_selects_among_visible_targets_before_comparing_distance() {
        let mut w = Grid::flat(10);
        let mut e = Entities::new(19);
        let at = DVec3::new(0.5, 10., 0.5);
        e.spawn(MobKind::Zoglin, at);
        e.spawn(MobKind::Cow, at + DVec3::Z * 3.);
        e.spawn(MobKind::Ghast, at + DVec3::X * 2.);
        e.spawn(MobKind::Pig, at - DVec3::X * 5.);
        for y in 10..=12 {
            w.set(IVec3::new(0, y, 2), Block::STONE);
        }
        let c = nether(vec![player(at - DVec3::Z * 7.)]);
        e.mobs[3].effects.add(crate::simulation::effects::Effect::Invisibility, 0, 40);
        e.nether_sense(0.05, &w, &c);
        assert!(matches!(e.mobs[0].nether.as_ref().unwrap().goal, Goal::Attack { foe: Foe::Player(_), .. }));
        e.mobs[3].effects.clear();
        e.mobs[0].nether.as_mut().unwrap().sense_timer = 0.;
        e.nether_sense(0.05, &w, &c);
        assert_eq!(
            e.mobs[0].nether.as_ref().unwrap().goal,
            Goal::Attack { foe: Foe::Mob(e.mobs[3].uid), pos: e.mobs[3].pos }
        );
        e.mobs[3].simulation_active = false;
        e.nether_sense(0.05, &w, &c);
        assert_eq!(
            e.mobs[0].nether.as_ref().unwrap().goal,
            Goal::Attack { foe: Foe::Player(PlayerId::HOST), pos: c.players[0].pos }
        );
    }

    #[test]
    fn piglins_flee_the_nearest_visible_zombified_mob_and_track_it_outside_the_trigger() {
        let mut w = Grid::flat(10);
        let mut e = Entities::new(31);
        let i = swordsman(&mut e);
        let at = e.mobs[i].pos;
        e.spawn(MobKind::ZombifiedPiglin, at + DVec3::Z * 3.);
        e.spawn(MobKind::Zoglin, at + DVec3::X * 6.);
        for y in 10..=12 {
            w.set(IVec3::new(0, y, 2), Block::STONE);
        }
        let c = nether(vec![]);
        e.nether_sense(0.05, &w, &c);
        assert_eq!(e.mobs[i].nether.as_ref().unwrap().goal, Goal::None);
        e.mobs[2].pos.x -= 0.01;
        e.nether_sense(1., &w, &c);
        let foe = Foe::Mob(e.mobs[2].uid);
        let n = e.mobs[i].nether.as_ref().unwrap();
        assert_eq!(n.goal, Goal::Flee(Flee::Threat(foe, e.mobs[2].pos)));
        assert!((5.0..=7.0).contains(&n.flee_left));
        e.mobs[2].pos.x += 3.;
        e.nether_sense(0.05, &w, &c);
        assert_eq!(e.mobs[i].nether.as_ref().unwrap().goal, Goal::Flee(Flee::Threat(foe, e.mobs[2].pos)));
        e.mobs.pop();
        e.nether_sense(0.05, &w, &c);
        assert_eq!(e.mobs[i].nether.as_ref().unwrap().goal, Goal::None);
    }

    #[test]
    fn repellents_use_manhattan_order_and_hoglin_pacification_expires() {
        use crate::world::block::Facing;
        use crate::world::utilities::{Campfire, campfire};
        let mut w = Grid::flat(10);
        let at = IVec3::new(0, 10, 0);
        let c = nether(vec![]);
        let fire = |lit| campfire(Campfire { soul: true, lit, wet: false, signal: false, facing: Facing::North });
        w.set(at + IVec3::X, fire(false));
        w.set(at + IVec3::new(2, 0, 2), crate::world::nether_biome_blocks::SOUL_TORCH);
        w.set(at + IVec3::X * 3, fire(true));
        let mut e = Entities::new(8);
        let p = swordsman(&mut e);
        e.nether_sense(0.05, &w, &c);
        assert_eq!(e.mobs[p].nether.as_ref().unwrap().goal, Goal::Flee(Flee::Repellent(DVec3::new(3.5, 10., 0.5))));
        let mut e = Entities::new(8);
        let h = hoglin_at(&mut e, 0.5, false);
        w.set(at - IVec3::X * 3, Block::NETHER_PORTAL);
        e.update(0.05, &w, &c);
        assert!(e.mobs[h].nether.as_ref().unwrap().pacified > 9.0);
        for _ in 0..40 {
            e.update(0.05, &w, &c);
        }
        assert!(e.mobs[h].nether.as_ref().unwrap().pacified < 8.0, "sensing it again does not restart the timer");
        w.set(at - IVec3::X * 3, Block::AIR);
        for _ in 0..240 {
            e.update(0.05, &w, &c);
        }
        assert_eq!(e.mobs[h].nether.as_ref().unwrap().pacified, 0.0);
    }

    #[test]
    fn fleeing_hoglins_walk_a_target_away_and_finish_it() {
        // v1.12 Track 5 (MOB-02a): `SetWalkTargetAwayFrom` sets a walk
        // target (the repellent's at 1.0) that `MoveToTargetSink` walks,
        // and the walk goes on once the flee ends.
        use crate::entity::mob::brain_walk::WalkTo;
        let mut world = Grid::flat(10);
        world.set(IVec3::new(-3, 10, 0), Block::NETHER_PORTAL);
        let mut e = Entities::new(6);
        hoglin_at(&mut e, 0.5, false);
        let ctx = nether(vec![player(DVec3::new(3.5, 10.0, 0.5))]);
        let mut walk = None;
        for _ in 0..40 {
            e.update(0.05, &world, &ctx);
            walk = walk.or(e.mobs[0].walking.walk);
        }
        let w = walk.expect("a walk target away from the portal");
        let WalkTo::Point(p) = w.to else { panic!("a point: {w:?}") };
        assert!(p.x > 0.5, "away from the portal: {p:?}");
        assert_eq!(w.speed, 1.0, "the repellent's speed");

        world.set(IVec3::new(-3, 10, 0), Block::AIR);
        let to = DVec3::new(12.5, 10.0, 0.5);
        e.mobs[0].walking.walk =
            Some(crate::entity::mob::brain_walk::Walk { to: WalkTo::Point(to), speed: 1.0, close: 0 });
        e.mobs[0].nether.as_mut().unwrap().goal = Goal::None;
        let start = e.mobs[0].pos.x;
        for _ in 0..20 {
            e.update(0.05, &world, &ctx);
        }
        assert!(e.mobs[0].pos.x > start + 1.0, "walked on: {} from {start}", e.mobs[0].pos.x);
    }

    #[test]
    fn adult_hoglins_retreat_on_their_own_strike_and_only_call_visible_adults() {
        use crate::entity::mob::brain_walk::{Walk, WalkTo};
        let mut w = Grid::flat(10);
        let mut e = Entities::new(23);
        let c = nether(vec![]);
        let sender = hoglin_at(&mut e, 0.5, false);
        let peer = hoglin_at(&mut e, -2.5, false);
        let hidden = hoglin_at(&mut e, 0.5, false);
        e.mobs[hidden].pos.z -= 4.0;
        let baby = hoglin_at(&mut e, -4.5, true);
        for y in 10..=12 {
            w.set(IVec3::new(0, y, -2), Block::STONE);
        }
        let piglin = e.mobs.len();
        for x in [2., 4., 6.] {
            let i = swordsman(&mut e);
            e.mobs[i].pos.x = x;
            e.mobs[i].nether.as_mut().unwrap().cannot_hunt = true;
        }
        e.nether_sense(0.05, &w, &c);
        let attacker = e.mobs[sender].uid;
        let target = e.mobs[piglin].uid;
        let foe = Foe::Mob(target);
        e.nether_hurt(sender, foe);
        let n = e.mobs[sender].nether.as_ref().unwrap();
        assert_eq!(n.foe, Some(foe));
        assert_eq!(n.flee_from, None, "the hurt alone starts a fight");
        assert_eq!(e.mobs[peer].nether.as_ref().unwrap().foe, Some(foe));
        assert_eq!(e.mobs[hidden].nether.as_ref().unwrap().foe, None);
        let pos = e.mobs[piglin].pos;
        e.mobs[sender].set_walk(Some(Walk { to: WalkTo::Point(pos), speed: 1.0, close: 0 }));
        let closer = Foe::Player(PlayerId::HOST);
        let at = e.mobs[peer].pos + DVec3::Z;
        e.mobs[peer].nether.as_mut().unwrap().goal = Goal::Attack { foe: closer, pos: at };
        e.resolve_mob_hits(&mut vec![EntityEvent::MobHit {
            attacker,
            target,
            damage: 1.0,
            knockback: DVec3::ZERO,
            melee: true,
        }]);
        for (i, expected) in [(sender, Some(foe)), (peer, Some(closer)), (hidden, None), (baby, None)] {
            let n = e.mobs[i].nether.as_ref().unwrap();
            assert_eq!(n.flee_from, expected, "hoglin {i}");
            if expected.is_some() {
                assert!(n.foe.is_none() && !e.mobs[i].walk_pending());
                assert!((5.0..=20.0).contains(&n.flee_left));
            }
        }
        e.nether_sense(0.05, &w, &c);
        assert!(matches!(e.mobs[sender].nether.as_ref().unwrap().goal, Goal::Flee(Flee::Threat(f, _)) if f == foe));
        e.mobs.pop();
        e.nether_sense(1., &w, &c);
        assert_eq!(e.mobs[sender].nether.as_ref().unwrap().flee_left, 0.0, "equal numbers");
    }

    #[test]
    fn brutes_count_for_piglins_but_only_ordinary_adults_join_a_retreat() {
        let w = Grid::flat(10);
        let c = nether(vec![]);
        let mut e = Entities::new(15);
        let piglin = swordsman(&mut e);
        let peer = swordsman(&mut e);
        e.mobs[peer].pos.z += 2.;
        for m in &mut e.mobs {
            m.nether.as_mut().unwrap().cannot_hunt = true;
        }
        let brute = e.mobs.len();
        e.spawn(MobKind::PiglinBrute, DVec3::new(0.5, 10., 4.5));
        let attacker = e.mobs.len();
        for x in [1.5, 3., 4.5] {
            hoglin_at(&mut e, x, false);
        }
        e.nether_sense(0.05, &w, &c);
        let foe = Foe::Mob(e.mobs[attacker].uid);
        e.nether_hurt(piglin, foe);
        assert_eq!(e.mobs[piglin].nether.as_ref().unwrap().foe, Some(foe), "three against three");
        hoglin_at(&mut e, 6., false);
        e.nether_sense(1., &w, &c);
        e.nether_hurt(piglin, foe);
        for i in [piglin, peer] {
            let n = e.mobs[i].nether.as_ref().unwrap();
            assert_eq!(n.flee_from, Some(foe));
            assert!(n.foe.is_none());
            assert!((30.0..=120.0).contains(&n.hunt_cooldown));
        }
        assert_eq!(e.mobs[brute].nether.as_ref().unwrap().flee_from, None);
    }

    #[test]
    fn hit_hoglins_rally_the_herd_and_babies_run() {
        let world = Grid::flat(10);
        let mut far = player(DVec3::new(40.0, 10.0, 0.5));
        far.targetable = true;
        let ctx = nether(vec![far]);
        let mut e = Entities::new(7);
        let a = hoglin_at(&mut e, 0.5, false);
        let b = hoglin_at(&mut e, 6.5, false);
        let c = hoglin_at(&mut e, -6.5, true);
        e.update(0.05, &world, &ctx);
        e.attack(a, DVec3::X, 1.0);
        assert_eq!(e.mobs[a].nether.as_ref().unwrap().foe, Some(Foe::Player(PlayerId::HOST)));
        assert_eq!(e.mobs[b].nether.as_ref().unwrap().foe, Some(Foe::Player(PlayerId::HOST)));
        assert_eq!(e.mobs[c].nether.as_ref().unwrap().foe, None, "babies aren't rallied");
        e.attack(c, DVec3::X, 1.0);
        assert!((5.0..=20.0).contains(&e.mobs[c].nether.as_ref().unwrap().flee_left));
    }

    #[test]
    fn piglins_celebrate_where_their_target_fell_and_hoglin_kills_may_start_a_dance() {
        let world = Grid::flat(10);
        let mut far = player(DVec3::new(60.0, 10.0, 0.5));
        far.targetable = false;
        let ctx = nether(vec![far]);
        let mut dances = 0;
        for seed in 0..60 {
            let mut e = Entities::new(seed);
            let piglin = swordsman(&mut e);
            e.spawn(MobKind::Hoglin, DVec3::new(8.5, 10.0, 0.5));
            let prey = e.mobs.len() - 1;
            e.ensure_mob_ids();
            let uid = e.mobs[prey].uid;
            e.mobs[piglin].nether.as_mut().unwrap().anger(Foe::Mob(uid));
            e.nether_sense(0.0, &world, &ctx);
            assert!(matches!(e.mobs[piglin].nether.as_ref().unwrap().goal, Goal::Attack { .. }));
            e.mobs[piglin].nether.as_mut().unwrap().sense_timer = 0.0;
            e.nether_sense(0.0, &world, &ctx);
            // The hoglin dies; the next look finds the target gone.
            e.mobs[prey].health = 0.0;
            e.mobs[prey].dying = Some(0.0);
            e.mobs[piglin].nether.as_mut().unwrap().sense_timer = 0.0;
            e.nether_sense(0.0, &world, &ctx);
            let n = e.mobs[piglin].nether.as_ref().unwrap();
            assert_eq!(n.celebrate_left, 15.0);
            assert!(n.celebrate_at.distance(DVec3::new(8.5, 10.0, 0.5)) < 1.0);
            assert!(matches!(n.goal, Goal::Walk(_)), "walks to the spot where it fell");
            dances += n.dancing as u32;
            // Being hurt by anything but another piglin ends the party.
            let mut hurt = e;
            hurt.nether_hurt(piglin, Foe::Player(PlayerId::HOST));
            let n = hurt.mobs[piglin].nether.as_ref().unwrap();
            assert!(n.celebrate_left == 0.0 && !n.dancing);
        }
        assert!((1..=20).contains(&dances), "about one hoglin kill in ten starts a dance: {dances}/60");
    }

    #[test]
    fn hoglins_become_zoglins_that_attack_anything() {
        let world = Grid::flat(10);
        let mut far = player(DVec3::new(60.0, 10.0, 0.5));
        far.targetable = false;
        let overworld = Ctx { dimension: Dimension::Overworld, ..nether(vec![far]) };
        let mut e = Entities::new(8);
        hoglin_at(&mut e, 0.5, false);
        run(&mut e, &world, &overworld, 15.2);
        assert_eq!(e.mobs[0].kind, MobKind::Zoglin);
        assert!(MobKind::Zoglin.fire_immune() && !MobKind::Hoglin.fire_immune());
        assert_eq!(MobKind::Zoglin.creature(), crate::enchant::Creature::Undead);
        e.mobs.push(Mob::new(MobKind::Cow, DVec3::new(3.5, 10.0, 0.5), 0.0));
        e.mobs.push(Mob::new(MobKind::Creeper, DVec3::new(-2.5, 10.0, 0.5), 0.0));
        run(&mut e, &world, &overworld, 4.0);
        // Gored, or gored to death and gone once its death animation ended.
        let cow = e.mobs.iter().find(|m| m.kind == MobKind::Cow);
        assert!(cow.is_none_or(|cow| cow.health < MobKind::Cow.max_health()), "the cow was gored");
        let creeper = e.mobs.iter().find(|m| m.kind == MobKind::Creeper).unwrap();
        assert_eq!(creeper.health, MobKind::Creeper.max_health(), "creepers are left alone");
    }

    #[test]
    fn zoglins_target_mobs_anywhere_in_the_sensor_box_not_just_four_blocks_up() {
        let world = Grid::flat(10);
        let mut far = player(DVec3::new(60.0, 10.0, 0.5));
        far.targetable = false;
        let ctx = Ctx { dimension: Dimension::Overworld, ..nether(vec![far]) };
        let mut e = Entities::new(8);
        e.mobs.push(Mob::new(MobKind::Zoglin, DVec3::new(0.5, 10.0, 0.5), 0.0));
        for (x, y) in [(2.5, 18.0), (2.5, 30.0)] {
            e.mobs.push(Mob::new(MobKind::Cow, DVec3::new(x, y, 0.5), 0.0));
        }
        e.nether_sense(0.0, &world, &ctx);
        let uid = e.mobs[1].uid;
        // Eight blocks above is inside the 16-block follow range.
        assert!(matches!(
            e.mobs[0].nether.as_ref().unwrap().goal,
            Goal::Attack { foe: Foe::Mob(id), .. } if id == uid
        ));
        e.mobs.remove(1);
        e.nether_sense(1.0, &world, &ctx);
        assert_eq!(e.mobs[0].nether.as_ref().unwrap().goal, Goal::None, "twenty blocks up is out of range");
    }

    #[test]
    fn piglins_hunt_adult_hoglins_but_not_babies_or_stable_ones() {
        let world = Grid::flat(10);
        let mut gold = player(DVec3::new(40.0, 10.0, 0.5));
        gold.gold_armor = true;
        let ctx = nether(vec![gold]);
        let mut e = Entities::new(9);
        let hunter = swordsman(&mut e);
        let friend = swordsman(&mut e);
        e.mobs[friend].pos.z = 4.0;
        let prey = hoglin_at(&mut e, 6.5, false);
        run(&mut e, &world, &ctx, 1.0);
        let uid = e.mobs[prey].uid;
        assert_eq!(e.mobs[hunter].nether.as_ref().unwrap().foe, Some(Foe::Mob(uid)));
        assert_eq!(e.mobs[friend].nether.as_ref().unwrap().foe, Some(Foe::Mob(uid)), "joins the hunt");
        assert!(
            e.mobs
                .iter()
                .filter(|m| m.kind == MobKind::Piglin)
                .all(|m| m.nether.as_ref().unwrap().hunt_cooldown >= 29.0)
        );

        let mut baby_only = Entities::new(9);
        let hunter = swordsman(&mut baby_only);
        let baby = hoglin_at(&mut baby_only, 6.5, true);
        run(&mut baby_only, &world, &ctx, 2.0);
        assert_eq!(baby_only.mobs[hunter].nether.as_ref().unwrap().foe, None);
        assert_eq!(baby_only.mobs[baby].health, 40.0);

        let mut e = Entities::new(9);
        let hunter = swordsman(&mut e);
        let prey = hoglin_at(&mut e, 6.5, false);
        e.mobs[prey].nether.as_mut().unwrap().cannot_hunt = true;
        run(&mut e, &world, &ctx, 2.0);
        assert_eq!(e.mobs[hunter].nether.as_ref().unwrap().foe, None);
        assert_eq!(e.mobs[prey].health, 40.0);
    }

    #[test]
    fn piglin_hoglin_hunts_and_wither_skeleton_targets_need_a_sight_line() {
        let mut world = Grid::flat(10);
        let mut gold = player(DVec3::new(40.0, 10.0, 0.5));
        gold.gold_armor = true;
        let ctx = nether(vec![gold]);
        let mut e = Entities::new(9);
        let hunter = swordsman(&mut e);
        // A stone wall between the piglin (x 0.5) and prey (x 6.5).
        for y in 10..14 {
            for z in -2..=3 {
                world.set(IVec3::new(3, y, z), Block::STONE);
            }
        }
        let prey = hoglin_at(&mut e, 6.5, false);
        run(&mut e, &world, &ctx, 1.0);
        assert_eq!(e.mobs[hunter].nether.as_ref().unwrap().foe, None, "walled-off hoglin is not hunted");
        let skeleton = {
            e.mobs.push(Mob::new(MobKind::WitherSkeleton, DVec3::new(6.5, 10.0, 0.5), 0.0));
            e.mobs.len() - 1
        };
        e.nether_sense(1.0, &world, &ctx);
        assert_ne!(
            e.mobs[hunter].nether.as_ref().unwrap().goal,
            Goal::Attack { foe: Foe::Mob(e.mobs[skeleton].uid), pos: e.mobs[skeleton].pos },
            "walled-off wither skeleton is not targeted"
        );
        let open = Grid::flat(10);
        e.nether_sense(1.0, &open, &ctx);
        let uid = e.mobs[skeleton].uid;
        assert!(
            matches!(e.mobs[hunter].nether.as_ref().unwrap().goal, Goal::Attack { foe: Foe::Mob(u), .. } if u == uid || u == e.mobs[prey].uid)
        );
    }

    #[test]
    fn hoglin_loot_experience_and_spawn_rules() {
        let mut rng = Rng::new(3);
        for _ in 0..200 {
            for (item, n) in MobKind::Hoglin.drops(&mut rng, 0) {
                match item {
                    Item::RAW_PORKCHOP => assert!((2..=4).contains(&n)),
                    Item::LEATHER => assert_eq!(n, 1),
                    other => panic!("{other:?}"),
                }
            }
            assert!(
                MobKind::Zoglin
                    .drops(&mut rng, 0)
                    .iter()
                    .all(|&(i, n)| i == Item::ROTTEN_FLESH && (1..=3).contains(&n))
            );
        }
        assert_eq!(
            (xp(MobKind::Hoglin, false), xp(MobKind::Hoglin, true), xp(MobKind::Zoglin, false)),
            (Some(5), Some(3), Some(5))
        );
        let mut e = Entities::new(4);
        let baby = hoglin_at(&mut e, 0.5, true);
        e.attack(baby, DVec3::X, 100.0);
        e.drop_loot(MobKind::Hoglin, e.mobs[baby].pos);
        assert!(e.items.is_empty(), "baby hoglins drop nothing");
        let mut e = Entities::new(4);
        hoglin_at(&mut e, 0.5, false);
        e.mobs[0].burning = true;
        e.attack(0, DVec3::X, 100.0);
        e.drop_loot_with_fire(MobKind::Hoglin, e.mobs[0].pos, 0, true, true);
        assert!(e.items.iter().any(|i| i.stack.item == Item::COOKED_PORKCHOP));
        assert_eq!(breeding_item(MobKind::Hoglin), Some("crimson fungus"));
        let mut e = Entities::new(5);
        let babies = (0..1000)
            .filter(|_| {
                e.spawn(MobKind::Hoglin, DVec3::ZERO);
                e.mobs.last().unwrap().baby
            })
            .count();
        assert!((150..250).contains(&babies), "{babies}");
    }

    #[test]
    fn bastion_stables_pen_hoglins_that_cannot_be_hunted() {
        use crate::world::bastion::{Bastion, Kind};
        let b = Bastion::generate(5, glam::IVec2::new(0, 0), Kind::Stables, crate::world::block::Facing::East);
        let world = Remnant(Grid::flat(34), std::sync::Arc::new(b));
        let mut far = player(DVec3::new(0.0, 34.0, -60.0));
        far.targetable = false;
        let mut e = Entities::new(8);
        e.update(0.05, &world, &nether(vec![far]));
        let hoglins: Vec<_> = e.mobs.iter().filter(|m| m.kind == MobKind::Hoglin).collect();
        assert!(hoglins.len() >= 2, "{}", hoglins.len());
        assert!(hoglins.iter().all(|m| m.nether.as_ref().unwrap().cannot_hunt && m.persistent));
    }

    /// Stone floor at y < 10 with a lava lake (its surface at y = 9) over
    /// x, z in -6..=6, and dry land around it.
    fn lava_lake() -> Grid {
        let mut world = Grid::flat(10);
        for x in -6..=6 {
            for z in -6..=6 {
                world.set(IVec3::new(x, 9, z), Block::LAVA);
                world.set(IVec3::new(x, 8, z), Block::LAVA);
            }
        }
        world
    }

    fn strider_at(e: &mut Entities, pos: DVec3) -> usize {
        e.mobs.push(Mob::new(MobKind::Strider, pos, 0.0));
        e.mobs.len() - 1
    }

    #[test]
    fn striders_walk_on_lava_and_rise_out_of_it() {
        let world = lava_lake();
        let ctx = nether(vec![player(DVec3::new(60.0, 10.0, 0.5))]);
        let mut e = Entities::new(3);
        strider_at(&mut e, DVec3::new(0.5, 10.0, 0.5));
        strider_at(&mut e, DVec3::new(2.5, 8.2, 2.5));
        run(&mut e, &world, &ctx, 20.0);
        for m in &e.mobs {
            // Java's `STABLE_SHAPE`: half a block up the top lava source.
            assert!((m.pos.y - 9.5).abs() < 1e-6, "standing in the surface: {}", m.pos.y);
            assert!(m.pos.x.abs() < 7.0 && m.pos.z.abs() < 7.0, "stays on the lake: {:?}", m.pos);
            assert_eq!(m.health, 20.0, "lava doesn't hurt a strider");
            assert!(!m.nether.as_ref().unwrap().cold);
            assert!(!m.burning);
        }
    }

    #[test]
    fn cold_striders_shiver_slow_down_and_head_for_lava() {
        let world = lava_lake();
        let ctx = nether(vec![player(DVec3::new(60.0, 10.0, 0.5))]);
        let mut e = Entities::new(4);
        let i = strider_at(&mut e, DVec3::new(11.5, 10.0, 0.5));
        e.update(0.05, &world, &ctx);
        assert!(e.mobs[i].nether.as_ref().unwrap().cold);

        run(&mut e, &world, &ctx, 15.0);
        assert!(!e.mobs[i].nether.as_ref().unwrap().cold, "found the lake: {:?}", e.mobs[i].pos);
        // Water and rain hurt them.
        let mut wet = Grid::flat(10);
        wet.set(IVec3::new(0, 10, 0), Block::WATER);
        let mut e = Entities::new(4);
        strider_at(&mut e, DVec3::new(0.5, 10.0, 0.5));
        run(&mut e, &wet, &ctx, 1.0);
        assert!(e.mobs[0].health < 20.0);
        assert!(MobKind::Strider.fire_immune() && !MobKind::Strider.is_hostile());
    }

    #[test]
    fn cold_striders_walk_a_path_round_a_wall_to_the_lava() {
        // Java's `StriderGoToLavaGoal` walks a path: a wall between the
        // strider and the lake (which straight steering pressed against).
        let mut world = lava_lake();
        for z in -2..=2 {
            for y in 10..13 {
                world.set(IVec3::new(9, y, z), Block::STONE);
            }
        }
        let ctx = nether(vec![player(DVec3::new(60.0, 10.0, 0.5))]);
        let mut e = Entities::new(5);
        let i = strider_at(&mut e, DVec3::new(11.5, 10.0, 0.5));
        let mut reached = None;
        for tick in 0..400 {
            e.update(0.05, &world, &ctx);
            if !e.mobs[i].nether.as_ref().unwrap().cold {
                reached = Some(tick);
                break;
            }
        }
        let m = &e.mobs[i];
        assert!(reached.is_some(), "stuck behind the wall at {:?}", m.pos);
        assert!(m.pos.x < 7.0, "on the lake: {:?}", m.pos);
        // Once in lava it never strolls back onto land.
        run(&mut e, &world, &ctx, 30.0);
        let m = &e.mobs[i];
        assert!(!m.nether.as_ref().unwrap().cold && m.pos.x.abs() < 7.0 && m.pos.z.abs() < 7.0, "{:?}", m.pos);
        // In the lava, or at its edge with the box resting on the shore.
        assert!((m.pos.y - 9.5).abs() < 1e-6 || (m.pos.y - 10.0).abs() < 1e-3, "{}", m.pos.y);
    }

    #[test]
    fn the_lava_goal_has_no_give_up_timer() {
        // Java's `StriderGoToLavaGoal.canContinueToUse` checks only lava and
        // the target, not `MoveToBlockGoal`'s 1200-tick give-up. Lava ringed
        // by a wall is a valid target the strider can't reach.
        let mut world = Grid::flat(10);
        world.set(IVec3::new(0, 9, 0), Block::LAVA);
        for x in -1..=1 {
            for z in -1..=1 {
                if (x, z) != (0, 0) {
                    for y in 10..13 {
                        world.set(IVec3::new(x, y, z), Block::STONE);
                    }
                }
            }
        }
        let ctx = nether(vec![player(DVec3::new(60.0, 10.0, 0.5))]);
        let mut e = Entities::new(6);
        let i = strider_at(&mut e, DVec3::new(5.5, 10.0, 0.5));
        for _ in 0..1300 {
            e.update(0.05, &world, &ctx);
        }
        let n = e.mobs[i].nether.as_ref().unwrap();
        assert!(n.cold);
        let goal = n.lava_goal.expect("still heading for the lava");
        assert_eq!(goal.target, IVec3::new(0, 9, 0));
        assert!(goal.try_ticks > 1200, "{}", goal.try_ticks);
    }

    #[test]
    fn striders_spawn_on_lava_seas_and_drop_string() {
        let mut world = Grid::flat(20);
        let sea = crate::world::nether::LAVA_SEA;
        for y in 20..=sea {
            world.set(IVec3::new(3, y, 4), Block::LAVA);
        }
        assert_eq!(lava_spot(&world, 3, 4), Some(DVec3::new(3.5, sea as f64 + 0.5, 4.5)));
        assert_eq!(lava_spot(&world, 0, 0), None, "no lava, no strider");
        world.set(IVec3::new(3, sea + 1, 4), Block::STONE);
        assert_eq!(lava_spot(&world, 3, 4), None, "needs open air above the lava");
        assert!(MobKind::Strider.spawns_in(Dimension::Nether) && !MobKind::Strider.spawns_in(Dimension::Overworld));
        let mut rng = Rng::new(6);
        for _ in 0..100 {
            let drops = MobKind::Strider.drops(&mut rng, 0);
            assert!(drops.iter().all(|&(i, n)| i == Item::STRING && (2..=5).contains(&n)), "{drops:?}");
        }
        assert_eq!(xp(MobKind::Strider, true), Some(0));
        assert_eq!(xp(MobKind::Strider, false), None, "adults give the usual 1-3");
        assert_eq!(breeding_item(MobKind::Strider), Some("warped fungus"));
    }

    #[test]
    fn crying_obsidian_is_bartered_and_behaves_like_javas() {
        use crate::item::{Tier, ToolKind};
        let crying = Block::CRYING_OBSIDIAN;
        assert_eq!(Item::from_name("crying obsidian"), Some(Item::from_block(crying)));
        assert_eq!((crying.hardness(), crying.emission()), (50.0, 10));
        assert!(!crate::mining::can_harvest(crying, Some(Item::tool(ToolKind::Pickaxe, Tier::Iron))));
        assert!(crate::mining::can_harvest(crying, Some(Item::tool(ToolKind::Pickaxe, Tier::Diamond))));
        assert!(Block::creative_palette().any(|b| b == crying));
        assert!(BARTERING.contains(&(Barter::Item(Item::from_block(crying)), 40, 1, 3)));
    }
}
