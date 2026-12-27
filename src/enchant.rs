//! Enchantments, following Java Edition 1.21: each one's levels, costs,
//! weights and the items it fits; what they do in combat, mining and
//! armor; the enchanting table's offers; and the anvil's combining rules.
//!
//! A stack's enchantments are levels packed three bits apiece into one
//! `u128` ([`Enchants`]), so stacks stay `Copy` and saves stay one line.
//! Soul Speed, the 43rd, has the last two bits (levels 0–3; Java's maximum
//! is 3).

use crate::inventory::Stack;
use crate::item::{ArmorPiece, Item, ItemKind, ToolKind};
use crate::world::block::Block;

/// Every enchantment, in the order of their save bits. Append only.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum Enchantment {
    Protection,
    FireProtection,
    FeatherFalling,
    BlastProtection,
    ProjectileProtection,
    Respiration,
    AquaAffinity,
    Thorns,
    DepthStrider,
    Sharpness,
    Smite,
    BaneOfArthropods,
    Knockback,
    FireAspect,
    Looting,
    SweepingEdge,
    Efficiency,
    SilkTouch,
    Unbreaking,
    Fortune,
    Power,
    Punch,
    Flame,
    Infinity,
    Mending,
    BindingCurse,
    VanishingCurse,
    FrostWalker,
    Lure,
    LuckOfTheSea,
    Multishot,
    Piercing,
    QuickCharge,
    // v0.14 loot metadata, append-only save bits 33–39; v0.16 Track D gave
    // them their behaviour (`crate::weapons`).
    Loyalty,
    Impaling,
    Riptide,
    Channeling,
    Density,
    Breach,
    Lunge,
    /// v0.16 track B, save bit 40.
    SwiftSneak,
    /// v0.16 track D, save bit 41.
    WindBurst,
    /// v1.0 Track 5, save bits 126–127: two bits, levels 0–3.
    SoulSpeed,
}

/// The items an enchantment goes on: Java 26.3's `#minecraft:enchantable/*`
/// item tags, expanded over the items VoxelCraft registers (pinned in
/// `tests/fixtures/java/26.3/enchantments.json`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ItemSet {
    /// `#enchantable/armor`: the four armor-slot tags.
    Armor,
    /// `#enchantable/head_armor` (`#head_armor`, the turtle helmet included).
    HeadArmor,
    ChestArmor,
    FootArmor,
    LegArmor,
    /// `#enchantable/sweeping` (`#swords`).
    Sweeping,
    /// `#enchantable/melee_weapon`: swords and spears.
    MeleeWeapon,
    /// `#enchantable/sharp_weapon`: melee weapons and axes.
    SharpWeapon,
    /// `#enchantable/weapon`: sharp weapons and the mace.
    Weapon,
    /// `#enchantable/fire_aspect`: melee weapons and the mace.
    FireAspect,
    /// `#enchantable/mining`: axes, pickaxes, shovels, hoes and shears.
    Mining,
    /// `#enchantable/mining_loot`: the four mining tools, without shears.
    MiningLoot,
    Bow,
    Crossbow,
    /// `#enchantable/fishing` (the fishing rod).
    Fishing,
    Trident,
    Mace,
    /// `#enchantable/lunge` (`#spears`).
    Lunge,
    /// `#enchantable/durability`: everything that wears out, wolf armor aside.
    Durability,
    /// `#enchantable/equippable`: armor, elytra, `#skulls` and carved pumpkins.
    Equippable,
    /// `#enchantable/vanishing`: durability, compass, carved pumpkin and `#skulls`.
    Vanishing,
}

impl ItemSet {
    pub const ALL: [ItemSet; 21] = [
        ItemSet::Armor,
        ItemSet::HeadArmor,
        ItemSet::ChestArmor,
        ItemSet::FootArmor,
        ItemSet::LegArmor,
        ItemSet::Sweeping,
        ItemSet::MeleeWeapon,
        ItemSet::SharpWeapon,
        ItemSet::Weapon,
        ItemSet::FireAspect,
        ItemSet::Mining,
        ItemSet::MiningLoot,
        ItemSet::Bow,
        ItemSet::Crossbow,
        ItemSet::Fishing,
        ItemSet::Trident,
        ItemSet::Mace,
        ItemSet::Lunge,
        ItemSet::Durability,
        ItemSet::Equippable,
        ItemSet::Vanishing,
    ];

    /// The Java tag, without `#minecraft:`.
    pub fn tag(self) -> &'static str {
        match self {
            ItemSet::Armor => "enchantable/armor",
            ItemSet::HeadArmor => "enchantable/head_armor",
            ItemSet::ChestArmor => "enchantable/chest_armor",
            ItemSet::FootArmor => "enchantable/foot_armor",
            ItemSet::LegArmor => "enchantable/leg_armor",
            ItemSet::Sweeping => "enchantable/sweeping",
            ItemSet::MeleeWeapon => "enchantable/melee_weapon",
            ItemSet::SharpWeapon => "enchantable/sharp_weapon",
            ItemSet::Weapon => "enchantable/weapon",
            ItemSet::FireAspect => "enchantable/fire_aspect",
            ItemSet::Mining => "enchantable/mining",
            ItemSet::MiningLoot => "enchantable/mining_loot",
            ItemSet::Bow => "enchantable/bow",
            ItemSet::Crossbow => "enchantable/crossbow",
            ItemSet::Fishing => "enchantable/fishing",
            ItemSet::Trident => "enchantable/trident",
            ItemSet::Mace => "enchantable/mace",
            ItemSet::Lunge => "enchantable/lunge",
            ItemSet::Durability => "enchantable/durability",
            ItemSet::Equippable => "enchantable/equippable",
            ItemSet::Vanishing => "enchantable/vanishing",
        }
    }

    /// v1.10 Track 7: the tag as the data packs' tag tables know it.
    pub fn game_tag(self) -> crate::datapack::game_tags::ItemTag {
        use crate::datapack::game_tags::ItemTag as T;
        match self {
            ItemSet::Armor => T::EnchantableArmor,
            ItemSet::HeadArmor => T::EnchantableHeadArmor,
            ItemSet::ChestArmor => T::EnchantableChestArmor,
            ItemSet::FootArmor => T::EnchantableFootArmor,
            ItemSet::LegArmor => T::EnchantableLegArmor,
            ItemSet::Sweeping => T::EnchantableSweeping,
            ItemSet::MeleeWeapon => T::EnchantableMeleeWeapon,
            ItemSet::SharpWeapon => T::EnchantableSharpWeapon,
            ItemSet::Weapon => T::EnchantableWeapon,
            ItemSet::FireAspect => T::EnchantableFireAspect,
            ItemSet::Mining => T::EnchantableMining,
            ItemSet::MiningLoot => T::EnchantableMiningLoot,
            ItemSet::Bow => T::EnchantableBow,
            ItemSet::Crossbow => T::EnchantableCrossbow,
            ItemSet::Fishing => T::EnchantableFishing,
            ItemSet::Trident => T::EnchantableTrident,
            ItemSet::Mace => T::EnchantableMace,
            ItemSet::Lunge => T::EnchantableLunge,
            ItemSet::Durability => T::EnchantableDurability,
            ItemSet::Equippable => T::EnchantableEquippable,
            ItemSet::Vanishing => T::EnchantableVanishing,
        }
    }

    /// Whether `item` is in the tag. VoxelCraft's charged crossbow is Java's
    /// crossbow with a charged projectile, so it counts as a crossbow.
    /// v1.10 Track 7: a data pack's change to the tag is read first
    /// (`Enchantment.isSupportedItem` and `isPrimaryItem` read the tags),
    /// so the anvil, `/enchant`, the enchanting table and enchanted loot
    /// follow it until the next reload.
    pub fn contains(self, item: Item) -> bool {
        if let Some(v) = crate::datapack::game_tags::item(self.game_tag(), item) {
            return v;
        }
        self.contains_builtin(item)
    }

    /// [`ItemSet::contains`] from the game's own items, as Java 26.4's data
    /// has the tag.
    fn contains_builtin(self, item: Item) -> bool {
        use crate::weapons::{MACE, TRIDENT, is_spear};
        let kind = item.info().kind;
        let piece = |p: ArmorPiece| matches!(kind, ItemKind::Armor(q, _) if q == p);
        let tool = |k: ToolKind| matches!(kind, ItemKind::Tool(t, _) if t == k);
        let sword = tool(ToolKind::Sword);
        let mining_tool = matches!(kind, ItemKind::Tool(t, _) if t != ToolKind::Sword);
        let melee = sword || is_spear(item);
        // `#skulls`: every mob head and skull (v0.16 Track C).
        let skull = crate::world::skulls::kind_of_item(item).is_some();
        let carved_pumpkin = item == Item::from_block(crate::world::pumpkin_blocks::CARVED);
        match self {
            ItemSet::Armor => matches!(kind, ItemKind::Armor(..)),
            ItemSet::HeadArmor => piece(ArmorPiece::Helmet),
            ItemSet::ChestArmor => piece(ArmorPiece::Chestplate),
            ItemSet::FootArmor => piece(ArmorPiece::Boots),
            ItemSet::LegArmor => piece(ArmorPiece::Leggings),
            ItemSet::Sweeping => sword,
            ItemSet::MeleeWeapon => melee,
            ItemSet::SharpWeapon => melee || tool(ToolKind::Axe),
            ItemSet::Weapon => melee || tool(ToolKind::Axe) || item == MACE,
            ItemSet::FireAspect => melee || item == MACE,
            ItemSet::Mining => mining_tool || item == Item::SHEARS,
            ItemSet::MiningLoot => mining_tool,
            ItemSet::Bow => item == Item::BOW,
            ItemSet::Crossbow => matches!(item, Item::CROSSBOW | Item::CHARGED_CROSSBOW),
            ItemSet::Fishing => item == Item::FISHING_ROD,
            ItemSet::Trident => item == TRIDENT,
            ItemSet::Mace => item == MACE,
            ItemSet::Lunge => is_spear(item),
            // Armor, elytra, shield, tools, bow, crossbow,
            // trident, flint and steel, shears, brush, fishing rod, both
            // sticks, mace and spears.
            ItemSet::Durability => {
                matches!(kind, ItemKind::Armor(..) | ItemKind::Tool(..))
                    || matches!(
                        item,
                        Item::SHIELD
                            | Item::BOW
                            | Item::CROSSBOW
                            | Item::CHARGED_CROSSBOW
                            | Item::FLINT_AND_STEEL
                            | Item::SHEARS
                            | Item::BRUSH
                            | Item::FISHING_ROD
                            | Item::CARROT_ON_A_STICK
                            | Item::WARPED_FUNGUS_ON_A_STICK
                    )
                    || item == TRIDENT
                    || item == MACE
                    || is_spear(item)
                    // v0.16 Track B.
                    || item == crate::content::elytra::ELYTRA
            }
            ItemSet::Equippable => {
                matches!(kind, ItemKind::Armor(..)) || skull || carved_pumpkin || item == crate::content::elytra::ELYTRA
            }
            ItemSet::Vanishing => {
                ItemSet::Durability.contains_builtin(item) || item == Item::COMPASS || carved_pumpkin || skull
            }
        }
    }
}

/// Java's `#minecraft:exclusive_set/*` enchantment tags.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ExclusiveSet {
    Armor,
    Boots,
    Bow,
    Crossbow,
    Damage,
    Mining,
    Riptide,
}

impl ExclusiveSet {
    pub const ALL: [ExclusiveSet; 7] = [
        ExclusiveSet::Armor,
        ExclusiveSet::Boots,
        ExclusiveSet::Bow,
        ExclusiveSet::Crossbow,
        ExclusiveSet::Damage,
        ExclusiveSet::Mining,
        ExclusiveSet::Riptide,
    ];

    /// The Java tag, without `#minecraft:`.
    pub fn tag(self) -> &'static str {
        match self {
            ExclusiveSet::Armor => "exclusive_set/armor",
            ExclusiveSet::Boots => "exclusive_set/boots",
            ExclusiveSet::Bow => "exclusive_set/bow",
            ExclusiveSet::Crossbow => "exclusive_set/crossbow",
            ExclusiveSet::Damage => "exclusive_set/damage",
            ExclusiveSet::Mining => "exclusive_set/mining",
            ExclusiveSet::Riptide => "exclusive_set/riptide",
        }
    }

    /// The tag's members, in its file order.
    pub fn members(self) -> &'static [Enchantment] {
        use Enchantment as E;
        match self {
            ExclusiveSet::Armor => &[E::Protection, E::BlastProtection, E::FireProtection, E::ProjectileProtection],
            ExclusiveSet::Boots => &[E::FrostWalker, E::DepthStrider],
            ExclusiveSet::Bow => &[E::Infinity, E::Mending],
            ExclusiveSet::Crossbow => &[E::Multishot, E::Piercing],
            ExclusiveSet::Damage => &[E::Sharpness, E::Smite, E::BaneOfArthropods, E::Impaling, E::Density, E::Breach],
            ExclusiveSet::Mining => &[E::Fortune, E::SilkTouch],
            ExclusiveSet::Riptide => &[E::Loyalty, E::Channeling],
        }
    }
}

/// One enchantment's definition (Java's `Enchantment.definition` and
/// `exclusive_set`).
pub struct Def {
    pub name: &'static str,
    pub max_level: u8,
    /// Relative chance among the enchantments an offer can roll.
    pub weight: u32,
    /// Lowest and highest modified enchanting level that rolls level 1,
    /// and how far both rise per extra level.
    pub min_cost: (u32, u32),
    pub max_cost: (u32, u32),
    /// Levels per enchantment level an anvil charges to add it.
    pub anvil_cost: u32,
    /// `#treasure`: never from the enchanting table.
    pub treasure: bool,
    /// `#curse`.
    pub curse: bool,
    /// `supported_items`: what an anvil or `/enchant` puts it on.
    pub supported: ItemSet,
    /// `primary_items`: what the table offers it on, within `supported`
    /// (`None`: all of `supported`). Books take everything.
    pub primary: Option<ItemSet>,
    /// `exclusive_set`: enchantments it can't share an item with.
    pub exclusive_set: Option<ExclusiveSet>,
}

const fn def(
    name: &'static str,
    max_level: u8,
    weight: u32,
    min_cost: (u32, u32),
    max_cost: (u32, u32),
    anvil_cost: u32,
    supported: ItemSet,
) -> Def {
    Def {
        name,
        max_level,
        weight,
        min_cost,
        max_cost,
        anvil_cost,
        treasure: false,
        curse: false,
        supported,
        primary: None,
        exclusive_set: None,
    }
}

const fn exclusive(d: Def, set: ExclusiveSet) -> Def {
    Def { exclusive_set: Some(set), ..d }
}

const fn primary(d: Def, primary: ItemSet) -> Def {
    Def { primary: Some(primary), ..d }
}

const fn treasure(d: Def) -> Def {
    Def { treasure: true, ..d }
}

const fn curse(d: Def) -> Def {
    Def { treasure: true, curse: true, ..d }
}

/// Java 26.3's `data/minecraft/enchantment/*.json`, in [`Enchantment`] order.
static DEFS: [Def; Enchantment::COUNT] = {
    use ExclusiveSet as X;
    use ItemSet as S;
    [
        exclusive(def("protection", 4, 10, (1, 11), (12, 11), 1, S::Armor), X::Armor),
        exclusive(def("fire protection", 4, 5, (10, 8), (18, 8), 2, S::Armor), X::Armor),
        def("feather falling", 4, 5, (5, 6), (11, 6), 2, S::FootArmor),
        exclusive(def("blast protection", 4, 2, (5, 8), (13, 8), 4, S::Armor), X::Armor),
        exclusive(def("projectile protection", 4, 5, (3, 6), (9, 6), 2, S::Armor), X::Armor),
        def("respiration", 3, 2, (10, 10), (40, 10), 4, S::HeadArmor),
        def("aqua affinity", 1, 2, (1, 0), (41, 0), 4, S::HeadArmor),
        primary(def("thorns", 3, 1, (10, 20), (60, 20), 8, S::Armor), S::ChestArmor),
        exclusive(def("depth strider", 3, 2, (10, 10), (25, 10), 4, S::FootArmor), X::Boots),
        exclusive(primary(def("sharpness", 5, 10, (1, 11), (21, 11), 1, S::SharpWeapon), S::MeleeWeapon), X::Damage),
        exclusive(primary(def("smite", 5, 5, (5, 8), (25, 8), 2, S::Weapon), S::MeleeWeapon), X::Damage),
        exclusive(primary(def("bane of arthropods", 5, 5, (5, 8), (25, 8), 2, S::Weapon), S::MeleeWeapon), X::Damage),
        def("knockback", 2, 5, (5, 20), (55, 20), 2, S::MeleeWeapon),
        primary(def("fire aspect", 2, 2, (10, 20), (60, 20), 4, S::FireAspect), S::MeleeWeapon),
        def("looting", 3, 2, (15, 9), (65, 9), 4, S::MeleeWeapon),
        def("sweeping edge", 3, 2, (5, 9), (20, 9), 4, S::Sweeping),
        def("efficiency", 5, 10, (1, 10), (51, 10), 1, S::Mining),
        exclusive(def("silk touch", 1, 1, (15, 0), (65, 0), 8, S::MiningLoot), X::Mining),
        def("unbreaking", 3, 5, (5, 8), (55, 8), 2, S::Durability),
        exclusive(def("fortune", 3, 2, (15, 9), (65, 9), 4, S::MiningLoot), X::Mining),
        def("power", 5, 10, (1, 10), (16, 10), 1, S::Bow),
        def("punch", 2, 2, (12, 20), (37, 20), 4, S::Bow),
        def("flame", 1, 2, (20, 0), (50, 0), 4, S::Bow),
        exclusive(def("infinity", 1, 1, (20, 0), (50, 0), 8, S::Bow), X::Bow),
        // Mending names no set of its own; Infinity's set holds it.
        treasure(def("mending", 1, 2, (25, 25), (75, 25), 4, S::Durability)),
        curse(def("curse of binding", 1, 1, (25, 0), (50, 0), 8, S::Equippable)),
        curse(def("curse of vanishing", 1, 1, (25, 0), (50, 0), 8, S::Vanishing)),
        exclusive(treasure(def("frost walker", 2, 2, (10, 10), (25, 10), 4, S::FootArmor)), X::Boots),
        def("lure", 3, 2, (15, 9), (65, 9), 4, S::Fishing),
        def("luck of the sea", 3, 2, (15, 9), (65, 9), 4, S::Fishing),
        exclusive(def("multishot", 1, 2, (20, 0), (50, 0), 4, S::Crossbow), X::Crossbow),
        exclusive(def("piercing", 4, 10, (1, 10), (50, 0), 1, S::Crossbow), X::Crossbow),
        def("quick charge", 3, 5, (12, 20), (50, 0), 2, S::Crossbow),
        // Loyalty and Channeling name no set; Riptide's set holds both.
        def("loyalty", 3, 5, (12, 7), (50, 0), 2, S::Trident),
        exclusive(def("impaling", 5, 2, (1, 8), (21, 8), 4, S::Trident), X::Damage),
        exclusive(def("riptide", 3, 2, (17, 7), (50, 0), 4, S::Trident), X::Riptide),
        def("channeling", 1, 1, (25, 0), (50, 0), 8, S::Trident),
        exclusive(def("density", 5, 5, (5, 8), (25, 8), 2, S::Mace), X::Damage),
        exclusive(def("breach", 4, 2, (15, 9), (65, 9), 4, S::Mace), X::Damage),
        def("lunge", 3, 5, (5, 8), (25, 8), 2, S::Lunge),
        treasure(def("swift sneak", 3, 1, (25, 25), (75, 25), 8, S::LegArmor)),
        treasure(def("wind burst", 3, 2, (15, 9), (65, 9), 4, S::Mace)),
        treasure(def("soul speed", 3, 1, (10, 10), (25, 10), 8, S::FootArmor)),
    ]
};

/// `#minecraft:non_treasure`, in its file order: the enchanting table's
/// options (`#in_enchanting_table`), mob spawn equipment's
/// (`#on_mob_spawn_equipment`) and traded equipment's (`#on_traded_equipment`).
/// Rolls walk this order, which decides what a seeded weighted pick lands on.
pub const NON_TREASURE: [Enchantment; 36] = {
    use Enchantment as E;
    [
        E::Protection,
        E::FireProtection,
        E::FeatherFalling,
        E::BlastProtection,
        E::ProjectileProtection,
        E::Respiration,
        E::AquaAffinity,
        E::Thorns,
        E::DepthStrider,
        E::Sharpness,
        E::Smite,
        E::BaneOfArthropods,
        E::Knockback,
        E::FireAspect,
        E::Looting,
        E::SweepingEdge,
        E::Efficiency,
        E::SilkTouch,
        E::Unbreaking,
        E::Fortune,
        E::Power,
        E::Punch,
        E::Flame,
        E::Infinity,
        E::LuckOfTheSea,
        E::Lure,
        E::Loyalty,
        E::Impaling,
        E::Riptide,
        E::Channeling,
        E::Multishot,
        E::QuickCharge,
        E::Piercing,
        E::Density,
        E::Breach,
        E::Lunge,
    ]
};

/// `#minecraft:on_random_loot` (and `#tradeable`, which has the same
/// entries), in order: `#non_treasure`, then both curses, Frost Walker and
/// Mending. Soul Speed, Swift Sneak and Wind Burst are outside it: Soul
/// Speed comes only from piglin bartering and `bastion_other` chests.
pub const ON_RANDOM_LOOT: [Enchantment; 40] = {
    let mut out = [Enchantment::Protection; 40];
    let mut i = 0;
    while i < NON_TREASURE.len() {
        out[i] = NON_TREASURE[i];
        i += 1;
    }
    out[36] = Enchantment::BindingCurse;
    out[37] = Enchantment::VanishingCurse;
    out[38] = Enchantment::FrostWalker;
    out[39] = Enchantment::Mending;
    out
};

/// `#minecraft:tooltip_order`: how a stack lists its enchantments (Java's
/// `ItemEnchantments.addToTooltip`).
pub const TOOLTIP_ORDER: [Enchantment; Enchantment::COUNT] = {
    use Enchantment as E;
    [
        E::BindingCurse,
        E::VanishingCurse,
        E::Riptide,
        E::Channeling,
        E::WindBurst,
        E::FrostWalker,
        E::Lunge,
        E::Sharpness,
        E::Smite,
        E::BaneOfArthropods,
        E::Impaling,
        E::Power,
        E::Density,
        E::Breach,
        E::Piercing,
        E::SweepingEdge,
        E::Multishot,
        E::FireAspect,
        E::Flame,
        E::Knockback,
        E::Punch,
        E::Protection,
        E::BlastProtection,
        E::FireProtection,
        E::ProjectileProtection,
        E::FeatherFalling,
        E::Fortune,
        E::Looting,
        E::SilkTouch,
        E::LuckOfTheSea,
        E::Efficiency,
        E::QuickCharge,
        E::Lure,
        E::Respiration,
        E::AquaAffinity,
        E::SoulSpeed,
        E::SwiftSneak,
        E::DepthStrider,
        E::Thorns,
        E::Loyalty,
        E::Unbreaking,
        E::Infinity,
        E::Mending,
    ]
};

impl Enchantment {
    pub const COUNT: usize = 43;
    /// Enchantments with save bits (three each, the last two).
    pub const SAVE_SLOTS: u32 = 43;
    pub const ALL: [Enchantment; Enchantment::COUNT] = {
        let mut all = [Enchantment::Protection; Enchantment::COUNT];
        let mut i = 0;
        while i < Enchantment::COUNT {
            // SAFETY: `Enchantment` is `repr(u8)` with variants 0..COUNT contiguous.
            all[i] = unsafe { std::mem::transmute::<u8, Enchantment>(i as u8) };
            i += 1;
        }
        all
    };

    /// Position in [`Enchantment::ALL`] and its definition table: the save bit.
    const fn index(self) -> usize {
        self as usize
    }

    pub fn def(self) -> &'static Def {
        &DEFS[self.index()]
    }

    /// Java's `#tradeable`, in its order: the same entries as
    /// [`ON_RANDOM_LOOT`] (Swift Sneak, Wind Burst and Soul Speed are
    /// outside it).
    pub fn tradeable() -> &'static [Enchantment] {
        &ON_RANDOM_LOOT
    }

    /// Java's `#on_random_loot`: the non-treasure set, both curses, frost
    /// walker and mending — not Swift Sneak or Wind Burst.
    pub fn on_random_loot(self) -> bool {
        ON_RANDOM_LOOT.contains(&self)
    }

    pub fn from_name(name: &str) -> Option<Enchantment> {
        let name = name.to_lowercase().replace('_', " ");
        // Java's ids name the curses "binding curse" and "vanishing curse".
        let name = match name.as_str() {
            "binding curse" => "curse of binding",
            "vanishing curse" => "curse of vanishing",
            n => n,
        };
        Enchantment::ALL.into_iter().find(|e| e.def().name == name)
    }

    /// Java's `isSupportedItem` (`supported_items`): what an anvil puts it on.
    pub fn is_supported_item(self, item: Item) -> bool {
        self.def().supported.contains(item)
    }

    /// Java's `isPrimaryItem`: supported, and in `primary_items` when it
    /// names one. The enchanting table offers it on these.
    pub fn is_primary_item(self, item: Item) -> bool {
        self.is_supported_item(item) && self.def().primary.is_none_or(|p| p.contains(item))
    }

    /// Whether this can go on `item` at all (anvils, `/enchant`, random
    /// loot): its supported items, and books.
    pub fn fits(self, item: Item) -> bool {
        item == Item::ENCHANTED_BOOK || item == Item::BOOK || self.is_supported_item(item)
    }

    /// Java's `Enchantment.areCompatible`: different, and neither one's
    /// exclusive set holds the other.
    pub fn compatible(self, other: Enchantment) -> bool {
        let holds = |a: Enchantment, b: Enchantment| a.def().exclusive_set.is_some_and(|s| s.members().contains(&b));
        self != other && !holds(self, other) && !holds(other, self)
    }

    /// Modified enchanting level range that rolls `level` of this.
    pub fn minimum_cost(self, level: u8) -> u32 {
        self.cost_range(level).0
    }

    /// Java's `getMinCost` and `getMaxCost` for `level`.
    pub fn cost_range(self, level: u8) -> (u32, u32) {
        let d = self.def();
        let extra = level.saturating_sub(1) as u32;
        (d.min_cost.0 + d.min_cost.1 * extra, d.max_cost.0 + d.max_cost.1 * extra)
    }

    /// The en_us name: `Bane of Arthropods`, `Luck of the Sea`.
    pub fn display_name(self) -> String {
        capitalize_words(self.def().name)
    }

    /// `Sharpness V`, `Mending` (single-level ones drop the numeral).
    pub fn describe(self, level: u8) -> String {
        let name = self.display_name();
        if self.def().max_level == 1 && level == 1 { name } else { format!("{name} {}", roman(level)) }
    }
}

fn capitalize_words(text: &str) -> String {
    text.split(' ')
        .map(|w| match w {
            "of" | "the" => w.to_string(),
            _ => w[..1].to_uppercase() + &w[1..],
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn roman(level: u8) -> String {
    const NUMERALS: [&str; 10] = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"];
    NUMERALS.get(level.wrapping_sub(1) as usize).map_or_else(|| level.to_string(), |s| s.to_string())
}

/// A stack's enchantment levels, three bits each by [`Enchantment`] index.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Enchants(pub u128);

const BITS: u32 = 3;
const LEVEL_MASK: u128 = (1 << BITS) - 1;

impl Enchants {
    pub const NONE: Enchants = Enchants(0);

    /// The mask of `e`'s level bits once shifted down: three bits, or two
    /// for Soul Speed, which has the last two of the 128.
    const fn mask(e: Enchantment) -> u128 {
        if e as u32 * BITS + BITS > 128 { (1 << (128 - e as u32 * BITS)) - 1 } else { LEVEL_MASK }
    }

    /// The highest level a stack can hold of `e`: 7, or 3 for Soul Speed.
    pub const fn max_stored(e: Enchantment) -> u8 {
        Self::mask(e) as u8
    }

    pub fn level(self, e: Enchantment) -> u8 {
        ((self.0 >> (e as u32 * BITS)) & Self::mask(e)) as u8
    }

    pub fn has(self, e: Enchantment) -> bool {
        self.level(e) > 0
    }

    /// Sets a level (0 removes it; levels saturate at 7, Soul Speed's at 3).
    pub fn set(&mut self, e: Enchantment, level: u8) {
        let shift = e as u32 * BITS;
        let mask = Self::mask(e);
        self.0 = (self.0 & !(mask << shift)) | ((level.min(mask as u8) as u128) << shift);
    }

    pub fn with(mut self, e: Enchantment, level: u8) -> Self {
        self.set(e, level);
        self
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Each enchantment present and its level, in definition order.
    pub fn iter(self) -> impl Iterator<Item = (Enchantment, u8)> {
        Enchantment::ALL.into_iter().map(move |e| (e, self.level(e))).filter(|&(_, l)| l > 0)
    }

    /// Lowercase hex, for saves (empty when there are none).
    pub fn to_hex(self) -> String {
        if self.is_empty() { String::new() } else { format!("{:x}", self.0) }
    }

    pub fn from_hex(text: &str) -> Option<Self> {
        if text.is_empty() {
            return Some(Self::NONE);
        }
        // Bits past the last known enchantment (a newer save) are dropped;
        // Soul Speed fills the last two, so every bit is known now.
        let used = (Enchantment::SAVE_SLOTS * BITS).min(128);
        let known = if used == 128 { u128::MAX } else { (1u128 << used) - 1 };
        u128::from_str_radix(text, 16).ok().map(|v| Enchants(v & known))
    }

    /// Each enchantment present and its level, in Java's `#tooltip_order`
    /// (`ItemEnchantments.addToTooltip`; every registered enchantment is in it).
    pub fn in_tooltip_order(self) -> impl Iterator<Item = (Enchantment, u8)> {
        TOOLTIP_ORDER.into_iter().map(move |e| (e, self.level(e))).filter(|&(_, l)| l > 0)
    }

    /// Tooltip lines in `#tooltip_order`: `Sharpness V`, and whether each is
    /// a curse (red).
    pub fn lines(self) -> Vec<(String, bool)> {
        self.in_tooltip_order().map(|(e, l)| (e.describe(l), e.def().curse)).collect()
    }
}

/// Java's `java.util.Random` (and Minecraft's legacy random source): the
/// enchanting table's offers come from it, seeded per player.
#[derive(Clone)]
pub struct JavaRandom(u64);

const MULTIPLIER: u64 = 0x5_DEEC_E66D;
const MASK: u64 = (1 << 48) - 1;

impl JavaRandom {
    pub fn new(seed: i64) -> Self {
        Self((seed as u64 ^ MULTIPLIER) & MASK)
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.0 = (self.0.wrapping_mul(MULTIPLIER).wrapping_add(0xB)) & MASK;
        (self.0 >> (48 - bits)) as u32 as i32
    }

    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    /// Uniform in `0..bound` (`bound` > 0).
    pub fn next_bounded(&mut self, bound: i32) -> i32 {
        if (bound as u32).is_power_of_two() {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            if bits.wrapping_sub(val).wrapping_add(bound - 1) >= 0 {
                return val;
            }
        }
    }

    pub fn next_boolean(&mut self) -> bool {
        self.next(1) != 0
    }

    /// `Random.nextLong`: two 32-bit draws, high then low.
    pub fn next_long(&mut self) -> i64 {
        (i64::from(self.next(32)) << 32).wrapping_add(i64::from(self.next(32)))
    }

    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 / (1 << 24) as f32
    }

    /// `Random.nextDouble`: 26 then 27 bits, scaled by 2^-53.
    pub fn next_double(&mut self) -> f64 {
        let high = i64::from(self.next(26));
        let low = i64::from(self.next(27));
        ((high << 27) + low) as f64 * (1.0 / (1u64 << 53) as f64)
    }
}

/// v1.0 second gap round R13: the loot rolls' random interface, so the
/// enchantment selection below runs on a `java.util.Random` (the table) or
/// on a world random sequence (`XoroshiroRandomSource`: trades, fishing).
impl crate::world::loot::Random for JavaRandom {
    fn bounded(&mut self, n: u32) -> u32 {
        self.next_bounded(n as i32) as u32
    }
    fn boolean(&mut self) -> bool {
        self.next_boolean()
    }
    fn float(&mut self) -> f32 {
        self.next_float()
    }
}

/// A uniform roll in `0..1` for enchantment chances (unbreaking, mending)
/// that don't need a seeded source.
pub fn roll() -> f32 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static STATE: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);
    let mut z = STATE.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 24) as f32
}

/// A fresh enchantment seed (`Player.onEnchantmentPerformed` draws
/// `random.nextInt()`): any of the 2^32 ints.
pub fn new_seed() -> i32 {
    let high = (roll() * 65536.0) as u32;
    let low = (roll() * 65536.0) as u32;
    ((high << 16) | low) as i32
}

/// How readily an item takes enchantments at the table (Java's
/// `enchantable` values); 0 means it can't be enchanted there.
pub fn enchantability(item: Item) -> u32 {
    use crate::item::{ArmorMaterial, Tier};
    if let Some(value) = crate::weapons::enchantability(item) {
        return value;
    }
    match item.info().kind {
        ItemKind::Tool(_, tier) => match tier {
            Tier::Wood => 15,
            Tier::Stone => 5,
            Tier::Copper => 13,
            Tier::Iron => 14,
            Tier::Gold => 22,
            Tier::Diamond => 10,
            Tier::Netherite => 15,
        },
        ItemKind::Armor(_, material) => match material {
            ArmorMaterial::Leather => 15,
            ArmorMaterial::Iron => 9,
            ArmorMaterial::Gold => 25,
            ArmorMaterial::Diamond => 10,
            ArmorMaterial::Netherite => 15,
            ArmorMaterial::Turtle => 9,
            ArmorMaterial::Copper => 8,
            ArmorMaterial::Chainmail => 12,
        },
        ItemKind::Bow | ItemKind::FishingRod => 1,
        _ if matches!(item, Item::CROSSBOW | Item::CHARGED_CROSSBOW) => 1,
        _ if item == Item::BOOK => 1,
        _ => 0,
    }
}

/// `#enchantment_power_transmitter` (`#replaceable`): what may stand
/// between an enchanting table and a bookshelf. The game's
/// [`Block::is_replaceable`] differs from the tag in four blocks, which
/// are corrected here: Java's tag has bushes and leaf litter but not pale
/// hanging moss or sculk veins.
pub fn transmits_power(b: Block) -> bool {
    if let Some(v) =
        crate::datapack::game_tags::block(crate::datapack::game_tags::BlockTag::EnchantmentPowerTransmitter, b)
    {
        return v;
    }
    use crate::world::{biome_plants as bp, cave_blocks as cb, overworld_blocks as ob};
    if b == bp::BUSH || bp::segments(b).is_some_and(|(family, _)| family == bp::LEAF_LITTER) {
        return true;
    }
    if matches!(b, ob::PALE_HANGING_MOSS | ob::PALE_HANGING_MOSS_TIP)
        || matches!(cb::multiface_of(b), Some((cb::Multiface::SculkVein, ..)))
    {
        return false;
    }
    b.is_replaceable()
}

/// Java's `EnchantingTableBlock.isValidBookShelf` over `BOOKSHELF_OFFSETS`:
/// the 32 cells on the ring two blocks out, at the table's level and one
/// up, each a bookshelf (`#enchantment_power_provider`) with a power
/// transmitter on the cell halfway to it. `getEnchantmentCost` counts at
/// most 15 of them.
pub fn bookshelves(world: &crate::world::World, table: glam::IVec3) -> u32 {
    let mut n = 0;
    for y in 0..=1 {
        for z in -2..=2i32 {
            for x in -2..=2i32 {
                if x.abs() != 2 && z.abs() != 2 {
                    continue;
                }
                let shelf = world.get_block(table + glam::IVec3::new(x, y, z)).is_some_and(|b| {
                    crate::datapack::game_tags::block_or(
                        crate::datapack::game_tags::BlockTag::EnchantmentPowerProvider,
                        b,
                        || b == Block::BOOKSHELF,
                    )
                });
                let between = world.get_block(table + glam::IVec3::new(x / 2, y, z / 2));
                if shelf && between.is_some_and(transmits_power) {
                    n += 1;
                }
            }
        }
    }
    n.min(15)
}

/// Whether the enchanting table takes this stack (one unenchanted item).
pub fn table_accepts(stack: Stack) -> bool {
    Enchantee::from(stack).value > 0 && stack.enchants.is_empty()
}

/// v1.14 Track 6: what is being enchanted: the item, and how readily it
/// takes enchantments (`Enchantable.value`), which a stack may say itself.
#[derive(Clone, Copy, Debug)]
pub struct Enchantee {
    item: Item,
    value: u32,
}

impl From<Item> for Enchantee {
    fn from(item: Item) -> Self {
        Self { item, value: enchantability(item) }
    }
}

impl From<Stack> for Enchantee {
    fn from(stack: Stack) -> Self {
        Self { item: stack.item, value: stack.enchantability() }
    }
}

/// Java's `getEnchantmentCost`: the level cost of offer `slot` (0..3) with
/// `bookshelves` around the table.
fn offer_cost(rng: &mut JavaRandom, slot: usize, bookshelves: u32, item: Enchantee) -> u32 {
    if item.value == 0 {
        return 0;
    }
    let shelves = bookshelves.min(15) as i32;
    let base = rng.next_bounded(8) + 1 + (shelves >> 1) + rng.next_bounded(shelves + 1);
    let cost = match slot {
        0 => (base / 3).max(1),
        1 => base * 2 / 3 + 1,
        _ => base.max(shelves * 2),
    };
    cost as u32
}

/// The enchantment set a roll draws from (the `options` holder set).
#[derive(Clone, Copy, Debug)]
enum Options<'a> {
    /// `#minecraft:in_enchanting_table` (= `#non_treasure`).
    Table,
    /// `#minecraft:on_random_loot`: `#non_treasure` plus both curses, frost
    /// walker and mending.
    RandomLoot(Option<&'a crate::loot_data::Registries>),
}

impl Options<'_> {
    /// The holder set in Java's iteration order (the tag's file order).
    fn holders(self) -> std::borrow::Cow<'static, [Enchantment]> {
        use std::borrow::Cow;
        match self {
            Options::Table => Cow::Borrowed(&NON_TREASURE),
            Options::RandomLoot(None) => Cow::Borrowed(&ON_RANDOM_LOOT),
            Options::RandomLoot(Some(registry)) => {
                use crate::loot_data::enchantments;
                let ids = enchantments::tag(Some(registry), "on_random_loot").unwrap_or_default();
                Cow::Owned(ids.iter().filter_map(|id| enchantments::by_id(id)).collect())
            }
        }
    }
}

/// Java's `getAvailableEnchantmentResults`: the best level of each
/// enchantment in `options` that a modified level of `power` can roll on
/// `item`, in the options' order.
fn available(power: u32, item: Item, options: Options<'_>) -> Vec<(Enchantment, u8)> {
    let book = item == Item::BOOK;
    let mut out = Vec::new();
    for &e in options.holders().iter() {
        let d = e.def();
        if !(book || e.is_primary_item(item)) {
            continue;
        }
        if let Some(level) = (1..=d.max_level).rev().find(|&l| {
            let (lo, hi) = e.cost_range(l);
            (lo..=hi).contains(&power)
        }) {
            out.push((e, level));
        }
    }
    out
}

/// Java's `WeightedRandom.getRandomItem`.
fn weighted_pick<R: crate::world::loot::Random>(rng: &mut R, list: &[(Enchantment, u8)]) -> Option<(Enchantment, u8)> {
    let total: u32 = list.iter().map(|(e, _)| e.def().weight).sum();
    if total == 0 {
        return None;
    }
    let mut roll = rng.bounded(total) as i32;
    for &(e, l) in list {
        roll -= e.def().weight as i32;
        if roll < 0 {
            return Some((e, l));
        }
    }
    None
}

/// Java's `selectEnchantment`: rolls the enchantments for an offer of
/// `cost` levels.
fn select<R: crate::world::loot::Random>(
    rng: &mut R,
    item: impl Into<Enchantee>,
    cost: u32,
    options: Options<'_>,
) -> Vec<(Enchantment, u8)> {
    let Enchantee { item, value } = item.into();
    // `Enchantable` holds any positive int; past this nothing changes.
    let ench = value.min(1 << 20) as i32;
    let mut picked = Vec::new();
    if ench == 0 {
        return picked;
    }
    let mut level = cost as i32 + 1;
    level += rng.bounded((ench / 4 + 1) as u32) as i32;
    level += rng.bounded((ench / 4 + 1) as u32) as i32;
    let f = (rng.float() + rng.float() - 1.0) * 0.15;
    level = ((level as f32 + level as f32 * f + 0.5).floor() as i32).max(1);
    let mut candidates = available(level as u32, item, options);
    if let Some(first) = weighted_pick(rng, &candidates) {
        picked.push(first);
        while rng.bounded(50) as i32 <= level {
            let (last, _) = *picked.last().expect("picked one");
            candidates.retain(|&(e, _)| match options {
                Options::Table => last.compatible(e),
                Options::RandomLoot(r) => crate::loot_data::enchantments::compatible(r, last, e),
            });
            match weighted_pick(rng, &candidates) {
                Some(next) => picked.push(next),
                None => break,
            }
            level /= 2;
        }
    }
    picked
}

/// Java's `getEnchantmentList`: what offer `slot` will apply, seeded by the
/// player's enchantment seed. A book loses one of several at random.
pub fn offer_enchants(seed: i32, item: impl Into<Enchantee>, slot: usize, cost: u32) -> Vec<(Enchantment, u8)> {
    let mut rng = JavaRandom::new(seed.wrapping_add(slot as i32) as i64);
    offer_list(&mut rng, item.into(), cost)
}

fn offer_list(rng: &mut JavaRandom, item: Enchantee, cost: u32) -> Vec<(Enchantment, u8)> {
    let mut list = select(rng, item, cost, Options::Table);
    if item.item == Item::BOOK && list.len() > 1 {
        list.remove(rng.next_bounded(list.len() as i32) as usize);
    }
    list
}

/// Java's `EnchantWithLevelsFunction` with `options: #minecraft:on_random_loot`
/// (`EnchantmentHelper.enchantItem`): `selectEnchantment` at `levels`, every
/// pick applied, and a book turned into an enchanted book. Unlike the table,
/// no enchantment is removed from a book.
pub fn enchant_with_levels<R: crate::world::loot::Random>(rng: &mut R, item: Item, levels: u32) -> (Item, Enchants) {
    let mut enchants = Enchants::NONE;
    let registry = crate::datapack::game_loot::registries();
    for (e, level) in select(rng, item, levels, Options::RandomLoot(registry.as_deref())) {
        enchants.set(e, level);
    }
    (if item == Item::BOOK { Item::ENCHANTED_BOOK } else { item }, enchants)
}

/// v1.0 second gap round R13: `EnchantWithLevelsFunction` with `options:
/// #minecraft:on_traded_equipment` (= `#non_treasure`, the table's set), as
/// the smiths', fletchers' and fishermen's trades roll it: every pick of
/// `selectEnchantment` at `levels` applied, nothing removed.
pub fn enchant_traded<R: crate::world::loot::Random>(rng: &mut R, item: Item, levels: u32) -> Enchants {
    let mut enchants = Enchants::NONE;
    for (e, level) in select(rng, item, levels, Options::Table) {
        enchants.set(e, level);
    }
    enchants
}

/// Java mob_spawn_equipment provider: non-treasure, inclusive cost
/// 5..=5+floor(17*special_multiplier).
pub fn enchant_mob_equipment(rng: &mut JavaRandom, item: Item, special: f32) -> Enchants {
    let cost = 5 + rng.next_bounded((17. * special.clamp(0., 1.)) as i32 + 1) as u32;
    let mut out = Enchants::NONE;
    for (e, level) in select(rng, item, cost, Options::Table) {
        out.set(e, level);
    }
    out
}

/// The table's three offers: level cost (0 = none) and the one
/// enchantment it shows as a clue.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Offer {
    pub cost: u32,
    pub clue: Option<(Enchantment, u8)>,
}

/// Java's `EnchantmentMenu.slotsChanged`: the offers for `item` with
/// `bookshelves` around the table.
pub fn offers(seed: i32, item: impl Into<Enchantee>, bookshelves: u32) -> [Offer; 3] {
    let item = item.into();
    let mut rng = JavaRandom::new(seed as i64);
    let mut out = [Offer::default(); 3];
    for (slot, o) in out.iter_mut().enumerate() {
        o.cost = offer_cost(&mut rng, slot, bookshelves, item);
        if o.cost < slot as u32 + 1 {
            o.cost = 0;
        }
    }
    for (slot, o) in out.iter_mut().enumerate() {
        if o.cost > 0 {
            // Java reseeds this same source for the roll, then draws the
            // clue from its remaining state (not the cost-generation state).
            let mut rng = JavaRandom::new(seed.wrapping_add(slot as i32) as i64);
            let list = offer_list(&mut rng, item, o.cost);
            if !list.is_empty() {
                o.clue = Some(list[rng.next_bounded(list.len() as i32) as usize]);
            }
        }
    }
    out
}

/// The anvil's result for `left` combined with `right` (Java's
/// `AnvilMenu.createResult`): the new stack, its level cost, and how many
/// of `right` it uses up (`None` = all of it).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AnvilResult {
    pub output: Stack,
    pub cost: u32,
    pub uses: Option<u8>,
}

/// Levels at or above which survival anvils refuse ("Too Expensive!").
pub const TOO_EXPENSIVE: u32 = 40;
/// `AnvilMenu.MAX_NAME_LENGTH`, in UTF-16 units as Java counts them.
pub const ANVIL_MAX_NAME_LENGTH: usize = 50;
/// Chance an anvil wears one step each time a survival player uses it.
pub const ANVIL_WEAR_CHANCE: f32 = 0.12;
/// `AnvilBlock.falling`: `setHurtsEntities(2.0F, 40)`.
pub const FALLING_ANVIL_DAMAGE_PER_BLOCK: f32 = 2.0;
pub const FALLING_ANVIL_MAX_DAMAGE: f32 = 40.0;

/// [`anvil_menu`] without renaming, refusing "Too Expensive!" in survival.
pub fn anvil(left: Stack, right: Option<Stack>, creative: bool) -> Option<AnvilResult> {
    anvil_any_cost(left, right, creative).filter(|r| creative || r.cost < TOO_EXPENSIVE)
}

/// [`anvil`] without the survival cost limit, for showing "Too Expensive!".
pub fn anvil_any_cost(left: Stack, right: Option<Stack>, creative: bool) -> Option<AnvilResult> {
    anvil_menu(left, right, None, creative)
}

/// `AnvilMenu.validateName`: the name box's text with control characters
/// and section signs filtered out (`StringUtil.filterText`), refused past
/// 50 characters (UTF-16 units; every name that fits them fits a stack,
/// v1.0 R15b).
pub fn valid_anvil_name(name: &str) -> Option<String> {
    let filtered: String = name.chars().filter(|&c| c != '\u{a7}' && c >= ' ' && c != '\u{7f}').collect();
    (filtered.encode_utf16().count() <= ANVIL_MAX_NAME_LENGTH).then_some(filtered)
}

/// Java's `AnvilMenu.createResult` with the name box holding `name`
/// (`None`: the box still shows the item's own name, which costs
/// nothing). A non-blank name other than the item's shown name costs a
/// level and names it; a blank box on a named item costs a level and
/// clears the name. The result ignores the survival cost limit: a cost of
/// [`TOO_EXPENSIVE`] or more shows "Too Expensive!" there. A rename alone
/// is capped at 39 levels, doesn't raise the prior-work penalty and
/// leaves the right-hand item where it is (`uses` is `Some(0)`).
pub fn anvil_menu(left: Stack, right: Option<Stack>, name: Option<&str>, creative: bool) -> Option<AnvilResult> {
    let mut out = left;
    let tax = left.repair_cost as u64 + right.map_or(0, |r| r.repair_cost as u64);
    let mut price = 0u32;
    let mut uses = None;
    if let Some(right) = right {
        // Every enchanted book carries `stored_enchantments`, empty or not.
        let book = right.item == Item::ENCHANTED_BOOK;
        let max = left.durability();
        if let Some(max) = max
            && left.own_repair(&right).unwrap_or_else(|| repairs(left.item, right.item))
        {
            let mut fix = out.damage.min(max / 4);
            if fix == 0 {
                return None;
            }
            let mut used = 0;
            while fix > 0 && used < right.count {
                out.damage -= fix;
                price += 1;
                used += 1;
                fix = out.damage.min(max / 4);
            }
            uses = Some(used);
        } else {
            if !book && (left.item.unloaded() != right.item.unloaded() || max.is_none()) {
                return None;
            }
            if let Some(max) = max
                && !book
            {
                let left_rest = max as i32 - left.damage as i32;
                // The right-hand one may last a different time.
                let right_max = right.max_damage().unwrap_or(0).min(u32::from(u16::MAX));
                let right_rest = right_max as i32 - right.damage as i32;
                let rest = left_rest + right_rest + max as i32 * 12 / 100;
                let damage = (max as i32 - rest).max(0);
                if damage < out.damage as i32 {
                    out.damage = damage as u16;
                    price += 2;
                }
            }
            let (mut any_fit, mut any_clash) = (false, false);
            for (e, level) in right.enchants.iter() {
                let have = out.enchants.level(e);
                let mut new = if have == level { level + 1 } else { have.max(level) };
                let mut fits = e.is_supported_item(left.item) || creative || left.item == Item::ENCHANTED_BOOK;
                for (other, _) in out.enchants.iter() {
                    if other != e && !e.compatible(other) {
                        fits = false;
                        price += 1;
                    }
                }
                if !fits {
                    any_clash = true;
                    continue;
                }
                any_fit = true;
                new = new.min(e.def().max_level);
                out.enchants.set(e, new);
                let per = if book { (e.def().anvil_cost / 2).max(1) } else { e.def().anvil_cost };
                price += per * new as u32;
                if left.count > 1 {
                    price = TOO_EXPENSIVE;
                }
            }
            if any_clash && !any_fit {
                return None;
            }
        }
    }
    let mut naming = 0;
    match name {
        Some(n) if !n.trim().is_empty() => {
            if n != left.display_name() {
                naming = 1;
                price += 1;
                out = out.with_name(n)?;
            }
        }
        Some(_) if left.name.as_str().is_some() => {
            naming = 1;
            price += 1;
            out = out.with_name("")?;
        }
        _ => {}
    }
    if price == 0 {
        return None;
    }
    let mut cost = (tax + price as u64).min(i32::MAX as u64) as u32;
    let only_renaming = naming == price && naming > 0;
    if only_renaming {
        cost = cost.min(TOO_EXPENSIVE - 1);
        uses = Some(0);
    }
    let prior = left.repair_cost.max(right.map_or(0, |r| r.repair_cost));
    // `calculateIncreasedRepairCost`: `min(cost * 2 + 1, Integer.MAX_VALUE)`.
    let next = if only_renaming { prior } else { (u64::from(prior) * 2 + 1).min(i32::MAX as u64) as u32 };
    out.repair_cost = next;
    Some(AnvilResult { output: out, cost, uses })
}

/// Java's anvil wear after a use: a 12% chance it turns chipped, then
/// damaged, then breaks. Returns `Some(broke)` if it changed.
pub fn wear_anvil(world: &mut crate::world::World, pos: glam::IVec3) -> Option<bool> {
    let anvil = world.get_block(pos).filter(|b| b.in_anvil_tag())?;
    if roll() >= ANVIL_WEAR_CHANCE {
        return None;
    }
    let next = anvil.anvil_damaged();
    world.set_block(pos, next.unwrap_or(Block::AIR));
    Some(next.is_none())
}

/// `FallingBlockEntity.causeFallDamage` for an anvil that fell
/// `distance` blocks: the damage it deals (whole blocks past the first,
/// two each, at most 40) and, when that's above 0, a `0.05 + 0.05 *
/// blocks` chance (`roll` in 0..1) that it lands one step more worn —
/// `Some(None)` when a damaged anvil breaks and isn't placed.
pub fn falling_anvil_landing(anvil: Block, distance: f64, roll: f32) -> (f32, Option<Option<Block>>) {
    let blocks = (distance - 1.0).ceil() as i32;
    if blocks < 0 {
        return (0.0, None);
    }
    let damage = ((blocks as f32 * FALLING_ANVIL_DAMAGE_PER_BLOCK).floor()).min(FALLING_ANVIL_MAX_DAMAGE);
    let wears = damage > 0.0 && anvil.in_anvil_tag() && roll < 0.05 + blocks as f32 * 0.05;
    (damage, wears.then(|| anvil.anvil_damaged()))
}

/// v1.10 Track 7: the repair tag of `item` (`ToolMaterial.repairItems`,
/// `ArmorMaterial.repairIngredient`, the shield's `repairable`): a spear
/// or the shield reads its tool material's, wolf armor
/// `repairs_wolf_armor`. `None` for an item repaired by an item (the
/// mace, the elytra) or by nothing.
pub fn repair_tag(item: Item) -> Option<crate::datapack::game_tags::ItemTag> {
    use crate::datapack::game_tags::ItemTag as T;
    use crate::item::{ArmorMaterial, Tier};
    if item == Item::WOLF_ARMOR {
        return Some(T::RepairsWolfArmor);
    }
    let tier = if item == Item::SHIELD {
        Some(Tier::Wood)
    } else if let Some(tier) = crate::weapons::spear_tier(item) {
        Some(tier)
    } else if let ItemKind::Tool(_, tier) = item.info().kind {
        Some(tier)
    } else {
        None
    };
    if let Some(tier) = tier {
        return Some(match tier {
            Tier::Wood => T::WoodenToolMaterials,
            Tier::Stone => T::StoneToolMaterials,
            Tier::Copper => T::CopperToolMaterials,
            Tier::Iron => T::IronToolMaterials,
            Tier::Gold => T::GoldToolMaterials,
            Tier::Diamond => T::DiamondToolMaterials,
            Tier::Netherite => T::NetheriteToolMaterials,
        });
    }
    match item.info().kind {
        ItemKind::Armor(_, m) => Some(match m {
            ArmorMaterial::Leather => T::RepairsLeatherArmor,
            ArmorMaterial::Chainmail => T::RepairsChainArmor,
            ArmorMaterial::Copper => T::RepairsCopperArmor,
            ArmorMaterial::Iron => T::RepairsIronArmor,
            ArmorMaterial::Gold => T::RepairsGoldArmor,
            ArmorMaterial::Diamond => T::RepairsDiamondArmor,
            ArmorMaterial::Netherite => T::RepairsNetheriteArmor,
            ArmorMaterial::Turtle => T::RepairsTurtleHelmet,
        }),
        _ => None,
    }
}

/// Whether `material` repairs `item` on an anvil (Java's repair tags).
/// v1.10 Track 7: a data pack's change to the item's repair tag is read
/// first (`Item.isValidRepairItem` tests `repairable`'s tag).
pub fn repairs(item: Item, material: Item) -> bool {
    // v1.13 Track 1: a mod's tool borrows a tier's mining level, not its
    // material, and its definition names no repair material.
    if crate::mods::content::owns_item(item.0) {
        return false;
    }
    if let Some(v) = repair_tag(item).and_then(|t| crate::datapack::game_tags::item(t, material)) {
        return v;
    }
    if let Some(repairs) = crate::weapons::repairs(item, material) {
        return repairs;
    }
    if item == Item::WOLF_ARMOR {
        return material == Item::ARMADILLO_SCUTE;
    }
    // v0.16 Track B: `Items.ELYTRA`'s `repairable(PHANTOM_MEMBRANE)`.
    if item == crate::content::elytra::ELYTRA {
        return material == Item::PHANTOM_MEMBRANE;
    }
    use crate::item::{ArmorMaterial, Tier};
    if item == Item::SHIELD {
        // `#wooden_planks`, as for wooden tools.
        return repairs(Item::tool(crate::item::ToolKind::Pickaxe, Tier::Wood), material);
    }
    match item.info().kind {
        ItemKind::Tool(_, tier) => match tier {
            Tier::Wood => material.block().is_some_and(|b| {
                b.is_planks()
                    || matches!(
                        b,
                        crate::world::nether_biome_blocks::CRIMSON_PLANKS
                            | crate::world::nether_biome_blocks::WARPED_PLANKS
                    )
            }),
            // `#stone_tool_materials`.
            Tier::Stone => [Block::COBBLESTONE, Block::BLACKSTONE, Block::COBBLED_DEEPSLATE]
                .iter()
                .any(|&b| material == Item::from(b)),
            Tier::Iron => material == Item::IRON_INGOT,
            Tier::Copper => material == Item::COPPER_INGOT,
            Tier::Gold => material == Item::GOLD_INGOT,
            Tier::Diamond => material == Item::DIAMOND,
            Tier::Netherite => material == Item::NETHERITE_INGOT,
        },
        ItemKind::Armor(_, m) => match m {
            ArmorMaterial::Leather => material == Item::LEATHER,
            // `#repairs_iron_armor` and `#repairs_chain_armor` both hold iron ingots.
            ArmorMaterial::Iron | ArmorMaterial::Chainmail => material == Item::IRON_INGOT,
            ArmorMaterial::Gold => material == Item::GOLD_INGOT,
            ArmorMaterial::Diamond => material == Item::DIAMOND,
            ArmorMaterial::Netherite => material == Item::NETHERITE_INGOT,
            ArmorMaterial::Turtle => material == Item::TURTLE_SCUTE,
            ArmorMaterial::Copper => material == Item::COPPER_INGOT,
        },
        _ => false,
    }
}

/// Java's `/enchant` on the held stack: the level can't pass the
/// enchantment's maximum, the item must take it and it must not clash with
/// what's already there. A plain book becomes an enchanted book holding it.
pub fn command(held: Option<Stack>, e: Enchantment, level: u8) -> Result<Stack, String> {
    let mut stack = held.ok_or("no item held")?;
    let name = e.describe(level);
    if level > e.def().max_level {
        return Err(format!("{level} is higher than the maximum level of {} for {}", e.def().max_level, e.def().name));
    }
    if stack.item == Item::BOOK && stack.count == 1 {
        stack.item = Item::ENCHANTED_BOOK;
    } else if stack.item != Item::ENCHANTED_BOOK && !e.fits(stack.item) || stack.item == Item::BOOK {
        return Err(format!("{} cannot support {name}", stack.item.name()));
    }
    if let Some((other, _)) = stack.enchants.iter().find(|&(o, _)| !e.compatible(o) && o != e) {
        return Err(format!("{name} conflicts with {}", other.describe(stack.enchants.level(other))));
    }
    stack.enchants.set(e, level);
    Ok(stack)
}

/// Mobs that smite and bane of arthropods hit harder.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Creature {
    Undead,
    Arthropod,
    Other,
}

/// Extra melee damage from the held weapon's enchantments (Java 1.21:
/// sharpness 0.5 per level + 0.5; smite and bane 2.5 per level).
pub fn damage_bonus(held: Enchants, target: Creature) -> f32 {
    let sharp = held.level(Enchantment::Sharpness);
    let bonus = if sharp > 0 { 0.5 * sharp as f32 + 0.5 } else { 0.0 };
    bonus + creature_damage_bonus(held, target)
}

/// The part of [`damage_bonus`] the target decides: Smite's 2.5 a level
/// against `#sensitive_to_smite` and Bane of Arthropods' against
/// `#sensitive_to_bane_of_arthropods`.
pub fn creature_damage_bonus(held: Enchants, target: Creature) -> f32 {
    match target {
        Creature::Undead => 2.5 * held.level(Enchantment::Smite) as f32,
        Creature::Arthropod => 2.5 * held.level(Enchantment::BaneOfArthropods) as f32,
        Creature::Other => 0.0,
    }
}

/// Extra mining speed from efficiency (Java: level² + 1, on the right tool).
pub fn efficiency_bonus(held: Enchants) -> f32 {
    let level = held.level(Enchantment::Efficiency) as f32;
    if level > 0.0 { level * level + 1.0 } else { 0.0 }
}

/// Whether a use wears the item: unbreaking skips most of them (tools and
/// weapons wear 1 in (level + 1) times; armor 60% + 40% / (level + 1)).
pub fn wears(enchants: Enchants, armor: bool, roll: f32) -> bool {
    let level = enchants.level(Enchantment::Unbreaking) as f32;
    if level == 0.0 {
        return true;
    }
    let chance = if armor { 0.6 + 0.4 / (level + 1.0) } else { 1.0 / (level + 1.0) };
    roll < chance
}

/// Java's enchantment protection factor of the worn armor against `cause`
/// (each enchantment's `minecraft:damage_protection` effect): Protection 1
/// per level, Fire, Blast and Projectile Protection 2 against `#is_fire`,
/// `#is_explosion` and `#is_projectile`, Feather Falling 3 against
/// `#is_fall`; none of them against `#bypasses_invulnerability`.
pub fn protection_factor(armor: &[Option<Stack>; 4], cause: crate::simulation::damage::Cause) -> u32 {
    use crate::simulation::damage::DamageTag as Tag;
    use Enchantment as E;
    if cause.is(Tag::BypassesInvulnerability) {
        return 0;
    }
    let mut epf = 0;
    for e in armor.iter().flatten().map(|s| s.enchants) {
        epf += e.level(E::Protection) as u32;
        epf += 2 * e.level(E::FireProtection) as u32 * cause.is(Tag::IsFire) as u32;
        epf += 2 * e.level(E::BlastProtection) as u32 * cause.is(Tag::IsExplosion) as u32;
        epf += 2 * e.level(E::ProjectileProtection) as u32 * cause.is(Tag::IsProjectile) as u32;
        epf += 3 * e.level(E::FeatherFalling) as u32 * cause.is(Tag::IsFall) as u32;
    }
    epf
}

/// Damage left after enchantment protection, capped at 80%
/// (`LivingEntity.getDamageAfterMagicAbsorb`'s last step and
/// `CombatRules.getDamageAfterMagicAbsorb`): `#bypasses_effects` and
/// `#bypasses_enchantments` damage is not reduced.
pub fn protect(amount: f32, armor: &[Option<Stack>; 4], cause: impl Into<crate::simulation::damage::Cause>) -> f32 {
    use crate::simulation::damage::DamageTag as Tag;
    let cause = cause.into();
    if cause.is(Tag::BypassesEffects) || cause.is(Tag::BypassesEnchantments) {
        return amount;
    }
    let epf = protection_factor(armor, cause).min(20);
    amount * (1.0 - epf as f32 / 25.0)
}

/// The highest level of `e` across the worn armor.
/// v1.8 Track 6: an enchantment's levels summed over the worn pieces, as
/// each piece's attribute modifier adds up (`EnchantmentAttributeEffect`).
pub fn armor_levels(armor: &[Option<Stack>; 4], e: Enchantment) -> u32 {
    armor.iter().flatten().map(|s| u32::from(s.enchants.level(e))).sum()
}

pub fn armor_level(armor: &[Option<Stack>; 4], e: Enchantment) -> u8 {
    armor.iter().flatten().map(|s| s.enchants.level(e)).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::{ArmorMaterial, Tier};

    fn sword() -> Item {
        Item::tool(ToolKind::Sword, Tier::Diamond)
    }

    #[test]
    fn levels_pack_and_round_trip() {
        let mut e = Enchants::NONE.with(Enchantment::Sharpness, 5).with(Enchantment::VanishingCurse, 1);
        assert_eq!(e.level(Enchantment::Sharpness), 5);
        assert_eq!(e.level(Enchantment::Smite), 0);
        e.set(Enchantment::Sharpness, 3);
        assert_eq!(e.iter().collect::<Vec<_>>(), vec![(Enchantment::Sharpness, 3), (Enchantment::VanishingCurse, 1)]);
        assert_eq!(Enchants::from_hex(&e.to_hex()), Some(e));
        assert_eq!(Enchants::from_hex(""), Some(Enchants::NONE));
        assert_eq!(Enchants::from_hex("zz"), None);
        assert_eq!(Enchantment::ALL[26], Enchantment::VanishingCurse);
    }

    /// v1.0 Track 5: Soul Speed's two bits are the top of the `u128`, so
    /// every other level keeps its bits and older saves (with those bits
    /// clear) read as they did.
    #[test]
    fn soul_speed_has_the_last_two_save_bits() {
        assert_eq!(Enchantment::ALL[42], Enchantment::SoulSpeed);
        assert_eq!(Enchants::max_stored(Enchantment::SoulSpeed), 3);
        assert_eq!(Enchants::max_stored(Enchantment::WindBurst), 7);
        let all = Enchantment::ALL.into_iter().fold(Enchants::NONE, |a, e| a.with(e, 7));
        assert_eq!(all.0, u128::MAX, "every bit is used");
        for e in Enchantment::ALL {
            assert_eq!(all.level(e), Enchants::max_stored(e), "{e:?}");
        }
        let soul = Enchants::NONE.with(Enchantment::SoulSpeed, 3);
        assert_eq!(soul.0, 3 << 126);
        assert_eq!(soul.iter().collect::<Vec<_>>(), [(Enchantment::SoulSpeed, 3)]);
        assert_eq!(Enchants::from_hex(&soul.to_hex()), Some(soul));
        let mixed = soul.with(Enchantment::WindBurst, 3).with(Enchantment::SoulSpeed, 2);
        assert_eq!(mixed.level(Enchantment::WindBurst), 3);
        assert_eq!(mixed.level(Enchantment::SoulSpeed), 2);
        assert_eq!(mixed.with(Enchantment::SoulSpeed, 0), Enchants::NONE.with(Enchantment::WindBurst, 3));
        // A v0.18 save's hex (Wind Burst III, Sharpness V) reads unchanged.
        let old = Enchants::NONE.with(Enchantment::WindBurst, 3).with(Enchantment::Sharpness, 5);
        assert_eq!(Enchants::from_hex(&format!("{:x}", old.0)), Some(old));
        assert_eq!(Enchantment::from_name("soul_speed"), Some(Enchantment::SoulSpeed));
        assert_eq!(Enchantment::SoulSpeed.describe(3), "Soul Speed III");
        let d = Enchantment::SoulSpeed.def();
        assert!(d.treasure && !d.curse && !Enchantment::SoulSpeed.on_random_loot());
        assert!(Enchantment::SoulSpeed.compatible(Enchantment::FrostWalker));
        assert!(Enchantment::SoulSpeed.compatible(Enchantment::DepthStrider));
    }

    #[test]
    fn names_and_numerals() {
        assert_eq!(Enchantment::Sharpness.describe(5), "Sharpness V");
        assert_eq!(Enchantment::Mending.describe(1), "Mending");
        assert_eq!(Enchantment::BaneOfArthropods.describe(2), "Bane of Arthropods II");
        assert_eq!(Enchantment::from_name("silk_touch"), Some(Enchantment::SilkTouch));
        assert_eq!(Enchantment::from_name("binding_curse"), Some(Enchantment::BindingCurse));
    }

    #[test]
    fn java_random_matches_the_jdk() {
        // new java.util.Random(42): nextInt() = -1170105035,
        // nextInt(10) = 3 (second call), nextFloat() = 0.6832234 (third).
        let mut r = JavaRandom::new(42);
        assert_eq!(r.next_int(), -1170105035);
        let mut r = JavaRandom::new(42);
        assert_eq!(r.next_bounded(10), 0);
        assert_eq!(r.next_bounded(10), 3);
        let mut r = JavaRandom::new(0);
        assert_eq!(r.next_int(), -1155484576);
    }

    #[test]
    fn exclusive_sets() {
        use Enchantment as E;
        assert!(!E::Sharpness.compatible(E::Smite));
        assert!(!E::Protection.compatible(E::BlastProtection));
        assert!(!E::SilkTouch.compatible(E::Fortune));
        assert!(!E::Infinity.compatible(E::Mending));
        assert!(E::Sharpness.compatible(E::Looting));
        assert!(!E::Sharpness.compatible(E::Sharpness));
    }

    /// `getAvailableEnchantmentResults` streams the options holder set, so
    /// the weighted pick walks `#non_treasure` (or `#on_random_loot`) in tag
    /// order: Luck of the Sea before Lure, the trident's before the
    /// crossbow's, and the curses, Frost Walker and Mending last.
    #[test]
    fn rolls_walk_the_options_in_tag_order() {
        for (options, order) in [(Options::Table, &NON_TREASURE[..]), (Options::RandomLoot(None), &ON_RANDOM_LOOT[..])]
        {
            for power in [1, 15, 30, 50] {
                let got: Vec<_> = available(power, Item::BOOK, options).into_iter().map(|(e, _)| e).collect();
                let want: Vec<_> = order.iter().copied().filter(|e| got.contains(e)).collect();
                assert_eq!(got, want, "{options:?} at {power}");
            }
        }
        let at = |power| {
            available(power, Item::BOOK, Options::RandomLoot(None)).into_iter().map(|(e, _)| e).collect::<Vec<_>>()
        };
        let rod = at(30);
        let (luck, lure) = (
            rod.iter().position(|&e| e == Enchantment::LuckOfTheSea),
            rod.iter().position(|&e| e == Enchantment::Lure),
        );
        assert!(luck.is_some() && luck < lure, "{rod:?}");
        assert_eq!(at(50).last(), Some(&Enchantment::Mending), "Mending (25..=75) closes the list");
    }

    #[test]
    fn clues_continue_the_offer_roll_and_seeds_wrap_as_java_ints() {
        use Enchantment as E;
        let pick = Item::tool(ToolKind::Pickaxe, Tier::Iron);
        // EnchantmentMenu reseeds for each roll and uses its next random
        // draw for the clue, after selection has consumed its draws.
        assert_eq!(
            offers(0, pick, 15),
            [
                Offer { cost: 8, clue: Some((E::Unbreaking, 2)) },
                Offer { cost: 13, clue: Some((E::Unbreaking, 2)) },
                Offer { cost: 30, clue: Some((E::Efficiency, 4)) },
            ]
        );
        assert_eq!(offer_enchants(i32::MAX, pick, 1, 30), offer_enchants(i32::MIN, pick, 0, 30));
    }

    #[test]
    fn table_offers_follow_java_costs() {
        let pick = Item::tool(ToolKind::Pickaxe, Tier::Iron);
        for seed in 0..200 {
            let o = offers(seed, pick, 15);
            // With 15 shelves the bottom offer is always 30.
            assert_eq!(o[2].cost, 30);
            assert!((2..=10).contains(&o[0].cost), "{o:?}");
            for (slot, offer) in o.iter().enumerate() {
                let list = offer_enchants(seed, pick, slot, offer.cost);
                assert!(!list.is_empty());
                assert!(list.contains(&offer.clue.unwrap()), "the clue is one of them");
                for (e, _) in &list {
                    assert!(e.is_primary_item(pick) && !e.def().treasure, "{e:?}");
                }
                for (i, (a, _)) in list.iter().enumerate() {
                    assert!(list[i + 1..].iter().all(|(b, _)| a.compatible(*b)));
                }
            }
        }
        // No shelves: costs stay low.
        assert!(offers(7, pick, 0).iter().all(|o| o.cost <= 8));
        // Unenchantable things get no offers.
        assert!(offers(7, Item::STICK, 15).iter().all(|o| o.cost == 0 && o.clue.is_none()));
    }

    #[test]
    fn crossbows_enchant_with_crossbow_and_durability_enchantments_without_bow_ones() {
        for item in [Item::CROSSBOW, Item::CHARGED_CROSSBOW] {
            assert!(table_accepts(Stack::new(item, 1)));
            assert!(!table_accepts(Stack {
                enchants: Enchants::NONE.with(Enchantment::Unbreaking, 1),
                ..Stack::new(item, 1)
            }));
            let mut seen = std::collections::BTreeSet::new();
            for seed in 0..400 {
                for (slot, offer) in offers(seed, item, 30).into_iter().enumerate() {
                    if let Some((clue, _)) = offer.clue {
                        assert!(clue.fits(item), "{clue:?}");
                        let list = offer_enchants(seed, item, slot, offer.cost);
                        assert!(!list.is_empty());
                        assert!(list.iter().all(|(e, _)| e.fits(item)));
                        // Multishot and piercing never share a crossbow.
                        assert!(
                            !(list.iter().any(|(e, _)| *e == Enchantment::Multishot)
                                && list.iter().any(|(e, _)| *e == Enchantment::Piercing))
                        );
                        seen.extend(list.iter().map(|(e, _)| *e as u8));
                    }
                }
            }
            for e in [Enchantment::Unbreaking, Enchantment::Multishot, Enchantment::Piercing, Enchantment::QuickCharge]
            {
                assert!(seen.contains(&(e as u8)), "{e:?} never rolled on {item:?}");
            }
            for e in [Enchantment::Power, Enchantment::Punch, Enchantment::Flame, Enchantment::Infinity] {
                assert!(!e.fits(item));
            }
        }
    }

    #[test]
    fn level_thirty_books_can_roll_high_levels() {
        let mut best = 0;
        for seed in 0..400 {
            for (e, l) in offer_enchants(seed, Item::BOOK, 2, 30) {
                if e == Enchantment::Sharpness {
                    best = best.max(l);
                }
            }
        }
        assert_eq!(best, 4, "sharpness IV is the most a 30-level table gives");
    }

    #[test]
    fn anvil_combines_and_repairs() {
        let sharp3 = Stack { enchants: Enchants::NONE.with(Enchantment::Sharpness, 3), ..Stack::new(sword(), 1) };
        let r = anvil(sharp3, Some(sharp3), false).unwrap();
        assert_eq!(r.output.enchants.level(Enchantment::Sharpness), 4);
        assert_eq!(r.cost, 4, "sharpness costs 1 per level");
        assert_eq!(r.output.repair_cost, 1);

        // A book halves the per-level price (min 1); levels cap at the max.
        let book =
            Stack { enchants: Enchants::NONE.with(Enchantment::Looting, 3), ..Stack::new(Item::ENCHANTED_BOOK, 1) };
        let r = anvil(Stack::new(sword(), 1), Some(book), false).unwrap();
        assert_eq!((r.output.enchants.level(Enchantment::Looting), r.cost), (3, 6));
        assert_eq!(
            anvil(Stack::new(Item::BOOK, 1), Some(book), false),
            None,
            "plain books do not store enchantments on an anvil"
        );
        assert!(anvil(Stack::new(Item::ENCHANTED_BOOK, 1), Some(book), false).is_some());

        // Conflicts cost one each and add nothing.
        let smite =
            Stack { enchants: Enchants::NONE.with(Enchantment::Smite, 1), ..Stack::new(Item::ENCHANTED_BOOK, 1) };
        assert_eq!(anvil(sharp3, Some(smite), false), None);

        // Material repair: a quarter of the durability per ingot.
        let worn = Stack { damage: 1000, ..Stack::new(sword(), 1) };
        let r = anvil(worn, Some(Stack::new(Item::DIAMOND, 5)), false).unwrap();
        assert_eq!((r.output.damage, r.cost, r.uses), (1000 - 390 * 2 - 220, 3, Some(3)));
        assert_eq!(anvil(Stack::new(sword(), 1), Some(Stack::new(Item::DIAMOND, 1)), false), None);

        // Two worn swords: both remainders plus 12%.
        let a = Stack { damage: 1500, ..Stack::new(sword(), 1) };
        let r = anvil(a, Some(a), false).unwrap();
        assert_eq!((r.output.damage, r.cost), (1561 - (61 + 61 + 187), 2));

        // Prior work makes it too expensive.
        let used = Stack { repair_cost: 39, ..sharp3 };
        assert_eq!(anvil(used, Some(sharp3), false), None);
        assert!(anvil(used, Some(sharp3), true).is_some(), "creative ignores the limit");

        // Unrelated items don't combine.
        let boots = Stack::new(Item::armor(ArmorPiece::Boots, ArmorMaterial::Iron), 1);
        assert_eq!(anvil(boots, Some(Stack::new(sword(), 1)), false), None);

        // Netherite gear repairs with Netherite ingots, not diamonds, and
        // has Java's enchantability 15.
        let chest = Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Netherite);
        let worn = Stack { damage: 300, ..Stack::new(chest, 1) };
        let r = anvil(worn, Some(Stack::new(Item::NETHERITE_INGOT, 4)), false).unwrap();
        assert_eq!((r.output.damage, r.uses), (0, Some(3)), "148 per ingot");
        assert_eq!(anvil(worn, Some(Stack::new(Item::DIAMOND, 4)), false), None);
        assert_eq!((enchantability(chest), enchantability(Item::tool(ToolKind::Axe, Tier::Netherite))), (15, 15));
    }

    #[test]
    fn nether_planks_repair_wooden_tools_without_becoming_fuel() {
        use crate::item::Tier;
        use crate::world::nether_biome_blocks as nb;
        for planks in [nb::CRIMSON_PLANKS, nb::WARPED_PLANKS] {
            for kind in [ToolKind::Sword, ToolKind::Pickaxe, ToolKind::Axe, ToolKind::Shovel, ToolKind::Hoe] {
                let tool = Item::tool(kind, Tier::Wood);
                let worn = Stack { damage: 20, ..Stack::new(tool, 1) };
                let result = anvil(worn, Some(Stack::new(planks, 1)), false).unwrap();
                assert_eq!((result.output.damage, result.cost, result.uses), (6, 1, Some(1)));
            }
            assert_eq!(crate::world::furnace::burn_time(planks.into()), None);
            assert_eq!(planks.fire_odds(), (0, 0));
        }
    }

    #[test]
    fn protection_and_damage_math() {
        let mut armor = [None; 4];
        let prot4 = Enchants::NONE.with(Enchantment::Protection, 4);
        let boots = Item::armor(ArmorPiece::Boots, ArmorMaterial::Diamond);
        armor[3] = Some(Stack { enchants: prot4.with(Enchantment::FeatherFalling, 4), ..Stack::new(boots, 1) });
        use crate::simulation::damage::Cause;
        assert_eq!(protection_factor(&armor, Cause::FALL), 16);
        assert_eq!(protection_factor(&armor, Cause::mob("was slain by a zombie")), 4);
        assert!((protect(10.0, &armor, Cause::FALL) - 3.6).abs() < 1e-5);
        let held = Enchants::NONE.with(Enchantment::Sharpness, 5);
        assert_eq!(damage_bonus(held, Creature::Other), 3.0);
        assert_eq!(damage_bonus(Enchants::NONE.with(Enchantment::Smite, 5), Creature::Undead), 12.5);
        assert_eq!(efficiency_bonus(Enchants::NONE.with(Enchantment::Efficiency, 5)), 26.0);
        assert!(wears(Enchants::NONE, false, 0.99));
        assert!(!wears(Enchants::NONE.with(Enchantment::Unbreaking, 3), false, 0.3));
    }
}

#[cfg(test)]
mod loot_metadata_tests {
    use super::*;
    #[test]
    fn appended_book_enchantments_preserve_old_save_indices_and_roundtrip() {
        assert_eq!(Enchantment::QuickCharge as u8, 32);
        assert_eq!(Enchantment::Loyalty as u8, 33);
        assert_eq!(Enchantment::Lunge as u8, 39);
        assert_eq!(Enchantment::SwiftSneak as u8, 40);
        let legs = Item::armor(ArmorPiece::Leggings, crate::item::ArmorMaterial::Iron);
        assert!(Enchantment::SwiftSneak.fits(legs));
        assert!(!Enchantment::SwiftSneak.fits(Item::armor(ArmorPiece::Boots, crate::item::ArmorMaterial::Iron)));
        assert!(Enchantment::SwiftSneak.def().treasure);
        assert_eq!(Enchantment::from_name("swift_sneak"), Some(Enchantment::SwiftSneak));
        let sneaky = Enchants::NONE.with(Enchantment::SwiftSneak, 3).with(Enchantment::Lunge, 2);
        assert_eq!(Enchants::from_hex(&sneaky.to_hex()), Some(sneaky));
        // Neither the table nor random loot offers it.
        for power in 1..=100 {
            assert!(!available(power, legs, Options::Table).iter().any(|(e, _)| *e == Enchantment::SwiftSneak));
            assert!(
                !available(power, Item::BOOK, Options::RandomLoot(None))
                    .iter()
                    .any(|(e, _)| *e == Enchantment::SwiftSneak)
            );
        }
        let old = Enchants::NONE.with(Enchantment::Mending, 1).with(Enchantment::QuickCharge, 3);
        assert_eq!(Enchants::from_hex(&old.to_hex()), Some(old));
        let book = old.with(Enchantment::Density, 5).with(Enchantment::Lunge, 3);
        assert_eq!(Enchants::from_hex(&book.to_hex()), Some(book));
        assert!(book.lines().iter().any(|(line, _)| line == "Density V"));
        assert!(!Enchantment::Loyalty.fits(Item::tool(ToolKind::Sword, crate::item::Tier::Iron)));
        assert!(Enchantment::Loyalty.fits(Item::ENCHANTED_BOOK));
        assert!(!Enchantment::Riptide.compatible(Enchantment::Loyalty));
    }
}
