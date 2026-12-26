//! Items: anything that can sit in an inventory slot.
//!
//! Ids below 256 are the block with the same id, so a `Block` converts to an
//! `Item` for free and old saves (which stored block ids) still load. Ids from
//! [`FIRST_ITEM`] up are tools, materials and food, described by a static
//! table like the block registry. Extended block items use `BLOCK_ITEM_BASE +
//! state_id`, keeping the established materials/tools/potions IDs intact.
//! Honey uses explicitly reserved item 1072 for its block (see `from_block`).

use crate::world::block::{Block, RenderKind, tex};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[repr(transparent)]
pub struct Item(pub u16);

/// First id that isn't a block.
pub const FIRST_ITEM: u16 = 256;
/// Extended block items occupy a disjoint range, preserving every existing item ID.
pub const BLOCK_ITEM_BASE: u16 = 0x8000;
const _: () = assert!(BLOCK_ITEM_BASE as usize + crate::world::block::STATE_CAPACITY <= u16::MAX as usize + 1);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ToolKind {
    Pickaxe,
    Shovel,
    Axe,
    Hoe,
    Sword,
}

/// Tool material, from worst to best harvest level (gold is fast but weak).
/// Netherite only comes from upgrading diamond gear at a smithing table.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Tier {
    Wood,
    Stone,
    Iron,
    Gold,
    Diamond,
    Netherite,
    /// Java 26.3 copper tools (appended; not in the original `FIRST_TOOL` block).
    Copper,
}

impl Tier {
    pub const ALL: [Tier; 7] =
        [Tier::Wood, Tier::Stone, Tier::Iron, Tier::Gold, Tier::Diamond, Tier::Netherite, Tier::Copper];

    /// Which blocks the tier can harvest: 0 wood/gold, 1 stone, 2 iron, 3
    /// diamond, 4 Netherite (everything diamond can).
    pub fn level(self) -> u8 {
        match self {
            Tier::Wood | Tier::Gold => 0,
            // Java's `incorrect_for_copper_tool` matches the stone tag.
            Tier::Stone | Tier::Copper => 1,
            Tier::Iron => 2,
            Tier::Diamond => 3,
            Tier::Netherite => 4,
        }
    }

    /// Mining speed multiplier on blocks the tool is suited to.
    pub fn speed(self) -> f32 {
        match self {
            Tier::Wood => 2.0,
            Tier::Stone => 4.0,
            Tier::Copper => 5.0,
            Tier::Iron => 6.0,
            Tier::Diamond => 8.0,
            Tier::Netherite => 9.0,
            Tier::Gold => 12.0,
        }
    }

    /// Uses before the tool breaks.
    pub fn durability(self) -> u16 {
        match self {
            Tier::Wood => 59,
            Tier::Stone => 131,
            Tier::Copper => 190,
            Tier::Iron => 250,
            Tier::Diamond => 1561,
            Tier::Netherite => 2031,
            Tier::Gold => 32,
        }
    }
}

/// Where a piece of armor is worn; also its armor slot index.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ArmorPiece {
    Helmet,
    Chestplate,
    Leggings,
    Boots,
}

impl ArmorPiece {
    pub const ALL: [ArmorPiece; 4] =
        [ArmorPiece::Helmet, ArmorPiece::Chestplate, ArmorPiece::Leggings, ArmorPiece::Boots];
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ArmorMaterial {
    Leather,
    Iron,
    Gold,
    Diamond,
    Netherite,
    Turtle,
    /// Java 26.3 copper armor (appended; ids in the copper equipment range).
    Copper,
    /// `ArmorMaterials.CHAINMAIL` (appended; ids 1550–1553, see `crate::equipment`).
    Chainmail,
}

impl ArmorMaterial {
    /// Materials with all four humanoid pieces.
    pub const ALL: [ArmorMaterial; 7] = [
        ArmorMaterial::Leather,
        ArmorMaterial::Iron,
        ArmorMaterial::Gold,
        ArmorMaterial::Diamond,
        ArmorMaterial::Netherite,
        ArmorMaterial::Copper,
        ArmorMaterial::Chainmail,
    ];

    /// Armor points (half chestplates on the HUD) per piece, as in Minecraft.
    pub fn defense(self, piece: ArmorPiece) -> u8 {
        let points = match self {
            ArmorMaterial::Leather => [1, 3, 2, 1],
            ArmorMaterial::Copper => [2, 4, 3, 1],
            ArmorMaterial::Chainmail => [2, 5, 4, 1],
            ArmorMaterial::Gold => [2, 5, 3, 1],
            ArmorMaterial::Turtle => [2, 6, 5, 2],
            ArmorMaterial::Iron => [2, 6, 5, 2],
            ArmorMaterial::Diamond | ArmorMaterial::Netherite => [3, 8, 6, 3],
        };
        points[piece as usize]
    }

    /// Hits a piece takes before breaking.
    pub fn durability(self, piece: ArmorPiece) -> u16 {
        let base = match self {
            ArmorMaterial::Leather => 5,
            ArmorMaterial::Gold => 7,
            ArmorMaterial::Copper => 11,
            ArmorMaterial::Iron | ArmorMaterial::Chainmail => 15,
            ArmorMaterial::Diamond => 33,
            ArmorMaterial::Netherite => 37,
            ArmorMaterial::Turtle => 25,
        };
        base * [11, 16, 15, 13][piece as usize]
    }

    /// Armor toughness per piece: lets armor hold up against big hits (see
    /// `survival::armor_reduce`).
    pub fn toughness(self) -> f32 {
        match self {
            ArmorMaterial::Diamond => 2.0,
            ArmorMaterial::Netherite => 3.0,
            _ => 0.0,
        }
    }

    /// Share of knockback each piece shrugs off.
    pub fn knockback_resistance(self) -> f32 {
        if self == ArmorMaterial::Netherite { 0.1 } else { 0.0 }
    }

    /// `ArmorType.BODY` defense: the armor a horse or nautilus gains from
    /// body armor of this material (`ArmorMaterial.createAttributes(BODY)`).
    pub fn body_defense(self) -> u8 {
        match self {
            ArmorMaterial::Leather => 3,
            ArmorMaterial::Copper | ArmorMaterial::Chainmail => 4,
            ArmorMaterial::Iron | ArmorMaterial::Turtle => 5,
            ArmorMaterial::Gold => 7,
            ArmorMaterial::Diamond => 11,
            ArmorMaterial::Netherite => 19,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ItemKind {
    /// Places this block.
    Block(Block),
    Tool(ToolKind, Tier),
    Armor(ArmorPiece, ArmorMaterial),
    /// Restores `hunger` half-drumsticks and `saturation` points when eaten.
    Food {
        hunger: u8,
        saturation: f32,
    },
    /// Draw by holding right-click and release to shoot an arrow.
    Bow,
    Shears,
    /// Lights a Nether portal frame.
    FlintAndSteel,
    /// Casts a bobber and reels it back in.
    FishingRod,
    /// Drunk like food is eaten (see `crate::potion`).
    Potion(crate::potion::Potion),
    /// Crafting ingredient or mob drop with no use of its own.
    Material,
}

/// How an item's inventory icon is drawn (see `render::item_sprites`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sprite {
    Stick,
    Shears,
    /// v1.14 Track 7: a goat horn.
    Horn,
    Bowl(Option<[u8; 3]>),
    /// A white egg.
    Egg,
    /// v0.15 Track D: a blue or brown egg, by shell colour.
    TintedEgg([u8; 3]),
    /// v0.18 Track 4: a spawn egg, by base and spot colour.
    SpawnEgg([u8; 3], [u8; 3]),
    /// v0.15 Track D: a spectral arrow, with a glowing gold head.
    SpectralArrow,
    /// v0.15 Track D: an armor trim smithing template, by `TrimPattern` index.
    TrimTemplate(u8),
    /// A compass face; the needle direction is a separate texture frame.
    Compass,
    /// A clock face; the sun's position is a separate texture frame.
    Clock,
    /// Original folded parchment.
    Map(bool),
    /// An orange carrot.
    Carrot,
    /// A brown potato. `baked` is darker; `poison` is greenish.
    Potato {
        baked: bool,
        poison: bool,
    },
    /// A pumpkin pie.
    Pie,
    /// A slice of cake, as an item icon.
    Cake,
    /// A fishing rod: a stick with a line.
    FishingRod,
    /// A cod or salmon, raw or cooked.
    Fish {
        salmon: bool,
        cooked: bool,
    },
    Lump([u8; 3]),
    Ingot([u8; 3]),
    Gem([u8; 3]),
    Apple,
    /// An apple with a golden skin.
    GoldenApple,
    /// The golden apple with violet sparkles (its glint is drawn by the HUD).
    EnchantedGoldenApple,
    Bread,
    /// Raw or cooked cut of meat: flesh colour and fat colour.
    Meat([u8; 3], [u8; 3]),
    Drumstick([u8; 3]),
    Bone,
    String,
    /// A minecart, tinted for chest, hopper and TNT carts.
    Minecart([u8; 3]),
    Boat([u8; 3], bool),
    Saddle,
    SteeringStick([u8; 3]),
    Feather,
    Powder([u8; 3]),
    Leather,
    Arrow,
    Seeds,
    Wheat,
    MelonSlice,
    Bed,
    ColoredBed([u8; 3]),
    Bow,
    FlintAndSteel,
    Nugget([u8; 3]),
    /// An iron bucket, empty or holding this colour of fluid.
    Bucket(Option<[u8; 3]>),
    TadpoleBucket,
    ArmadilloScute,
    Brush,
    WolfArmor,
    Door,
    /// A blaze rod: a glowing yellow stick.
    Rod([u8; 3]),
    /// A glossy sphere (ender pearl): body colour and highlight.
    Pearl([u8; 3], [u8; 3]),
    /// A knobbly red nether wart.
    Wart,
    /// A glossy red spider eye.
    SpiderEye,
    FermentedSpiderEye,
    /// A melon slice with a gold rind and sparkles.
    GlisteringMelon,
    Paper,
    /// A book with this cover colour.
    Book([u8; 3]),
    /// An ender pearl turned green with a slit pupil.
    EnderEye,
    /// A smithing template: a chipped tablet with a gem set in it.
    Template,
    /// A glass bottle, empty or holding liquid of this colour.
    Bottle(Option<[u8; 3]>),
    /// A wide flask for a splash potion, with a gunpowder-grey rim.
    SplashBottle([u8; 3]),
    Tool(ToolKind, Tier),
    Armor(ArmorPiece, ArmorMaterial),
    /// A crossbow, drawn with a bolt in it once `loaded`.
    Crossbow {
        loaded: bool,
    },
    /// v1.0 second gap round R3: a crossbow loaded with a firework rocket
    /// (Java's `item/crossbow_firework`).
    CrossbowFirework,
    /// v1.1 Track 7: a bow drawn back, stage 0 to 2 (Java's
    /// `item/bow_pulling_0` to `_2`).
    BowPulling(u8),
    /// v1.1 Track 7: a crossbow being loaded, stage 0 to 2 (Java's
    /// `item/crossbow_pulling_0` to `_2`).
    CrossbowPulling(u8),
    /// v1.14 Track 19: a fishing rod whose line is out (Java's
    /// `item/fishing_rod_cast`).
    FishingRodCast,
    /// v1.1 Track 7: a tipped arrow whose head is this potion colour (Java's
    /// `tipped_arrow_head` layer tinted, under `tipped_arrow_base`).
    TintedArrow([u8; 3]),
    /// v1.1 Track 7: a lingering potion holding liquid of this colour (Java's
    /// `potion_overlay` tinted, under the `lingering_potion` bottle).
    LingeringBottle([u8; 3]),
    /// A plump square cushion of this colour.
    Cushion([u8; 3]),
    /// The v0.12 decorations: item frame, glow item frame, painting, armor stand.
    Decor(u8),
    /// A shield; the totem of undying follows it.
    Shield,
    Totem,
    PotterySherd(u8),
    /// v0.16: a music disc (its song index tints the label).
    MusicDisc(u8),
    EchoShard,
    DiscFragment,
    /// The recovery compass's face; its needle is a separate frame.
    RecoveryCompass,
    /// v0.16 weapons (`crate::weapons`): 0 trident, 1 mace, 2–8 spears from
    /// wood to netherite.
    Weapon(u8),
    /// v0.16 Track C: a trial key (`true`: ominous).
    TrialKey(bool),
    BreezeRod,
    WindCharge,
    /// An ominous bottle; the amplifier adds pips.
    OminousBottle(u8),
    /// Horse armor of this material (barding seen from the side).
    HorseArmor(ArmorMaterial),
    /// Nautilus armor of this material (a spiral shell plate).
    NautilusArmor(ArmorMaterial),
    /// v0.14: a harness of this colour (`content::harness`).
    Harness([u8; 3]),
    /// The Bottle o' Enchanting: a round flask of sparkling blue-green liquid.
    ExperienceBottle,
    /// v0.14: a bundle of this leather colour (`content::bundle`).
    Bundle([u8; 3]),
    /// v0.15 Track B: a brass spyglass (`content::spyglass`).
    Spyglass,
    /// v0.15 Track B: the book and quill and the written book.
    WritableBook,
    WrittenBook,
    /// v0.15 Track B: a pattern item's sheet showing pattern item `i` of
    /// `content::banner_patterns::PATTERN_ITEMS`.
    BannerPattern(u8),
    /// v0.16 Track B: folded grey-violet wings (`content::elytra`).
    Elytra,
    /// v0.16 Track B: a paper rocket with a fuse (`content::fireworks`).
    FireworkRocket,
    /// v0.16 Track B: a pale star ball, tinted by its colours.
    FireworkStar,
    /// v0.16 Track C: the Wither's Nether star.
    NetherStar,
    /// v1.0 gap track 6: the back and the front of an open bundle of this
    /// colour, drawn behind and over its selected stack in a slot.
    BundleOpenBack([u8; 3]),
    BundleOpenFront([u8; 3]),
    /// v1.9 Track 3: a chipped ball of pale ice (`content::ice_ball`).
    IceBall,
}

#[derive(Clone, Copy, Debug)]
pub struct ItemInfo {
    pub name: &'static str,
    pub kind: ItemKind,
    pub max_stack: u8,
    pub sprite: Sprite,
}

const fn item(name: &'static str, sprite: Sprite) -> ItemInfo {
    ItemInfo { name, kind: ItemKind::Material, max_stack: 64, sprite }
}

/// Java's `FoodConstants.saturationByModifier`: `nutrition * modifier * 2.0F`,
/// in single-precision floats as Java computes it (`Foods` stores the
/// modifier; pinned in `tests/fixtures/java/26.3/foods.json`).
pub const fn saturation_by_modifier(nutrition: u8, modifier: f32) -> f32 {
    nutrition as f32 * modifier * 2.0
}

/// A 64-stack food: `nutrition` and the `Foods` saturation modifier.
const fn food(name: &'static str, hunger: u8, modifier: f32, sprite: Sprite) -> ItemInfo {
    ItemInfo {
        name,
        kind: ItemKind::Food { hunger, saturation: saturation_by_modifier(hunger, modifier) },
        max_stack: 64,
        sprite,
    }
}

const fn copper_tool(name: &'static str, kind: ToolKind) -> ItemInfo {
    ItemInfo { name, kind: ItemKind::Tool(kind, Tier::Copper), max_stack: 1, sprite: Sprite::Tool(kind, Tier::Copper) }
}

const fn netherite_tool(name: &'static str, kind: ToolKind) -> ItemInfo {
    ItemInfo {
        name,
        kind: ItemKind::Tool(kind, Tier::Netherite),
        max_stack: 1,
        sprite: Sprite::Tool(kind, Tier::Netherite),
    }
}

const fn copper_armor(name: &'static str, piece: ArmorPiece) -> ItemInfo {
    let (kind, sprite) = (ItemKind::Armor(piece, ArmorMaterial::Copper), Sprite::Armor(piece, ArmorMaterial::Copper));
    ItemInfo { name, kind, max_stack: 1, sprite }
}

const fn netherite_armor(name: &'static str, piece: ArmorPiece) -> ItemInfo {
    let (kind, sprite) =
        (ItemKind::Armor(piece, ArmorMaterial::Netherite), Sprite::Armor(piece, ArmorMaterial::Netherite));
    ItemInfo { name, kind, max_stack: 1, sprite }
}

const RAW_MEAT: [u8; 3] = [226, 110, 110];
const COOKED_MEAT: [u8; 3] = [150, 88, 52];
const FAT: [u8; 3] = [250, 225, 215];
const COOKED_FAT: [u8; 3] = [215, 180, 130];

/// Non-block items, in id order from [`FIRST_ITEM`]. Append only: ids are
/// stored in saves.
static ITEMS: [ItemInfo; 64] = [
    item("stick", Sprite::Stick),
    item("coal", Sprite::Lump([45, 45, 48])),
    item("charcoal", Sprite::Lump([70, 58, 44])),
    item("iron ingot", Sprite::Ingot([216, 216, 216])),
    item("gold ingot", Sprite::Ingot([250, 212, 60])),
    item("diamond", Sprite::Gem([80, 230, 220])),
    item("flint", Sprite::Gem([70, 70, 74])),
    food("apple", 4, 0.3, Sprite::Apple),
    food("bread", 5, 0.6, Sprite::Bread),
    food("raw porkchop", 3, 0.3, Sprite::Meat(RAW_MEAT, FAT)),
    food("cooked porkchop", 8, 0.8, Sprite::Meat(COOKED_MEAT, COOKED_FAT)),
    food("raw beef", 3, 0.3, Sprite::Meat([190, 50, 45], [240, 200, 200])),
    food("steak", 8, 0.8, Sprite::Meat([110, 62, 36], [170, 120, 80])),
    food("raw chicken", 2, 0.3, Sprite::Drumstick([240, 190, 170])),
    food("cooked chicken", 6, 0.6, Sprite::Drumstick([200, 130, 60])),
    food("rotten flesh", 4, 0.1, Sprite::Meat([120, 140, 70], [150, 110, 80])),
    item("bone", Sprite::Bone),
    item("string", Sprite::String),
    item("feather", Sprite::Feather),
    item("gunpowder", Sprite::Powder([120, 120, 120])),
    item("leather", Sprite::Leather),
    item("arrow", Sprite::Arrow),
    item("wheat seeds", Sprite::Seeds),
    item("wheat", Sprite::Wheat),
    item("bone meal", Sprite::Powder([238, 236, 226])),
    item("clay ball", Sprite::Lump([150, 156, 172])),
    item("brick", Sprite::Ingot([178, 92, 66])),
    food("melon slice", 2, 0.3, Sprite::MelonSlice),
    ItemInfo { name: "bed", kind: ItemKind::Material, max_stack: 1, sprite: Sprite::Bed },
    ItemInfo { name: "bow", kind: ItemKind::Bow, max_stack: 1, sprite: Sprite::Bow },
    ItemInfo { name: "flint and steel", kind: ItemKind::FlintAndSteel, max_stack: 1, sprite: Sprite::FlintAndSteel },
    item("nether quartz", Sprite::Gem([236, 230, 222])),
    item("nether brick", Sprite::Ingot([86, 40, 46])),
    item("glowstone dust", Sprite::Powder([250, 214, 110])),
    item("gold nugget", Sprite::Nugget([250, 212, 60])),
    ItemInfo { name: "bucket", kind: ItemKind::Material, max_stack: 16, sprite: Sprite::Bucket(None) },
    ItemInfo {
        name: "water bucket",
        kind: ItemKind::Material,
        max_stack: 1,
        sprite: Sprite::Bucket(Some([50, 90, 220])),
    },
    ItemInfo {
        name: "lava bucket",
        kind: ItemKind::Material,
        max_stack: 1,
        sprite: Sprite::Bucket(Some([230, 110, 20])),
    },
    item("oak door", Sprite::Door),
    ItemInfo {
        name: "ender pearl",
        kind: ItemKind::Material,
        max_stack: 16,
        sprite: Sprite::Pearl([20, 92, 80], [120, 220, 190]),
    },
    item("blaze rod", Sprite::Rod([250, 190, 40])),
    item("blaze powder", Sprite::Powder([250, 150, 30])),
    item("nether wart", Sprite::Wart),
    item("glass bottle", Sprite::Bottle(None)),
    item("sugar", Sprite::Powder([246, 246, 250])),
    item("glistering melon slice", Sprite::GlisteringMelon),
    food("spider eye", 2, 0.8, Sprite::SpiderEye),
    item("paper", Sprite::Paper),
    item("book", Sprite::Book([120, 66, 40])),
    ItemInfo { name: "eye of ender", kind: ItemKind::Material, max_stack: 64, sprite: Sprite::EnderEye },
    ItemInfo { name: "enchanted book", kind: ItemKind::Material, max_stack: 1, sprite: Sprite::Book([112, 44, 110]) },
    item("lapis lazuli", Sprite::Gem([38, 76, 190])),
    item("netherite scrap", Sprite::Lump([112, 78, 63])),
    item("netherite ingot", Sprite::Ingot([76, 67, 70])),
    item("netherite upgrade smithing template", Sprite::Template),
    // Netherite gear came after the other tiers' id blocks (see `Item::tool`).
    netherite_tool("netherite pickaxe", ToolKind::Pickaxe),
    netherite_tool("netherite shovel", ToolKind::Shovel),
    netherite_tool("netherite axe", ToolKind::Axe),
    netherite_tool("netherite hoe", ToolKind::Hoe),
    netherite_tool("netherite sword", ToolKind::Sword),
    netherite_armor("netherite helmet", ArmorPiece::Helmet),
    netherite_armor("netherite chestplate", ArmorPiece::Chestplate),
    netherite_armor("netherite leggings", ArmorPiece::Leggings),
    netherite_armor("netherite boots", ArmorPiece::Boots),
];

/// Non-block items in the materials id range, after the saved tool and
/// armor blocks. Append only within 361..=399.
static EXTRA_ITEMS: [ItemInfo; 6] = [
    item("raw iron", Sprite::Lump([216, 164, 122])),
    item("raw gold", Sprite::Lump([246, 196, 70])),
    item("raw copper", Sprite::Lump([196, 112, 72])),
    item("copper ingot", Sprite::Ingot([200, 118, 86])),
    item("redstone", Sprite::Powder([170, 24, 20])),
    item("emerald", Sprite::Gem([22, 186, 82])),
];

static MOB_ITEMS: [ItemInfo; 2] = [
    item("ghast tear", Sprite::Lump([214, 236, 220])),
    item("wither skeleton skull", Sprite::Pearl([34, 34, 38], [118, 118, 124])),
];
const MOB_ITEM: u16 = 640;
/// Village life items, append-only from 680.
const VILLAGE_ITEM: u16 = 680;
static VILLAGE_ITEMS: [ItemInfo; 3] = [
    item("pumpkin seeds", Sprite::Seeds),
    food("golden apple", 4, 1.2, Sprite::GoldenApple),
    food("beetroot", 1, 0.6, Sprite::Lump([152, 34, 54])),
];
/// Nether-mob items (840..900): the crossbow and its loaded form.
const NETHER_MOB_ITEM: u16 = 840;
static NETHER_MOB_ITEMS: [ItemInfo; 2] = [
    ItemInfo { name: "crossbow", kind: ItemKind::Material, max_stack: 1, sprite: Sprite::Crossbow { loaded: false } },
    ItemInfo {
        name: "charged crossbow",
        kind: ItemKind::Material,
        max_stack: 1,
        sprite: Sprite::Crossbow { loaded: true },
    },
];
const _: () = assert!(NETHER_MOB_ITEM as usize + NETHER_MOB_ITEMS.len() <= 900);
/// The boat wood index of poplar (`Item::boat`): after bamboo's 9.
pub const POPLAR_BOAT_WOOD: u8 = 10;
/// v0.6 Overworld items (cave, ocean and jungle drops), ids 900..=959.
const OVERWORLD_ITEM: u16 = 900;
const fn bucket_of(name: &'static str, colour: [u8; 3]) -> ItemInfo {
    ItemInfo { name, kind: ItemKind::Material, max_stack: 1, sprite: Sprite::Bucket(Some(colour)) }
}
static OVERWORLD_ITEMS: [ItemInfo; 19] = [
    food("glow berries", 2, 0.1, Sprite::Lump([255, 186, 70])),
    food("sweet berries", 2, 0.1, Sprite::Lump([186, 20, 40])),
    item("cocoa beans", Sprite::Lump([112, 66, 34])),
    item("amethyst shard", Sprite::Gem([170, 120, 230])),
    food("dried kelp", 1, 0.3, Sprite::Lump([58, 70, 36])),
    item("prismarine shard", Sprite::Gem([99, 171, 158])),
    item("prismarine crystals", Sprite::Gem([196, 230, 214])),
    item("turtle scute", Sprite::Gem([70, 160, 70])),
    item("nautilus shell", Sprite::Pearl([226, 210, 190], [255, 246, 236])),
    item("heart of the sea", Sprite::Pearl([40, 90, 200], [140, 220, 255])),
    item("ink sac", Sprite::Lump([30, 28, 36])),
    item("glow ink sac", Sprite::Lump([60, 190, 180])),
    food("tropical fish", 1, 0.1, Sprite::Fish { salmon: false, cooked: false }),
    food("pufferfish", 1, 0.1, Sprite::Lump([230, 196, 60])),
    bucket_of("bucket of cod", [190, 160, 110]),
    bucket_of("bucket of salmon", [190, 80, 70]),
    bucket_of("bucket of tropical fish", [240, 130, 40]),
    bucket_of("bucket of pufferfish", [230, 196, 60]),
    bucket_of("bucket of axolotl", [240, 150, 190]),
];
const _: () = assert!(OVERWORLD_ITEM as usize + OVERWORLD_ITEMS.len() <= 960);
/// Mount items use the reserved append-only 960..=999 range.
const MOUNT_ITEM: u16 = 960;
const fn single(name: &'static str, sprite: Sprite) -> ItemInfo {
    ItemInfo { name, kind: ItemKind::Material, max_stack: 1, sprite }
}
static MOUNT_ITEMS: [ItemInfo; 28] = [
    single("oak boat", Sprite::Boat([162, 130, 79], false)),
    single("spruce boat", Sprite::Boat([104, 78, 46], false)),
    single("birch boat", Sprite::Boat([214, 204, 153], false)),
    single("jungle boat", Sprite::Boat([166, 119, 83], false)),
    single("acacia boat", Sprite::Boat([176, 91, 53], false)),
    single("dark oak boat", Sprite::Boat([66, 43, 20], false)),
    single("mangrove boat", Sprite::Boat([118, 56, 48], false)),
    single("cherry boat", Sprite::Boat([226, 174, 174], false)),
    single("pale oak boat", Sprite::Boat([228, 218, 214], false)),
    single("bamboo raft", Sprite::Boat([196, 176, 82], false)),
    single("oak chest boat", Sprite::Boat([162, 130, 79], true)),
    single("spruce chest boat", Sprite::Boat([104, 78, 46], true)),
    single("birch chest boat", Sprite::Boat([214, 204, 153], true)),
    single("jungle chest boat", Sprite::Boat([166, 119, 83], true)),
    single("acacia chest boat", Sprite::Boat([176, 91, 53], true)),
    single("dark oak chest boat", Sprite::Boat([66, 43, 20], true)),
    single("mangrove chest boat", Sprite::Boat([118, 56, 48], true)),
    single("cherry chest boat", Sprite::Boat([226, 174, 174], true)),
    single("pale oak chest boat", Sprite::Boat([228, 218, 214], true)),
    single("bamboo chest raft", Sprite::Boat([196, 176, 82], true)),
    single("saddle", Sprite::Saddle),
    single("carrot on a stick", Sprite::SteeringStick([214, 112, 28])),
    single("warped fungus on a stick", Sprite::SteeringStick([30, 150, 140])),
    single("leather horse armor", Sprite::HorseArmor(ArmorMaterial::Leather)),
    single("iron horse armor", Sprite::HorseArmor(ArmorMaterial::Iron)),
    single("golden horse armor", Sprite::HorseArmor(ArmorMaterial::Gold)),
    single("diamond horse armor", Sprite::HorseArmor(ArmorMaterial::Diamond)),
    food("golden carrot", 6, 1.2, Sprite::Lump([235, 192, 52])),
];
const _: () = assert!(MOUNT_ITEM as usize + MOUNT_ITEMS.len() <= 1000);
/// v0.7 animal items. Reserved ids 1000..=1039; do not relocate older ranges.
const ANIMAL_ITEM: u16 = 1000;
static ANIMAL_ITEMS: [ItemInfo; 21] = [
    item("lead", Sprite::Lump([151, 113, 68])),
    item("name tag", Sprite::Lump([222, 211, 169])),
    food("raw rabbit", 3, 0.3, Sprite::Lump([205, 146, 142])),
    food("cooked rabbit", 5, 0.6, Sprite::Lump([170, 100, 61])),
    item("rabbit hide", Sprite::Lump([150, 117, 88])),
    item("rabbit foot", Sprite::Lump([207, 199, 178])),
    ItemInfo {
        name: "rabbit stew",
        kind: ItemKind::Food { hunger: 10, saturation: saturation_by_modifier(10, 0.6) },
        max_stack: 1,
        sprite: Sprite::Bowl(Some([186, 104, 44])),
    },
    food("cookie", 2, 0.1, Sprite::Lump([190, 128, 61])),
    item("goat horn ponder", Sprite::Horn),
    item("goat horn sing", Sprite::Horn),
    item("goat horn seek", Sprite::Horn),
    item("goat horn feel", Sprite::Horn),
    item("goat horn admire", Sprite::Horn),
    item("goat horn call", Sprite::Horn),
    item("goat horn yearn", Sprite::Horn),
    item("goat horn dream", Sprite::Horn),
    item("melon seeds", Sprite::Seeds),
    item("beetroot seeds", Sprite::Seeds),
    food("raw mutton", 2, 0.3, Sprite::Lump([198, 88, 90])),
    food("cooked mutton", 6, 0.8, Sprite::Lump([148, 81, 45])),
    item("phantom membrane", Sprite::Lump([194, 185, 170])),
];
const _: () = assert!(ANIMAL_ITEM as usize + ANIMAL_ITEMS.len() <= 1040);
/// Splash potions: `SPLASH_POTION + potion index`.
const SPLASH_POTION: u16 = 436;
const _: () = assert!(FIRST_POTION + LEGACY_POTION_COUNT <= SPLASH_POTION);
const _: () = assert!(SPLASH_POTION + LEGACY_POTION_COUNT <= SURVIVAL_ITEM);

/// Uses before a bow breaks.
pub const BOW_DURABILITY: u16 = 384;
/// Uses before a crossbow breaks (Java's 465).
pub const CROSSBOW_DURABILITY: u16 = 465;
/// Uses before a flint and steel breaks.
pub const FLINT_AND_STEEL_DURABILITY: u16 = 64;

/// Tools of the first five tiers start at this id: `FIRST_TOOL + tier * 5
/// + kind`. Netherite tools are `NETHERITE_TOOLS + kind`.
const FIRST_TOOL: u16 = 320;
// Everyday survival items occupy a separate append-only range; 400..512 is reserved for potions.
const SURVIVAL_ITEM: u16 = 512;
const SURVIVAL_ITEMS: &[ItemInfo] = &[
    ItemInfo { name: "shears", kind: ItemKind::Shears, max_stack: 1, sprite: Sprite::Shears },
    ItemInfo {
        name: "milk bucket",
        kind: ItemKind::Material,
        max_stack: 1,
        sprite: Sprite::Bucket(Some([242, 241, 225])),
    },
    item("bowl", Sprite::Bowl(None)),
    ItemInfo {
        name: "mushroom stew",
        kind: ItemKind::Food { hunger: 6, saturation: saturation_by_modifier(6, 0.6) },
        max_stack: 1,
        sprite: Sprite::Bowl(Some([155, 113, 66])),
    },
    ItemInfo {
        name: "snowball",
        kind: ItemKind::Material,
        max_stack: 16,
        sprite: Sprite::Pearl([245, 245, 250], [255, 255, 255]),
    },
    ItemInfo { name: "egg", kind: ItemKind::Material, max_stack: 16, sprite: Sprite::Egg },
    ItemInfo { name: "compass", kind: ItemKind::Material, max_stack: 64, sprite: Sprite::Compass },
    ItemInfo { name: "clock", kind: ItemKind::Material, max_stack: 64, sprite: Sprite::Clock },
    ItemInfo {
        name: "carrot",
        kind: ItemKind::Food { hunger: 3, saturation: saturation_by_modifier(3, 0.6) },
        max_stack: 64,
        sprite: Sprite::Carrot,
    },
    ItemInfo {
        name: "potato",
        kind: ItemKind::Food { hunger: 1, saturation: saturation_by_modifier(1, 0.3) },
        max_stack: 64,
        sprite: Sprite::Potato { baked: false, poison: false },
    },
    ItemInfo {
        name: "baked potato",
        kind: ItemKind::Food { hunger: 5, saturation: saturation_by_modifier(5, 0.6) },
        max_stack: 64,
        sprite: Sprite::Potato { baked: true, poison: false },
    },
    ItemInfo {
        name: "poisonous potato",
        kind: ItemKind::Food { hunger: 2, saturation: saturation_by_modifier(2, 0.3) },
        max_stack: 64,
        sprite: Sprite::Potato { baked: false, poison: true },
    },
    ItemInfo { name: "cake", kind: ItemKind::Material, max_stack: 1, sprite: Sprite::Cake },
    ItemInfo {
        name: "pumpkin pie",
        kind: ItemKind::Food { hunger: 8, saturation: saturation_by_modifier(8, 0.3) },
        max_stack: 64,
        sprite: Sprite::Pie,
    },
    ItemInfo { name: "fishing rod", kind: ItemKind::FishingRod, max_stack: 1, sprite: Sprite::FishingRod },
    food("cod", 2, 0.1, Sprite::Fish { salmon: false, cooked: false }),
    food("cooked cod", 5, 0.6, Sprite::Fish { salmon: false, cooked: true }),
    food("salmon", 2, 0.1, Sprite::Fish { salmon: true, cooked: false }),
    food("cooked salmon", 6, 0.8, Sprite::Fish { salmon: true, cooked: true }),
];

const TOOL_KINDS: [ToolKind; 5] = [ToolKind::Pickaxe, ToolKind::Shovel, ToolKind::Axe, ToolKind::Hoe, ToolKind::Sword];
/// Tiers in the `FIRST_TOOL` block (all but Netherite).
const ID_TIERS: usize = 5;
const TOOL_COUNT: u16 = (ID_TIERS * TOOL_KINDS.len()) as u16;
/// Armor of the first four materials starts at this id: `FIRST_ARMOR +
/// material * 4 + piece`. Netherite armor is `NETHERITE_ARMOR + piece`.
const FIRST_ARMOR: u16 = FIRST_TOOL + TOOL_COUNT;
const ARMOR_COUNT: u16 = 16;
const NETHERITE_TOOLS: u16 = 311;
const NETHERITE_ARMOR: u16 = NETHERITE_TOOLS + TOOL_KINDS.len() as u16;
/// Potions start at this id: `FIRST_POTION + potion index`.
const FIRST_POTION: u16 = 400;
const LEGACY_POTION_COUNT: u16 = 36;
const AUDIT_POTION: u16 = 1041;
/// Java 26.3 copper equipment. Reserved ids 1050..=1069 (tools, nugget, and
/// later copper armor and spears); 1047 is the enchanted golden apple and
/// 1048..=1049 stay free.
const COPPER_ITEM: u16 = 1050;
/// The v0.12 decoration items (utilities track, reserved 1160..=1189).
const DECOR_ITEM: u16 = 1160;
const DECOR_ITEMS: u16 = 4;
/// v0.13 track 5 items (reserved 1230..=1239): the shield and the totem of undying.
const HAND_ITEM: u16 = 1230;
const HAND_ITEMS: u16 = 2;
/// `Items.SHIELD`'s durability.
pub const SHIELD_DURABILITY: u16 = 336;
const COPPER_ITEMS: &[ItemInfo] = &[
    copper_tool("copper pickaxe", ToolKind::Pickaxe),
    copper_tool("copper shovel", ToolKind::Shovel),
    copper_tool("copper axe", ToolKind::Axe),
    copper_tool("copper hoe", ToolKind::Hoe),
    copper_tool("copper sword", ToolKind::Sword),
    item("copper nugget", Sprite::Nugget([200, 118, 86])),
    copper_armor("copper helmet", ArmorPiece::Helmet),
    copper_armor("copper chestplate", ArmorPiece::Chestplate),
    copper_armor("copper leggings", ArmorPiece::Leggings),
    copper_armor("copper boots", ArmorPiece::Boots),
];
const _: () = assert!(COPPER_ITEM as usize + COPPER_ITEMS.len() <= 1070);
/// v0.12 colour track items, reserved 1130..=1159: the 16 cushions, in
/// `DyeColor` order, from 1130.
pub const CUSHION_ITEM: u16 = 1130;
const _: () = assert!(CUSHION_ITEM + 16 <= 1160);
const AUDIT_SPLASH_POTION: u16 = 1044;
/// Raw metals and gems. 360 is diamond boots (`FIRST_ARMOR` ends there),
/// so these start at 361.
const EXTRA_ITEM: u16 = 361;
const POTION_COUNT: u16 = crate::potion::Potion::COUNT as u16;
const _: () = assert!(POTION_COUNT == 47);
/// v0.15 Track D: the wind charged, weaving, oozing and infested potions
/// (potion indices 41..=44) are items 1650..=1653, their splash potions
/// 1654..=1657; 1658..=1659 stay reserved.
const TRACK_D_POTION: u16 = 41;
const TRACK_D_POTIONS: u16 = 4;
const TRACK_D_POTION_ITEM: u16 = 1650;
/// v1.9 Track 3: the freezing and long freezing potions (potion indices
/// 45..=46) are items 2271..=2272, their splash potions 2273..=2274
/// (reserved 2271..=2279).
const FREEZING_POTION: u16 = 45;
const FREEZING_POTIONS: u16 = 2;
const FREEZING_POTION_ITEM: u16 = 2271;
const _: () = assert!(TRACK_D_POTION + TRACK_D_POTIONS == FREEZING_POTION);
const _: () = assert!(FREEZING_POTION + FREEZING_POTIONS == POTION_COUNT);

impl Item {
    pub const MAP: Self = Self(1255);
    pub const FILLED_MAP: Self = Self(1256);
    pub const OCEAN_MONUMENT_MAP: Self = Self(1257);
    pub const JUNGLE_PYRAMID_MAP: Self = Self(1258);
    pub const SWAMP_HUT_MAP: Self = Self(1259);
    pub const DESERT_VILLAGE_MAP: Self = Self(1260);
    pub const PLAINS_VILLAGE_MAP: Self = Self(1261);
    pub const SAVANNA_VILLAGE_MAP: Self = Self(1262);
    pub const SNOWY_VILLAGE_MAP: Self = Self(1263);
    pub const TAIGA_VILLAGE_MAP: Self = Self(1264);
    pub const BURIED_TREASURE_MAP: Self = Self(1265);
    pub const MILK_BUCKET: Item = Item(513);
    pub const BOWL: Item = Item(514);
    pub const MUSHROOM_STEW: Item = Item(515);
    pub const SUSPICIOUS_STEW: Item = Item(1300);
    pub const TADPOLE_BUCKET: Item = Item(1301);
    pub const ARMADILLO_SCUTE: Item = Item(1302);
    pub const BRUSH: Item = Item(1303);
    pub const WOLF_ARMOR: Item = Item(1304);
    pub const SNOWBALL: Item = Item(516);
    pub const EGG: Item = Item(517);
    pub const LEAD: Item = Item(1000);
    pub const NAME_TAG: Item = Item(1001);
    pub const RAW_RABBIT: Item = Item(1002);
    pub const COOKED_RABBIT: Item = Item(1003);
    pub const RABBIT_HIDE: Item = Item(1004);
    pub const RABBIT_FOOT: Item = Item(1005);
    pub const RABBIT_STEW: Item = Item(1006);
    pub const COOKIE: Item = Item(1007);
    pub const GOAT_HORN: Item = Item(1008);
    pub const MELON_SEEDS: Item = Item(1016);
    pub const BEETROOT_SEEDS: Item = Item(1017);
    pub const RAW_MUTTON: Item = Item(1018);
    pub const COOKED_MUTTON: Item = Item(1019);
    pub const PHANTOM_MEMBRANE: Item = Item(1020);
    pub const COMPASS: Item = Item(518);
    pub const CLOCK: Item = Item(519);
    pub const CARROT: Item = Item(520);
    pub const POTATO: Item = Item(521);
    pub const BAKED_POTATO: Item = Item(522);
    pub const POISONOUS_POTATO: Item = Item(523);
    pub const CAKE: Item = Item(524);
    pub const PUMPKIN_PIE: Item = Item(525);
    pub const FISHING_ROD: Item = Item(526);
    pub const COD: Item = Item(527);
    pub const COOKED_COD: Item = Item(528);
    pub const SALMON: Item = Item(529);
    pub const COOKED_SALMON: Item = Item(530);
    pub const SHEARS: Item = Item(512);

    pub const STICK: Item = Item(256);
    pub const DEBUG_STICK: Item = Item(2296);
    pub const COAL: Item = Item(257);
    pub const CHARCOAL: Item = Item(258);
    pub const IRON_INGOT: Item = Item(259);
    pub const GOLD_INGOT: Item = Item(260);
    pub const DIAMOND: Item = Item(261);
    pub const FLINT: Item = Item(262);
    pub const APPLE: Item = Item(263);
    pub const BREAD: Item = Item(264);
    pub const RAW_PORKCHOP: Item = Item(265);
    pub const COOKED_PORKCHOP: Item = Item(266);
    pub const RAW_BEEF: Item = Item(267);
    pub const STEAK: Item = Item(268);
    pub const RAW_CHICKEN: Item = Item(269);
    pub const COOKED_CHICKEN: Item = Item(270);
    pub const ROTTEN_FLESH: Item = Item(271);
    pub const BONE: Item = Item(272);
    pub const STRING: Item = Item(273);
    pub const FEATHER: Item = Item(274);
    pub const GUNPOWDER: Item = Item(275);
    pub const SCAFFOLDING: Item = Item(1070);
    pub const POWDER_SNOW_BUCKET: Item = Item(1071);
    pub const LEATHER: Item = Item(276);
    pub const ARROW: Item = Item(277);
    pub const WHEAT_SEEDS: Item = Item(278);
    pub const WHEAT: Item = Item(279);
    pub const BONE_MEAL: Item = Item(280);
    pub const CLAY_BALL: Item = Item(281);
    pub const BRICK: Item = Item(282);
    pub const MELON_SLICE: Item = Item(283);
    pub const BED: Item = Item(284);
    pub const BOW: Item = Item(285);
    pub const FLINT_AND_STEEL: Item = Item(286);
    pub const NETHER_QUARTZ: Item = Item(287);
    pub const NETHER_BRICK: Item = Item(288);
    pub const GLOWSTONE_DUST: Item = Item(289);
    pub const GOLD_NUGGET: Item = Item(290);
    pub const MAGMA_CREAM: Item = Item(608);
    pub const IRON_NUGGET: Item = Item(609);
    pub const FIRE_CHARGE: Item = Item(760);
    pub const SADDLE: Item = Item(980);
    pub const CARROT_ON_A_STICK: Item = Item(981);
    pub const WARPED_FUNGUS_ON_A_STICK: Item = Item(982);
    pub const LEATHER_HORSE_ARMOR: Item = Item(983);
    pub const IRON_HORSE_ARMOR: Item = Item(984);
    pub const GOLDEN_HORSE_ARMOR: Item = Item(985);
    pub const DIAMOND_HORSE_ARMOR: Item = Item(986);
    pub const GOLDEN_CARROT: Item = Item(987);
    /// Wood index follows Wood::ALL; index 9 is bamboo and 10 poplar
    /// (v0.16 Track D, items 1705 and 1706).
    pub const fn boat(wood: u8, chest: bool) -> Item {
        if wood == POPLAR_BOAT_WOOD {
            return if chest { Self::POPLAR_CHEST_BOAT } else { Self::POPLAR_BOAT };
        }
        Item(960 + wood as u16 + if chest { 10 } else { 0 })
    }
    pub const POPLAR_BOAT: Item = Item(1705);
    pub const POPLAR_CHEST_BOAT: Item = Item(1706);

    /// The boat wood index and chest of a boat or raft item.
    pub const fn boat_of(self) -> Option<(u8, bool)> {
        match self.0 {
            960..=979 => Some((((self.0 - 960) % 10) as u8, self.0 >= 970)),
            1705 => Some((POPLAR_BOAT_WOOD, false)),
            1706 => Some((POPLAR_BOAT_WOOD, true)),
            _ => None,
        }
    }

    /// The planks a boat of `wood` is made of.
    pub const fn boat_planks(wood: u8) -> Block {
        match wood {
            9 => crate::world::overworld_blocks::BAMBOO_PLANKS,
            POPLAR_BOAT_WOOD => crate::world::wood::poplar::PLANKS,
            w => crate::world::block::Wood::ALL[w as usize].planks(),
        }
    }
    pub const MINECART: Item = Item(761);
    pub const CHEST_MINECART: Item = Item(762);
    pub const HOPPER_MINECART: Item = Item(763);
    pub const TNT_MINECART: Item = Item(764);
    /// v0.17 Track D1: the furnace minecart (`MinecartFurnace`).
    pub const FURNACE_MINECART: Item = Item(1800);
    /// v1.5 Track 4 (item 2270 of 2270–2279).
    pub const COMMAND_BLOCK_MINECART: Item = crate::world::command_block::MINECART_ITEM;
    pub const PUMPKIN_SEEDS: Item = Item(680);
    pub const GOLDEN_APPLE: Item = Item(681);
    pub const BEETROOT: Item = Item(682);
    pub const SLIME_BALL: Item = Item(610);
    pub const BUCKET: Item = Item(291);
    pub const WATER_BUCKET: Item = Item(292);
    pub const LAVA_BUCKET: Item = Item(293);
    /// Places both halves of a door (see `Block::door`).
    pub const OAK_DOOR: Item = Item(294);
    /// Thrown to teleport where it lands (see `entity::pearl`).
    pub const ENDER_PEARL: Item = Item(295);
    pub const BLAZE_ROD: Item = Item(296);
    pub const BLAZE_POWDER: Item = Item(297);
    /// Planted on soul sand (see `Block::nether_wart`).
    pub const NETHER_WART: Item = Item(298);
    /// Filled with water from a source (see `Item::potion`).
    pub const GLASS_BOTTLE: Item = Item(299);
    /// Brewing ingredients: swiftness, healing and poison.
    pub const SUGAR: Item = Item(300);
    pub const GLISTERING_MELON_SLICE: Item = Item(301);
    pub const FERMENTED_SPIDER_EYE: Item = Item(1530);
    /// v0.17 build-5000 (ITEM-02): Java's `experience_bottle`, thrown for experience.
    pub const EXPERIENCE_BOTTLE: Item = Item(1554);
    /// v0.15 Track B: Java's `spyglass`, `writable_book` and `written_book`.
    pub const SPYGLASS: Item = crate::content::spyglass::SPYGLASS;
    pub const WRITABLE_BOOK: Item = crate::content::books::WRITABLE_BOOK;
    pub const WRITTEN_BOOK: Item = crate::content::books::WRITTEN_BOOK;
    pub const SPIDER_EYE: Item = Item(302);
    pub const PAPER: Item = Item(303);
    pub const BOOK: Item = Item(304);
    /// Thrown, it flies toward the nearest stronghold; set in an End
    /// portal frame, it helps open the portal.
    pub const EYE_OF_ENDER: Item = Item(305);
    /// Stores enchantments for an anvil to put on gear.
    pub const ENCHANTED_BOOK: Item = Item(306);
    /// Pays for enchanting (one to three per enchantment).
    pub const LAPIS_LAZULI: Item = Item(307);
    pub const NETHERITE_SCRAP: Item = Item(308);
    pub const NETHERITE_INGOT: Item = Item(309);
    /// Upgrades diamond gear to Netherite at a smithing table.
    pub const NETHERITE_UPGRADE: Item = Item(310);
    pub const RAW_IRON: Item = Item(361);
    pub const RAW_GOLD: Item = Item(362);
    pub const RAW_COPPER: Item = Item(363);
    pub const COPPER_INGOT: Item = Item(364);
    pub const REDSTONE: Item = Item(365);
    pub const EMERALD: Item = Item(366);
    pub const GHAST_TEAR: Item = Item(640);
    pub const WITHER_SKULL: Item = Item(641);
    /// Charged by holding use; see `app::bow`.
    pub const CROSSBOW: Item = Item(840);
    pub const GLOW_BERRIES: Item = Item(900);
    pub const SWEET_BERRIES: Item = Item(901);
    pub const COCOA_BEANS: Item = Item(902);
    pub const AMETHYST_SHARD: Item = Item(903);
    pub const DRIED_KELP: Item = Item(904);
    pub const PRISMARINE_SHARD: Item = Item(905);
    pub const PRISMARINE_CRYSTALS: Item = Item(906);
    pub const TURTLE_SCUTE: Item = Item(907);
    /// Standalone append-only audit gear ID; v0.7 reserves 1000..1039.
    pub const TURTLE_HELMET: Item = Item(1040);
    /// v0.15 crops track: soup; the seeds and root retain their older IDs.
    pub const TORCHFLOWER_SEEDS: Item = Item(1385);
    pub const PITCHER_POD: Item = Item(1386);
    /// Shared with Track D archaeology/ocean_ruin_warm.
    pub const SNIFFER_EGG: Item = Item::from_block(crate::world::sniffer_egg::EGG);
    pub const BEETROOT_SOUP: Item = Item(1280);
    pub const RESIN_BRICK: Item = Item(1368);
    pub const RECOVERY_COMPASS: Item = crate::world::jukebox::RECOVERY_COMPASS;
    pub const HONEYCOMB: Item = Item(1281);
    /// Explicit honey item reservations, including the block placing item.
    pub const HONEY_BLOCK: Item = Item(1072);
    pub const HONEY_BOTTLE: Item = Item(1073);
    /// v0.12 utilities (reserved 1160..=1189): the decoration items.
    pub const ITEM_FRAME: Item = Item(DECOR_ITEM);
    pub const GLOW_ITEM_FRAME: Item = Item(DECOR_ITEM + 1);
    pub const PAINTING: Item = Item(DECOR_ITEM + 2);
    pub const ARMOR_STAND: Item = Item(DECOR_ITEM + 3);
    pub const SHIELD: Item = Item(HAND_ITEM);
    pub const TOTEM_OF_UNDYING: Item = Item(HAND_ITEM + 1);
    /// 1041..=1046 are the audit potion slots; the enchanted apple follows.
    pub const ENCHANTED_GOLDEN_APPLE: Item = Item(1047);
    pub const COPPER_NUGGET: Item = Item(COPPER_ITEM + 5);
    pub const NAUTILUS_SHELL: Item = Item(908);
    pub const HEART_OF_THE_SEA: Item = Item(909);
    pub const INK_SAC: Item = Item(910);
    pub const GLOW_INK_SAC: Item = Item(911);
    pub const TROPICAL_FISH: Item = Item(912);
    pub const PUFFERFISH: Item = Item(913);
    pub const COD_BUCKET: Item = Item(914);
    pub const SALMON_BUCKET: Item = Item(915);
    pub const TROPICAL_FISH_BUCKET: Item = Item(916);
    pub const PUFFERFISH_BUCKET: Item = Item(917);
    pub const AXOLOTL_BUCKET: Item = Item(918);
    /// A crossbow holding a loaded arrow (Java keeps this in item data).
    pub const CHARGED_CROSSBOW: Item = Item(841);

    pub const fn tool(kind: ToolKind, tier: Tier) -> Item {
        match tier {
            Tier::Netherite => Item(NETHERITE_TOOLS + kind as u16),
            Tier::Copper => Item(COPPER_ITEM + kind as u16),
            _ => Item(FIRST_TOOL + tier as u16 * 5 + kind as u16),
        }
    }

    pub const fn armor(piece: ArmorPiece, material: ArmorMaterial) -> Item {
        match material {
            ArmorMaterial::Netherite => Item(NETHERITE_ARMOR + piece as u16),
            ArmorMaterial::Copper => Item(COPPER_ITEM + 6 + piece as u16),
            ArmorMaterial::Chainmail => crate::equipment::chainmail(piece),
            ArmorMaterial::Turtle => {
                assert!(matches!(piece, ArmorPiece::Helmet), "turtle material has only a helmet");
                Self::TURTLE_HELMET
            }
            _ => Item(FIRST_ARMOR + material as u16 * 4 + piece as u16),
        }
    }

    /// v0.15 hostiles: potion contents use Stack::entity_data, not extra item IDs.
    pub const TIPPED_ARROW: Item = Item(1330);
    /// v0.15 Track D: `Items.SPECTRAL_ARROW`.
    pub const SPECTRAL_ARROW: Item = Item(1555);
    pub const LINGERING_POTION: Item = Item(1332);
    pub const DRAGON_BREATH: Item = Item(1333);

    pub const fn potion(potion: crate::potion::Potion) -> Item {
        let index = potion.0 as u16;
        Item(if index < LEGACY_POTION_COUNT {
            FIRST_POTION + index
        } else if index >= FREEZING_POTION {
            FREEZING_POTION_ITEM + index - FREEZING_POTION
        } else if index >= TRACK_D_POTION {
            TRACK_D_POTION_ITEM + index - TRACK_D_POTION
        } else if index >= 39 {
            1531 + index - 39
        } else {
            AUDIT_POTION + index - LEGACY_POTION_COUNT
        })
    }

    pub const fn splash_potion(potion: crate::potion::Potion) -> Item {
        let index = potion.0 as u16;
        Item(if index < LEGACY_POTION_COUNT {
            SPLASH_POTION + index
        } else if index >= FREEZING_POTION {
            FREEZING_POTION_ITEM + FREEZING_POTIONS + index - FREEZING_POTION
        } else if index >= TRACK_D_POTION {
            TRACK_D_POTION_ITEM + TRACK_D_POTIONS + index - TRACK_D_POTION
        } else if index >= 39 {
            1533 + index - 39
        } else {
            AUDIT_SPLASH_POTION + index - LEGACY_POTION_COUNT
        })
    }

    /// The potion of a throwable splash potion item.
    pub fn as_splash_potion(self) -> Option<crate::potion::Potion> {
        let i = if (FREEZING_POTION_ITEM + FREEZING_POTIONS..FREEZING_POTION_ITEM + 2 * FREEZING_POTIONS)
            .contains(&self.0)
        {
            FREEZING_POTION + self.0 - FREEZING_POTION_ITEM - FREEZING_POTIONS
        } else if (TRACK_D_POTION_ITEM + TRACK_D_POTIONS..TRACK_D_POTION_ITEM + 2 * TRACK_D_POTIONS).contains(&self.0) {
            TRACK_D_POTION + self.0 - TRACK_D_POTION_ITEM - TRACK_D_POTIONS
        } else if (1533..1535).contains(&self.0) {
            39 + self.0 - 1533
        } else if (AUDIT_SPLASH_POTION..AUDIT_SPLASH_POTION + 3).contains(&self.0) {
            LEGACY_POTION_COUNT + self.0 - AUDIT_SPLASH_POTION
        } else {
            self.0.checked_sub(SPLASH_POTION).filter(|&i| i < LEGACY_POTION_COUNT)?
        };
        Some(crate::potion::Potion(i as u8))
    }

    /// The potion this item is (a water bottle is one too).
    pub fn as_potion(self) -> Option<crate::potion::Potion> {
        let i = if (FREEZING_POTION_ITEM..FREEZING_POTION_ITEM + FREEZING_POTIONS).contains(&self.0) {
            FREEZING_POTION + self.0 - FREEZING_POTION_ITEM
        } else if (TRACK_D_POTION_ITEM..TRACK_D_POTION_ITEM + TRACK_D_POTIONS).contains(&self.0) {
            TRACK_D_POTION + self.0 - TRACK_D_POTION_ITEM
        } else if (1531..1533).contains(&self.0) {
            39 + self.0 - 1531
        } else if (AUDIT_POTION..AUDIT_POTION + 3).contains(&self.0) {
            LEGACY_POTION_COUNT + self.0 - AUDIT_POTION
        } else {
            self.0.checked_sub(FIRST_POTION).filter(|&i| i < LEGACY_POTION_COUNT)?
        };
        Some(crate::potion::Potion(i as u8))
    }

    pub const fn from_block(block: Block) -> Item {
        if block.0 == Block::HONEY_BLOCK.0 {
            return Self::HONEY_BLOCK;
        }
        // v0.16 Track C: the wither skeleton skull keeps item 641, which it
        // had before it could be placed.
        if block.0 == crate::world::skulls::WITHER_SKELETON_SKULL.0 {
            return Self::WITHER_SKULL;
        }
        if crate::world::scaffolding::is_scaffolding(block) {
            return Self::SCAFFOLDING;
        }
        if block.0 == crate::world::scaffolding::POWDER_SNOW.0 {
            return Self::POWDER_SNOW_BUCKET;
        }
        Item(if block.0 < FIRST_ITEM { block.0 } else { BLOCK_ITEM_BASE + block.0 })
    }

    /// The block placing this item puts down: the block itself, or what a
    /// non-block item plants (seeds sow wheat).
    pub fn places(self) -> Option<Block> {
        match self {
            Item::TORCHFLOWER_SEEDS => Some(crate::world::sniffer_plants::TORCH_CROP),
            Item::PITCHER_POD => Some(crate::world::sniffer_plants::PITCHER_CROP),
            Item::REDSTONE => Some(crate::world::redstone_blocks::WIRE),
            Item::STRING => Some(crate::world::gadgets::TRIPWIRE),
            Item::MELON_SEEDS => Some(crate::world::crops::stem_block(crate::world::crops::Fruit::Melon, 0)),
            Item::PUMPKIN_SEEDS => Some(crate::world::crops::stem_block(crate::world::crops::Fruit::Pumpkin, 0)),
            Item::BEETROOT_SEEDS => Some(Block::crop(crate::world::block::Crop::Beetroot, 0)),
            Item::WHEAT_SEEDS => Some(Block::wheat(0)),
            Item::CARROT => Some(Block::crop(crate::world::block::Crop::Carrot, 0)),
            Item::POTATO => Some(Block::crop(crate::world::block::Crop::Potato, 0)),
            Item::CAKE => Some(Block::cake(0)),
            Item::NETHER_WART => Some(Block::nether_wart(0)),
            Item::GLOW_BERRIES => Some(crate::world::overworld_blocks::CAVE_VINES),
            Item::SWEET_BERRIES => Some(crate::world::overworld_blocks::berry_bush(0)),
            Item::COCOA_BEANS => Some(crate::world::overworld_blocks::COCOA),
            i => i.block(),
        }
    }

    /// The block this item is, if any.
    pub fn block(self) -> Option<Block> {
        if self == Self::HONEY_BLOCK {
            return Some(Block::HONEY_BLOCK);
        }
        if self == Self::WITHER_SKULL {
            return Some(crate::world::skulls::WITHER_SKELETON_SKULL);
        }
        if self == Self::SCAFFOLDING {
            return Some(crate::world::scaffolding::SCAFFOLDING);
        }
        let id = if self.0 < FIRST_ITEM {
            Some(self.0)
        } else {
            self.0
                .checked_sub(BLOCK_ITEM_BASE)
                .filter(|&id| id >= FIRST_ITEM && (id as usize) < crate::world::block::STATE_CAPACITY)
        };
        if let Some(id) = id {
            let b = Block(id);
            (b.kind() != RenderKind::Invisible).then_some(b)
        } else {
            None
        }
    }

    pub fn dye_color(self) -> Option<crate::color::DyeColor> {
        self.0.checked_sub(576).filter(|&i| i < 16).map(|i| crate::color::DyeColor::ALL[i as usize])
    }

    pub fn bed_color(self) -> Option<crate::color::DyeColor> {
        if self == Self::BED {
            Some(crate::color::DyeColor::Red)
        } else {
            self.0
                .checked_sub(592)
                .filter(|&i| i < 15)
                .map(|i| crate::color::DyeColor::ALL[if i == 14 { 15 } else { i } as usize])
        }
    }

    /// The colour of a cushion item.
    pub fn cushion_color(self) -> Option<crate::color::DyeColor> {
        self.0.checked_sub(CUSHION_ITEM).filter(|&i| i < 16).map(|i| crate::color::DyeColor::ALL[i as usize])
    }

    pub const fn cushion(c: crate::color::DyeColor) -> Item {
        Item(CUSHION_ITEM + c as u16)
    }

    pub fn is_map(self) -> bool {
        (1255..=1265).contains(&self.0)
            || self == crate::world::trial::TRIAL_CHAMBERS_MAP
            || crate::world::explorer_maps::is_explorer(self)
            || self == crate::world::camp_maps::CAMP_MAP
    }

    pub fn info(self) -> ItemInfo {
        // v1.13 Track 1: the mods' items.
        if crate::mods::content::owns_item(self.0) {
            return crate::mods::content::item_info(self);
        }
        // v0.16 Track A: chorus fruit, popped chorus fruit and the shulker shell.
        if let Some(info) = crate::content::chorus::item_info(self) {
            return info;
        }
        if let Some(info) = crate::content::harness::item_info(self) {
            return info;
        }
        // v0.18 Track 4: the spawn eggs.
        if let Some(info) = crate::content::spawn_egg::item_info(self) {
            return info;
        }
        // v0.16 Track B: elytra, firework rockets and firework stars.
        if let Some(info) =
            crate::content::elytra::item_info(self).or_else(|| crate::content::fireworks::item_info(self))
        {
            return info;
        }
        // v0.16 Track C: the Nether star.
        if self == crate::entity::wither::NETHER_STAR {
            return item("nether star", Sprite::NetherStar);
        }
        // v0.16 Track G: the End crystal.
        if let Some(info) = crate::entity::crystal::item_info(self) {
            return info;
        }
        // v0.16 Track D: the poplar boats.
        match self {
            Self::POPLAR_BOAT => return single("poplar boat", Sprite::Boat([196, 188, 166], false)),
            Self::POPLAR_CHEST_BOAT => return single("poplar chest boat", Sprite::Boat([196, 188, 166], true)),
            crate::entity::sulfur_cube::BUCKET => return bucket_of("bucket of sulfur cube", [222, 200, 80]),
            _ => {}
        }
        // v0.15 Track D: spectral arrows, coloured eggs and trim templates.
        if self == Self::SPECTRAL_ARROW {
            return item("spectral arrow", Sprite::SpectralArrow);
        }
        if let Some(info) = crate::content::farm_variant::item_info(self) {
            return info;
        }
        // v1.9 Track 3: the ice ball.
        if let Some(info) = crate::content::ice_ball::item_info(self) {
            return info;
        }
        if let Some(info) = crate::content::trim::item_info(self) {
            return info;
        }
        if let Some(info) = crate::content::bundle::item_info(self) {
            return info;
        }
        if let Some(info) = crate::content::banner_patterns::item_info(self)
            .or_else(|| crate::content::books::item_info(self))
            .or_else(|| crate::content::spyglass::item_info(self))
        {
            return info;
        }
        if self == Self::FERMENTED_SPIDER_EYE {
            return item("fermented spider eye", Sprite::FermentedSpiderEye);
        }
        if self == Self::EXPERIENCE_BOTTLE {
            return item("bottle o' enchanting", Sprite::ExperienceBottle);
        }
        if let Some(info) = crate::world::trial::item_info(self) {
            return info;
        }
        // v0.15 Track F: the woodland mansion and four more explorer maps.
        if let Some(info) = crate::world::camp_maps::item_info(self) {
            return info;
        }
        if let Some(info) = crate::world::explorer_maps::item_info(self) {
            return info;
        }
        if self == Self::TORCHFLOWER_SEEDS {
            return item("torchflower seeds", Sprite::Lump([126, 82, 42]));
        }
        if self == Self::PITCHER_POD {
            return item("pitcher pod", Sprite::Lump([163, 84, 75]));
        }
        if let Some(info) = crate::world::archaeology::item_info(self) {
            return info;
        }
        // v1.5 Track 4: the command block minecart.
        if let Some(info) = crate::world::command_block::item_info(self) {
            return info;
        }
        if let Some(info) = crate::weapons::item_info(self) {
            return info;
        }
        if let Some(info) = crate::equipment::item_info(self) {
            return info;
        }
        if let Some(info) = crate::world::jukebox::item_info(self) {
            return info;
        }
        if self == Self::RESIN_BRICK {
            return item("resin brick", Sprite::Lump([211, 99, 29]));
        }
        if self == Self::HONEYCOMB {
            return item("honeycomb", Sprite::Lump([233, 163, 40]));
        }
        if self == Self::BEETROOT_SOUP {
            return ItemInfo {
                name: "beetroot soup",
                kind: ItemKind::Food { hunger: 6, saturation: saturation_by_modifier(6, 0.6) },
                max_stack: 1,
                sprite: Sprite::Bowl(Some([152, 34, 54])),
            };
        }
        // v1.1 Track 7: a stack shows its potion's colour
        // (`stack_flat_layer`); the item alone, Java's default tint.
        if self == Self::LINGERING_POTION {
            return single("lingering potion", Sprite::LingeringBottle(crate::potion::Potion::WATER.colour()));
        }
        if self == Self::DRAGON_BREATH {
            return item("dragon breath", Sprite::Bottle(Some([189, 94, 201])));
        }
        if self == Self::TIPPED_ARROW {
            return item("tipped arrow", Sprite::TintedArrow(crate::potion::Potion::WATER.colour()));
        }
        if self.is_map() {
            const NAMES: [&str; 11] = [
                "map",
                "filled map",
                "ocean monument map",
                "jungle pyramid map",
                "swamp hut map",
                "desert village map",
                "plains village map",
                "savanna village map",
                "snowy village map",
                "taiga village map",
                "buried treasure map",
            ];
            return ItemInfo {
                name: NAMES[(self.0 - 1255) as usize],
                kind: ItemKind::Material,
                max_stack: 64,
                sprite: Sprite::Map(self.0 > 1256),
            };
        }
        if let Some(c) = self.cushion_color() {
            const NAMES: [&str; 16] = [
                "white cushion",
                "orange cushion",
                "magenta cushion",
                "light blue cushion",
                "yellow cushion",
                "lime cushion",
                "pink cushion",
                "gray cushion",
                "light gray cushion",
                "cyan cushion",
                "purple cushion",
                "blue cushion",
                "brown cushion",
                "green cushion",
                "red cushion",
                "black cushion",
            ];
            // `Items.CUSHION`: stacks to 16.
            let name = NAMES[c as usize];
            return ItemInfo { name, kind: ItemKind::Material, max_stack: 16, sprite: Sprite::Cushion(c.rgb()) };
        }
        match self {
            Self::TADPOLE_BUCKET => return single("tadpole bucket", Sprite::TadpoleBucket),
            Self::ARMADILLO_SCUTE => return item("armadillo scute", Sprite::ArmadilloScute),
            Self::BRUSH => return single("brush", Sprite::Brush),
            Self::WOLF_ARMOR => return single("wolf armor", Sprite::WolfArmor),
            Self::SUSPICIOUS_STEW => {
                return ItemInfo {
                    name: "suspicious stew",
                    kind: ItemKind::Food { hunger: 6, saturation: saturation_by_modifier(6, 0.6) },
                    max_stack: 1,
                    sprite: SURVIVAL_ITEMS[3].sprite,
                };
            }
            Self::HONEY_BOTTLE => {
                return ItemInfo {
                    name: "honey bottle",
                    kind: ItemKind::Food { hunger: 6, saturation: saturation_by_modifier(6, 0.1) },
                    max_stack: 16,
                    sprite: Sprite::Bottle(Some([235, 166, 35])),
                };
            }
            Self::POWDER_SNOW_BUCKET => return single("powder snow bucket", Sprite::Bucket(Some([230, 242, 250]))),
            Self::SHIELD => return single("shield", Sprite::Shield),
            Self::TOTEM_OF_UNDYING => return single("totem of undying", Sprite::Totem),
            Self::ITEM_FRAME => return item("item frame", Sprite::Decor(0)),
            Self::GLOW_ITEM_FRAME => return item("glow item frame", Sprite::Decor(1)),
            Self::PAINTING => return item("painting", Sprite::Decor(2)),
            Self::ARMOR_STAND => {
                return ItemInfo {
                    name: "armor stand",
                    kind: ItemKind::Material,
                    max_stack: 16,
                    sprite: Sprite::Decor(3),
                };
            }
            Self::TURTLE_HELMET => {
                return ItemInfo {
                    name: "turtle helmet",
                    kind: ItemKind::Armor(ArmorPiece::Helmet, ArmorMaterial::Turtle),
                    max_stack: 1,
                    sprite: Sprite::Armor(ArmorPiece::Helmet, ArmorMaterial::Turtle),
                };
            }
            Self::ENCHANTED_GOLDEN_APPLE => {
                return food("enchanted golden apple", 4, 1.2, Sprite::EnchantedGoldenApple);
            }
            Self::FIRE_CHARGE => return item("fire charge", Sprite::Lump([241, 126, 27])),
            Self::MINECART => {
                return ItemInfo {
                    name: "minecart",
                    kind: ItemKind::Material,
                    max_stack: 1,
                    sprite: Sprite::Minecart([196, 196, 196]),
                };
            }
            Self::CHEST_MINECART => {
                return ItemInfo {
                    name: "minecart with chest",
                    kind: ItemKind::Material,
                    max_stack: 1,
                    sprite: Sprite::Minecart([150, 110, 64]),
                };
            }
            Self::HOPPER_MINECART => {
                return ItemInfo {
                    name: "minecart with hopper",
                    kind: ItemKind::Material,
                    max_stack: 1,
                    sprite: Sprite::Minecart([110, 110, 110]),
                };
            }
            Self::TNT_MINECART => {
                return ItemInfo {
                    name: "minecart with tnt",
                    kind: ItemKind::Material,
                    max_stack: 1,
                    sprite: Sprite::Minecart([180, 48, 40]),
                };
            }
            Self::FURNACE_MINECART => {
                return ItemInfo {
                    name: "minecart with furnace",
                    kind: ItemKind::Material,
                    max_stack: 1,
                    sprite: Sprite::Minecart([96, 96, 96]),
                };
            }
            Self::DEBUG_STICK => return single("debug stick", Sprite::Stick),
            Self::MAGMA_CREAM => return item("magma cream", Sprite::Lump([242, 115, 30])),
            Self::IRON_NUGGET => return item("iron nugget", Sprite::Nugget([202, 206, 212])),
            Self::SLIME_BALL => return item("slimeball", Sprite::Lump([104, 180, 83])),
            _ => {}
        }
        if let Some(c) = self.bed_color() {
            return ItemInfo {
                name: if self == Self::BED { "bed" } else { c.bed_name() },
                kind: ItemKind::Material,
                max_stack: 1,
                sprite: Sprite::ColoredBed(c.rgb()),
            };
        }
        if let Some(c) = self.dye_color() {
            return item(c.dye_name(), Sprite::Powder(c.rgb()));
        }
        if let Some(b) = self.block() {
            // Java registers signs and hanging signs with `stacksTo(16)`.
            let max_stack = if crate::world::wood::signs::sign(b).is_some() {
                16
            } else if crate::world::shulker_box::owns(b.0) {
                // `Items.SHULKER_BOX` and `DYED_SHULKER_BOX`: `stacksTo(1)`.
                1
            } else if let Some(ty) = crate::mods::content::block_type(b) {
                ty.def.max_stack
            } else {
                crate::world::colour_blocks::max_stack(b).unwrap_or(64)
            };
            return ItemInfo { name: b.name(), kind: ItemKind::Block(b), max_stack, sprite: Sprite::Stick };
        }
        if let Some(info) = self.0.checked_sub(FIRST_ITEM).and_then(|i| ITEMS.get(i as usize)) {
            return *info;
        }
        if let Some(potion) = self.as_potion() {
            return ItemInfo {
                name: potion.info().name,
                kind: ItemKind::Potion(potion),
                max_stack: 1,
                sprite: Sprite::Bottle(Some(potion.colour())),
            };
        }
        if let Some(potion) = self.as_splash_potion() {
            return ItemInfo {
                name: splash_names()[potion.0 as usize],
                kind: ItemKind::Material,
                max_stack: 1,
                sprite: Sprite::SplashBottle(potion.colour()),
            };
        }
        if let Some(i) = self.0.checked_sub(FIRST_TOOL).filter(|&i| i < TOOL_COUNT) {
            let (tier, kind) = (Tier::ALL[i as usize / 5], TOOL_KINDS[i as usize % 5]);
            return ItemInfo {
                name: tool_name(kind, tier),
                kind: ItemKind::Tool(kind, tier),
                max_stack: 1,
                sprite: Sprite::Tool(kind, tier),
            };
        }
        if let Some(i) = self.0.checked_sub(FIRST_ARMOR).filter(|&i| i < ARMOR_COUNT) {
            let (material, piece) = (ArmorMaterial::ALL[i as usize / 4], ArmorPiece::ALL[i as usize % 4]);
            return ItemInfo {
                name: armor_name(piece, material),
                kind: ItemKind::Armor(piece, material),
                max_stack: 1,
                sprite: Sprite::Armor(piece, material),
            };
        }
        if let Some(info) = self.0.checked_sub(EXTRA_ITEM).and_then(|i| EXTRA_ITEMS.get(i as usize)) {
            return *info;
        }
        if let Some(info) = self.0.checked_sub(SURVIVAL_ITEM).and_then(|i| SURVIVAL_ITEMS.get(i as usize)) {
            return *info;
        }
        if let Some(info) = self.0.checked_sub(COPPER_ITEM).and_then(|i| COPPER_ITEMS.get(i as usize)) {
            return *info;
        }
        // Saves from the integration branch stored shears at 607.
        if self.0 == 607 {
            return SURVIVAL_ITEMS[0];
        }
        if let Some(info) = self.0.checked_sub(MOB_ITEM).and_then(|i| MOB_ITEMS.get(i as usize)) {
            return *info;
        }
        if let Some(info) = self.0.checked_sub(VILLAGE_ITEM).and_then(|i| VILLAGE_ITEMS.get(i as usize)) {
            return *info;
        }
        if let Some(info) = self.0.checked_sub(NETHER_MOB_ITEM).and_then(|i| NETHER_MOB_ITEMS.get(i as usize)) {
            return *info;
        }
        if let Some(info) = self.0.checked_sub(OVERWORLD_ITEM).and_then(|i| OVERWORLD_ITEMS.get(i as usize)) {
            return *info;
        }
        if let Some(info) = self.0.checked_sub(MOUNT_ITEM).and_then(|i| MOUNT_ITEMS.get(i as usize)) {
            return *info;
        }
        if let Some(info) = self.0.checked_sub(ANIMAL_ITEM).and_then(|i| ANIMAL_ITEMS.get(i as usize)) {
            return ItemInfo { max_stack: if (1008..=1015).contains(&self.0) { 1 } else { info.max_stack }, ..*info };
        }
        ItemInfo { name: "unknown", kind: ItemKind::Material, max_stack: 64, sprite: Sprite::Stick }
    }

    /// Whether this id names a real block or item.
    pub fn is_valid(self) -> bool {
        if self.is_map() {
            return true;
        }
        self.info().name != "unknown"
    }

    pub fn name(self) -> &'static str {
        self.info().name
    }

    /// Dropped Netherite materials and gear survive fire and lava (but
    /// still despawn).
    pub fn fire_resistant(self) -> bool {
        // v1.13 Track 1: a mod's tool only borrows its tier.
        if crate::mods::content::owns_item(self.0) {
            return false;
        }
        matches!(self, Self::NETHERITE_SCRAP | Self::NETHERITE_INGOT)
            || matches!(self.block(), Some(Block::ANCIENT_DEBRIS | Block::NETHERITE_BLOCK))
            || matches!(self.as_tool(), Some((_, Tier::Netherite)))
            || matches!(self.as_armor(), Some((_, ArmorMaterial::Netherite)))
            || crate::weapons::fire_resistant(self)
            || crate::equipment::fire_resistant(self)
    }

    pub fn max_stack(self) -> u8 {
        self.info().max_stack
    }

    pub fn as_tool(self) -> Option<(ToolKind, Tier)> {
        match self.info().kind {
            ItemKind::Tool(kind, tier) => Some((kind, tier)),
            _ => None,
        }
    }

    pub fn as_armor(self) -> Option<(ArmorPiece, ArmorMaterial)> {
        match self.info().kind {
            ItemKind::Armor(piece, material) => Some((piece, material)),
            _ => None,
        }
    }

    /// Java's item for this one: its one crossbow, loaded or not, which has
    /// two numbers here.
    pub fn unloaded(self) -> Item {
        if self == Self::CHARGED_CROSSBOW { Self::CROSSBOW } else { self }
    }

    /// Uses before breaking, for tools and armor.
    pub fn durability(self) -> Option<u16> {
        if crate::mods::content::owns_item(self.0) {
            return crate::mods::content::item_type(self).map(|t| t.def.durability).filter(|&d| d > 0);
        }
        if let Some(durability) = crate::weapons::durability(self) {
            return Some(durability);
        }
        if matches!(self, Self::BRUSH | Self::WOLF_ARMOR) {
            return Some(64);
        }
        if self == crate::content::elytra::ELYTRA {
            return Some(crate::content::elytra::DURABILITY);
        }
        if self == Self::CARROT_ON_A_STICK {
            return Some(25);
        }
        if self == Self::WARPED_FUNGUS_ON_A_STICK {
            return Some(100);
        }
        if self == Self::SHEARS {
            return Some(238);
        }
        if self == Self::SHIELD {
            return Some(SHIELD_DURABILITY);
        }
        if matches!(self, Self::CROSSBOW | Self::CHARGED_CROSSBOW) {
            return Some(CROSSBOW_DURABILITY);
        }
        match self.info().kind {
            ItemKind::Tool(_, tier) => Some(tier.durability()),
            ItemKind::Armor(piece, material) => Some(material.durability(piece)),
            ItemKind::Bow => Some(BOW_DURABILITY),
            ItemKind::Shears => Some(238),
            ItemKind::FishingRod => Some(64),
            ItemKind::FlintAndSteel => Some(FLINT_AND_STEEL_DURABILITY),
            _ => None,
        }
    }

    /// The status effects eating this can give, as Java 26.3 `Consumables`
    /// registers them (pinned in `consumption.json`).
    pub fn food_effects(self) -> &'static [(crate::simulation::effects::Effect, u8, u32)] {
        use crate::simulation::effects::Effect;
        match self {
            Item::SPIDER_EYE | Item::POISONOUS_POTATO => &[(Effect::Poison, 0, 100)],
            Item::PUFFERFISH => &[(Effect::Poison, 1, 1200), (Effect::Hunger, 2, 300), (Effect::Nausea, 0, 300)],
            Item::ROTTEN_FLESH | Item::RAW_CHICKEN => &[(Effect::Hunger, 0, 600)],
            Item::GOLDEN_APPLE => &[(Effect::Regeneration, 1, 100), (Effect::Absorption, 0, 2400)],
            Item::ENCHANTED_GOLDEN_APPLE => &[
                (Effect::Regeneration, 1, 400),
                (Effect::Resistance, 0, 6000),
                (Effect::FireResistance, 0, 6000),
                (Effect::Absorption, 3, 2400),
            ],
            _ => &[],
        }
    }

    /// Probability that eating applies [`Item::food_effects`] (one roll for all).
    pub fn food_effect_chance(self) -> f32 {
        match self {
            Item::POISONOUS_POTATO => 0.6,
            Item::ROTTEN_FLESH => 0.8,
            Item::RAW_CHICKEN => 0.3,
            _ => 1.0,
        }
    }

    /// The food effects when `unit` (0..1) falls under their chance.
    pub fn food_effect_roll(self, unit: f32) -> &'static [(crate::simulation::effects::Effect, u8, u32)] {
        if unit < self.food_effect_chance() { self.food_effects() } else { &[] }
    }

    /// Java's `FoodProperties.canAlwaysEat`: edible even when full.
    pub fn always_edible(self) -> bool {
        if let Some(ty) = crate::mods::content::item_type(self) {
            return ty.def.food.is_some_and(|f| f.can_always_eat);
        }
        matches!(
            self,
            Item::GOLDEN_APPLE
                | Item::ENCHANTED_GOLDEN_APPLE
                | Item::HONEY_BOTTLE
                | Item::SUSPICIOUS_STEW
                | crate::content::chorus::CHORUS_FRUIT
        )
    }

    /// Java's `Rarity.UNCOMMON` (yellow names), for the items whose
    /// registrations are pinned so far: the chainmail pieces and the
    /// Bottle o' Enchanting.
    pub fn is_uncommon(self) -> bool {
        crate::mods::content::rarity(self) == Some(crate::mods::content::define::Rarity::Uncommon)
            || crate::world::skulls::kind_of_item(self).is_some_and(|k| k.rarity() == 1)
            // v0.16 Track F: `Items.CONDUIT`.
            || self == Item::from_block(crate::world::conduit::CONDUIT)
            || self == Item::EXPERIENCE_BOTTLE
            || crate::equipment::is_uncommon(self)
            // v1.9 Track 6: discs, disc fragment 5, echo shard, recovery compass.
            || crate::world::jukebox::is_uncommon(self)
            || crate::content::banner_patterns::rarity(self) == Some(crate::content::banner_patterns::Rarity::Uncommon)
            || crate::content::trim::template_pattern(self)
                .is_some_and(|p| crate::content::trim::rarity(p) == crate::content::trim::Rarity::Uncommon)
    }

    /// The horse or nautilus armor this is, and its material.
    pub fn body_armor(self) -> Option<(crate::equipment::BodyArmor, ArmorMaterial)> {
        crate::equipment::body_armor(self)
    }

    /// Java's `Rarity.RARE` for items registered with it (aqua names).
    pub fn is_rare(self) -> bool {
        // v0.16 Track C: `Items.WITHER_SKELETON_SKULL`, `NETHER_STAR` and `BEACON`.
        self == Item::WITHER_SKULL
            || crate::mods::content::rarity(self) == Some(crate::mods::content::define::Rarity::Rare)
            || self == crate::entity::wither::NETHER_STAR
            || self == Item::from_block(crate::world::beacon::BEACON)
            || self == Item::ENCHANTED_GOLDEN_APPLE
            || crate::world::jukebox::is_rare(self)
            || crate::weapons::is_rare(self)
            || crate::content::banner_patterns::rarity(self) == Some(crate::content::banner_patterns::Rarity::Rare)
            || crate::content::trim::template_pattern(self)
                .is_some_and(|p| crate::content::trim::rarity(p) == crate::content::trim::Rarity::Rare)
    }

    /// The equipment slot this goes in (`Equippable.slot`): armor's own, and
    /// the chest for v0.16 Track B's elytra.
    pub fn equip_piece(self) -> Option<ArmorPiece> {
        if self == crate::content::elytra::ELYTRA {
            return Some(ArmorPiece::Chestplate);
        }
        self.as_armor().map(|(piece, _)| piece)
    }

    /// Java's `DataComponents.ENCHANTMENT_GLINT_OVERRIDE`: drawn with the
    /// enchantment glint though it carries no enchantment.
    pub fn has_glint(self) -> bool {
        matches!(
            self,
            Item::ENCHANTED_GOLDEN_APPLE
                | Item::ENCHANTED_BOOK
                | Item::EXPERIENCE_BOTTLE
                | Item::WRITTEN_BOOK
                | Item::DEBUG_STICK
        ) || self == crate::entity::wither::NETHER_STAR
            || self == crate::entity::crystal::END_CRYSTAL
            || crate::mods::content::item_type(self).is_some_and(|t| t.def.glint)
    }

    /// The equipment slot this goes on (`Equippable.slot`): armor its
    /// piece, a mob head the head (`equippableUnswappable(HEAD)`), and
    /// since v1.14 a carved pumpkin (`Items.CARVED_PUMPKIN`).
    /// Unlike [`Item::equip_piece`], those can't be swapped on by using
    /// them, only placed in the slot.
    pub fn wear_slot(self) -> Option<ArmorPiece> {
        self.equip_piece().or_else(|| {
            let pumpkin = self.block().is_some_and(|b| b.base() == crate::world::block::Block::CARVED_PUMPKIN);
            (pumpkin || crate::world::skulls::kind_of_item(self).is_some()).then_some(ArmorPiece::Helmet)
        })
    }

    /// Java's `Rarity.EPIC` (light purple names): v0.16 Track B's elytra and
    /// Track C's dragon head.
    pub fn is_epic(self) -> bool {
        self == crate::content::elytra::ELYTRA
            || self.block().is_some_and(|b| crate::world::technical_blocks::owns(b.0))
            || self == Self::DEBUG_STICK
            || crate::mods::content::rarity(self) == Some(crate::mods::content::define::Rarity::Epic)
            // v1.0 round 2 R1: `Items.MACE` and `Blocks.HEAVY_CORE` are
            // `Rarity.EPIC` (the weapons' own rule, which the HUD never read).
            || crate::weapons::is_epic(self)
            || crate::world::skulls::kind_of_item(self).is_some_and(|k| k.rarity() == 3)
            // R14 (PRO-07): `Items.MACE` and `HEAVY_CORE`, `DRAGON_EGG` and
            // the silence armor trim template.
            || crate::weapons::is_epic(self)
            || self == Item::from_block(Block::DRAGON_EGG)
            || crate::content::trim::template_pattern(self)
                .is_some_and(|p| crate::content::trim::rarity(p) == crate::content::trim::Rarity::Epic)
    }

    /// `DataComponents.DAMAGE_RESISTANT` with `#is_explosion`: dropped, the
    /// Nether star survives blasts.
    pub fn explosion_proof(self) -> bool {
        self == crate::entity::wither::NETHER_STAR
    }

    /// v1.0 second gap round R5: Java's `Item.getCraftingRemainder`
    /// (`Item.Properties.craftRemainder`), what a crafting grid, a brewing
    /// stand's ingredient or fuel and a furnace's fuel leave behind. Only
    /// these five; stews leave their bowl when eaten ([`Item::remainder`]).
    pub fn crafting_remainder(self) -> Option<Item> {
        match self {
            Self::MILK_BUCKET | Self::WATER_BUCKET | Self::LAVA_BUCKET => Some(Self::BUCKET),
            Self::HONEY_BOTTLE | Self::DRAGON_BREATH => Some(Self::GLASS_BOTTLE),
            _ => None,
        }
    }

    /// What using the item up leaves (`usingConvertsTo`, and the dragon's
    /// breath bottle the game's older paths returned).
    pub fn remainder(self) -> Option<Item> {
        if self == Self::DRAGON_BREATH {
            return Some(Self::GLASS_BOTTLE);
        }
        match self {
            Self::MILK_BUCKET => Some(Self::BUCKET),
            Self::HONEY_BOTTLE => Some(Self::GLASS_BOTTLE),
            Self::MUSHROOM_STEW | Self::RABBIT_STEW | Self::BEETROOT_SOUP | Self::SUSPICIOUS_STEW => Some(Self::BOWL),
            _ => None,
        }
    }

    pub fn is_drink(self) -> bool {
        self.as_potion().is_some()
            || matches!(self, Self::MILK_BUCKET | Self::HONEY_BOTTLE)
            || crate::world::trial::ominous_amplifier(self).is_some()
    }

    /// Hunger and saturation restored, for food.
    pub fn food(self) -> Option<(u8, f32)> {
        match self.info().kind {
            ItemKind::Food { hunger, saturation } => Some((hunger, saturation)),
            _ => None,
        }
    }

    /// Texture layer of the flat inventory icon (non-block items only), in
    /// the item icon range from `tex::ITEM_BASE`.
    pub fn icon_layer(self) -> Option<u16> {
        if crate::mods::content::owns_item(self.0) {
            let ty = crate::mods::content::item_type(self);
            return Some(ty.map_or(crate::mods::content::MISSING_LAYER, |t| t.layer));
        }
        // v1.0 gap track 6b: block items Java draws as sprites of their own.
        if let Some(i) = crate::content::block_item_sprites::index(self) {
            return Some(tex::item_layer(block_item_icon_base() + i));
        }
        if self == crate::world::trial::TRIAL_CHAMBERS_MAP {
            return Some(crate::world::trial::MAP_TEX);
        }
        if let Some(layer) = crate::world::explorer_maps::icon_layer(self) {
            return Some(layer);
        }
        if let Some(layer) = crate::content::chorus::icon_layer(self) {
            return Some(layer);
        }
        if self == crate::world::camp_maps::CAMP_MAP {
            return Some(crate::world::camp_maps::TEX);
        }
        // v0.16 Track G: the End crystal draws its own layer.
        if self == crate::entity::crystal::END_CRYSTAL {
            return Some(crate::entity::crystal::ICON_TEX);
        }
        // v1.5 Track 4: so does the command block minecart.
        if self == Self::COMMAND_BLOCK_MINECART {
            return Some(crate::world::command_block::CART_ICON);
        }
        // v1.9 Track 6: and the Flurry disc.
        if self == crate::world::jukebox::FLURRY {
            return Some(crate::world::jukebox::t26::FLURRY_ICON);
        }
        if self.is_map() {
            return Some(2944 + self.0 - 1255);
        }
        if self == Self::SUSPICIOUS_STEW {
            return Self::MUSHROOM_STEW.icon_layer();
        }
        // Java's debug_stick model uses item/stick. The glint belongs to the stack.
        if self == Self::DEBUG_STICK {
            return Self::STICK.icon_layer();
        }
        sprite_index(self).map(tex::item_layer)
    }

    /// Looks an item or block up by name (spaces or underscores).
    /// Case-insensitive name search: underscores act as spaces and every query word must match.
    pub fn matches_query(self, query: &str) -> bool {
        let query = query.to_lowercase().replace('_', " ");
        let name = self.name().to_lowercase();
        query.split_whitespace().all(|word| name.contains(word))
    }

    pub fn from_name(name: &str) -> Option<Item> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        // v1.13 Track 1: only the mods' names have a namespace here.
        if name.contains(':') {
            return crate::mods::content::find_item(name);
        }
        // Keep the original player-facing label, while resolving the reference ID.
        if name == "bamboo_block" {
            return Some(Item::from_block(crate::world::overworld_blocks::BAMBOO_BLOCK));
        }
        if name.replace('_', " ") == "red bed" {
            return Some(Item::BED);
        }
        // The player-facing label differs from the reference ID.
        if name == "experience_bottle" {
            return Some(Item::EXPERIENCE_BOTTLE);
        }
        // Java's `writable_book` is displayed "Book and Quill".
        if matches!(name, "writable_book" | "writable book") {
            return Some(Item::WRITABLE_BOOK);
        }
        if let Some(b) = Block::from_name(name) {
            // v1.14 Track 1: a torch on a wall is the standing torch's item
            // (`StandingAndWallBlockItem`), and no item has its name.
            if crate::world::wall_torches::owns(b.0) || crate::world::copper::is_wall_torch(b) {
                return None;
            }
            // Doors and nether wart are placed by an item, not as a block.
            return Some(match b {
                b if (149..=164).contains(&b.0) => Item::OAK_DOOR,
                b if b.wart_age().is_some() => Item::NETHER_WART,
                b if b.cake_bites().is_some() => Item::CAKE,
                b if let Some(c) = b.bed_color() => c.bed(),
                b => Item::from_block(b),
            });
        }
        let name = name.replace('_', " ");
        Item::all_items().find(|i| i.name() == name)
    }

    /// Every non-block item, in id order.
    pub fn all_items() -> impl Iterator<Item = Item> {
        let materials = (0..ITEMS.len() as u16).map(|i| Item(FIRST_ITEM + i));
        let tools = (0..TOOL_COUNT + ARMOR_COUNT).map(|i| Item(FIRST_TOOL + i));
        let potions = (0..POTION_COUNT).map(|i| Self::potion(crate::potion::Potion(i as u8)));
        let extra = (0..EXTRA_ITEMS.len() as u16).map(|i| Item(EXTRA_ITEM + i));
        materials
            .chain(tools)
            .chain(potions)
            .chain(extra)
            .chain((0..SURVIVAL_ITEMS.len() as u16).map(|i| Item(SURVIVAL_ITEM + i)))
            .chain((576..607).map(Item))
            .chain((608..611).map(Item))
            .chain((0..MOB_ITEMS.len() as u16).map(|i| Item(MOB_ITEM + i)))
            .chain((0..POTION_COUNT).map(|i| Self::splash_potion(crate::potion::Potion(i as u8))))
            .chain((0..VILLAGE_ITEMS.len() as u16).map(|i| Item(VILLAGE_ITEM + i)))
            .chain([Self::FIRE_CHARGE, Self::MINECART, Self::CHEST_MINECART, Self::HOPPER_MINECART, Self::TNT_MINECART])
            .chain([Self::CROSSBOW, Self::CHARGED_CROSSBOW])
            .chain((0..OVERWORLD_ITEMS.len() as u16).map(|i| Item(OVERWORLD_ITEM + i)))
            .chain((0..MOUNT_ITEMS.len() as u16).map(|i| Item(MOUNT_ITEM + i)))
            .chain((0..ANIMAL_ITEMS.len() as u16).map(|i| Item(ANIMAL_ITEM + i)))
            .chain([Self::TURTLE_HELMET])
            .chain((0..COPPER_ITEMS.len() as u16).map(|i| Item(COPPER_ITEM + i)))
            .chain([Self::ENCHANTED_GOLDEN_APPLE, Self::HONEY_BOTTLE, Self::POWDER_SNOW_BUCKET])
            .chain((0..16).map(|i| Item(CUSHION_ITEM + i)))
            .chain((0..DECOR_ITEMS).map(|i| Item(DECOR_ITEM + i)))
            .chain((0..HAND_ITEMS).map(|i| Item(HAND_ITEM + i)))
            .chain((1255..=1265).map(Item))
            // Icon order: track 3's four icons, then the five that
            // `icon_count` places last (tracks 2 and 4).
            .chain([Self::SUSPICIOUS_STEW, Self::TADPOLE_BUCKET, Self::ARMADILLO_SCUTE, Self::BRUSH, Self::WOLF_ARMOR])
            .chain([Self::BEETROOT_SOUP, Self::HONEYCOMB])
            .chain([Self::TIPPED_ARROW, Self::LINGERING_POTION, Self::DRAGON_BREATH])
            .chain([Self::TORCHFLOWER_SEEDS, Self::PITCHER_POD])
            .chain((crate::world::archaeology::ITEM_FIRST..crate::world::archaeology::ITEM_END).map(Item))
            .chain([Self::RESIN_BRICK])
            .chain(crate::world::jukebox::items())
            .chain(crate::weapons::all())
            // v0.16 Track C: keys, breeze rod, wind charge and ominous
            // bottles take icons after the resin brick; the explorer map
            // draws its own layer.
            .chain((crate::world::trial::ITEM_FIRST..crate::world::trial::ITEM_END).map(Item))
            .chain([Self::FERMENTED_SPIDER_EYE])
            // v0.17 build-5000 ITEM-EQUIP: chainmail, horse and nautilus armor.
            .chain(crate::equipment::all())
            // v0.17 build-5000 ITEM-16-HARNESSES: the sixteen harnesses.
            .chain(crate::content::harness::all())
            // v0.17 build-5000 ITEM-02-EXPERIENCE-BOTTLE.
            .chain([Self::EXPERIENCE_BOTTLE])
            // v0.17 build-5000 ITEM-08-BUNDLE-CORE: the plain and dyed bundles.
            .chain(crate::content::bundle::all())
            // v0.15 Track B: spyglass, book and quill, written book, then the
            // ten banner pattern items.
            .chain([Self::SPYGLASS, Self::WRITABLE_BOOK, Self::WRITTEN_BOOK])
            .chain(crate::content::banner_patterns::every_item())
            // v0.15 Track D: the spectral arrow, blue and brown eggs and the
            // eighteen trim templates.
            .chain(track_d_items())
            // v0.15 Track F: five explorer maps, which draw their own layers.
            .chain(crate::world::explorer_maps::items())
            // v0.16 Track B: elytra, firework rocket and firework star.
            .chain(track_b16_items())
            // v0.16 Track C: the Nether star (its icon follows Track D's).
            .chain([crate::entity::wither::NETHER_STAR])
            // v0.16 Track A: chorus fruit, popped chorus fruit and the shulker shell.
            .chain(crate::content::chorus::items())
            // v0.16 Track D: poplar boats and the sulfur cube bucket.
            .chain(gen5_items())
            // v0.16 Track D: the abandoned camp map, which draws its own layers.
            .chain([crate::world::camp_maps::CAMP_MAP])
            // v0.17 Track D1: the furnace minecart (its icon follows Track D's).
            .chain([Self::FURNACE_MINECART])
            // v0.16 Track G: the End crystal, which draws its own layer.
            .chain([crate::entity::crystal::END_CRYSTAL])
            // v0.18 Track 4: the spawn eggs, appended so every older item
            // keeps its place in `creative_palette` (LAN slot codes); their
            // icons follow the furnace minecart's (`sprite_for_layer` skips
            // the End crystal, which draws its own layer).
            .chain(crate::content::spawn_egg::classic())
            // v1.0 Track 5: the trail ruins' seven pottery sherds, appended
            // after the spawn eggs.
            .chain((crate::world::archaeology::TRAIL_ITEM_FIRST..crate::world::archaeology::TRAIL_ITEM_END).map(Item))
            // v1.4 Track 4: the last nine sherds, appended after them.
            .chain((crate::world::archaeology::DESERT_ITEM_FIRST..crate::world::archaeology::DESERT_ITEM_END).map(Item))
            // Append in release order so older items keep their places.
            // A single array keeps the iterator type below Rust's recursion limit.
            .chain([
                Self::COMMAND_BLOCK_MINECART,         // v1.5 Track 4
                crate::content::ice_ball::ICE_BALL,   // v1.9 Track 3
                crate::content::spawn_egg::FROSTBITE, // v1.9 Track 4
                crate::world::jukebox::FLURRY,        // v1.9 Track 6
                Self::DEBUG_STICK,                    // v1.15
            ])
            // v1.13 Track 1: the mods' items, after every one of the game's.
            .chain(crate::mods::content::items().iter().map(|t| t.item))
    }

    /// Everything a creative player can pick from: blocks, then items.
    pub fn creative_palette() -> impl Iterator<Item = Item> {
        // v1.9: a palette entry's place is its LAN code, so the Freezing
        // potions, which `all_items` lists among older potions, come last.
        let late =
            |i: Item| i.as_potion().or_else(|| i.as_splash_potion()).is_some_and(|p| u16::from(p.0) >= FREEZING_POTION);
        // A charged crossbow is only made by loading one.
        Block::legacy_palette()
            .map(Item::from_block)
            .chain(Item::all_items().filter(|&i| !matches!(i, Self::CHARGED_CROSSBOW | Self::DEBUG_STICK)))
            // v1.13 Track 1: the mods' come last of all.
            .filter(move |&i| !late(i) && !crate::mods::content::owns_item(i.0))
            // v1.9 Track 1: appended after every item (LAN palette codes),
            // with Track 2's ice blocks.
            .chain(Block::appended_palette().map(Item::from_block))
            .chain(Self::late_potions())
            .chain(crate::world::technical_blocks::PALETTE.map(Item::from_block))
            // v1.15: append after the last existing LAN palette code.
            .chain([Self::DEBUG_STICK])
            // v1.13 Track 1.
            .chain(crate::mods::content::blocks().iter().map(|t| Item::from_block(t.default_state())))
            .chain(crate::mods::content::items().iter().map(|t| t.item))
    }

    /// v1.9 Track 3: the Freezing potions, then their splash potions.
    fn late_potions() -> impl Iterator<Item = Item> {
        let freezing = || (FREEZING_POTION..POTION_COUNT).map(|i| crate::potion::Potion(i as u8));
        freezing().map(Self::potion).chain(freezing().map(Self::splash_potion))
    }
}

impl From<Block> for Item {
    fn from(b: Block) -> Self {
        Item::from_block(b)
    }
}

pub(crate) fn lingering_name(p: crate::potion::Potion) -> &'static str {
    static N: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    &N.get_or_init(|| crate::potion::Potion::all().map(|p| format!("lingering {}", p.info().name)).collect())
        [p.0 as usize]
}

/// Stack-specific tipped-arrow names, kept out of the item ID table.
pub(crate) fn tipped_arrow_name(potion: crate::potion::Potion) -> &'static str {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    &NAMES.get_or_init(|| {
        crate::potion::Potion::all()
            .map(|p| {
                if p.effects().next().is_none() {
                    format!("tipped arrow ({})", p.info().id)
                } else {
                    p.info().name.replace("potion", "arrow")
                }
            })
            .collect()
    })[potion.0 as usize]
}

/// "splash potion of x" for each potion, built once.
fn splash_names() -> &'static [&'static str] {
    static NAMES: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        crate::potion::Potion::all()
            .map(|p| {
                let name = p.info().name;
                let name =
                    if name == "water bottle" { "splash water bottle".to_string() } else { format!("splash {name}") };
                &*Box::leak(name.into_boxed_str())
            })
            .collect()
    })
}

/// Index of an item's icon among the item texture layers.
fn sprite_index(item: Item) -> Option<u16> {
    let materials = ITEMS.len() as u16;
    if let Some(k) = crate::equipment::icon_offset(item) {
        return Some(late_icon_base() + 1 + k);
    }
    match item.0 {
        1530 => Some(late_icon_base()),
        // v0.14 harnesses follow the ITEM-EQUIP icons.
        i if (crate::content::harness::ITEM_FIRST..crate::content::harness::ITEM_END).contains(&i) => {
            Some(late_icon_base() + 1 + crate::equipment::ICON_COUNT + i - crate::content::harness::ITEM_FIRST)
        }
        // v0.17 build-5000: the experience bottle follows the harnesses.
        1554 => Some(
            late_icon_base()
                + 1
                + crate::equipment::ICON_COUNT
                + (crate::content::harness::ITEM_END - crate::content::harness::ITEM_FIRST),
        ),
        // v0.15 Track D: its items follow Track B's.
        i if let Some(k) = track_d_items().position(|t| t.0 == i) => Some(track_d_icon_base() + k as u16),
        // v0.16 Track B: its items follow v0.15 Track D's.
        i if let Some(k) = track_b16_items().position(|t| t.0 == i) => {
            Some(track_d_icon_base() + TRACK_D_ICONS as u16 + k as u16)
        }
        // v0.16 Track C: the Nether star follows Track B's items.
        i if i == crate::entity::wither::NETHER_STAR.0 => {
            Some(track_d_icon_base() + TRACK_D_ICONS as u16 + TRACK_B16_ICONS as u16)
        }
        // v0.16 Track D: its items follow the Nether star.
        i if let Some(k) = gen5_items().position(|t| t.0 == i) => {
            Some(track_d_icon_base() + TRACK_D_ICONS as u16 + TRACK_B16_ICONS as u16 + 1 + k as u16)
        }
        // v0.17 Track D1: the furnace minecart follows v0.16 Track D's items.
        i if i == Item::FURNACE_MINECART.0 => {
            Some(track_d_icon_base() + TRACK_D_ICONS as u16 + TRACK_B16_ICONS as u16 + 1 + GEN5_ICONS as u16)
        }
        // v0.18 Track 4: the spawn eggs follow the furnace minecart.
        // v1.0 Track 7: the Ender Dragon's egg follows the Wither's.
        i if (crate::content::spawn_egg::ITEM_FIRST..crate::content::spawn_egg::ALL_END).contains(&i) => Some(
            track_d_icon_base()
                + TRACK_D_ICONS as u16
                + TRACK_B16_ICONS as u16
                + 1
                + GEN5_ICONS as u16
                + 1
                + (i - crate::content::spawn_egg::ITEM_FIRST),
        ),
        // v1.0 Track 5: the trail ruins' sherds follow the spawn eggs.
        i if (crate::world::archaeology::TRAIL_ITEM_FIRST..crate::world::archaeology::TRAIL_ITEM_END).contains(&i) => {
            Some(
                track_d_icon_base()
                    + TRACK_D_ICONS as u16
                    + TRACK_B16_ICONS as u16
                    + 1
                    + GEN5_ICONS as u16
                    + 1
                    + (crate::content::spawn_egg::ALL_END - crate::content::spawn_egg::ITEM_FIRST)
                    + (i - crate::world::archaeology::TRAIL_ITEM_FIRST),
            )
        }
        // v1.4 Track 4: the last nine sherds' icons, before v1.9's.
        i if (crate::world::archaeology::DESERT_ITEM_FIRST..crate::world::archaeology::DESERT_ITEM_END)
            .contains(&i) =>
        {
            Some(
                icon_count() as u16
                    - V19_ICONS as u16
                    - (crate::world::archaeology::DESERT_ITEM_END - crate::world::archaeology::DESERT_ITEM_FIRST)
                    + (i - crate::world::archaeology::DESERT_ITEM_FIRST),
            )
        }
        // v1.9 Track 3: the ice ball's icon ends the list.
        i if i == crate::content::ice_ball::ICE_BALL.0 => Some(icon_count() as u16 - V19_ICONS as u16),
        // v1.9 Track 4: the frostbite's spawn egg follows it.
        i if i == crate::content::spawn_egg::FROSTBITE.0 => Some(icon_count() as u16 - V19_ICONS as u16 + 1),
        // v0.17 build-5000 ITEM-08: the bundles follow the experience bottle.
        i if (crate::content::bundle::ITEM_FIRST..crate::content::bundle::ITEM_END).contains(&i) => Some(
            late_icon_base()
                + 1
                + crate::equipment::ICON_COUNT
                + (crate::content::harness::ITEM_END - crate::content::harness::ITEM_FIRST)
                + 1
                + (i - crate::content::bundle::ITEM_FIRST),
        ),
        // v0.15 Track B: the spyglass, books and pattern items follow the bundles.
        1556..=1558 => Some(track_b_icon_base() + item.0 - 1556),
        i if crate::content::banner_patterns::is_pattern_item(item) => {
            Some(track_b_icon_base() + 3 + i - crate::content::banner_patterns::ITEM_FIRST)
        }
        1280..=1281 => Some(passive_icon_base() + 4 + item.0 - 1280),
        1385..=1386 => Some(passive_icon_base() + 9 + item.0 - 1385),
        1395..=1401 => Some(passive_icon_base() + 11 + item.0 - 1395),
        1330 => Some(passive_icon_base() + 6),
        1332 => Some(passive_icon_base() + 7),
        1333 => Some(passive_icon_base() + 8),
        1368 => Some(passive_icon_base() + 18),
        // v0.16 track B: echo shard, recovery compass, disc fragment, discs.
        i if (crate::world::jukebox::ITEM_FIRST..crate::world::jukebox::ITEM_END).contains(&i) => {
            Some(passive_icon_base() + 19 + i - crate::world::jukebox::ITEM_FIRST)
        }
        i if (crate::weapons::ITEM_FIRST..crate::weapons::ITEM_END).contains(&i) => Some(
            passive_icon_base() + 19 + (crate::world::jukebox::ITEM_END - crate::world::jukebox::ITEM_FIRST) + i
                - crate::weapons::ITEM_FIRST,
        ),
        // v0.16 track C: trial keys, breeze rod, wind charge, ominous bottles.
        1470..=1478 => Some(
            passive_icon_base()
                + 19
                + (crate::world::jukebox::ITEM_END - crate::world::jukebox::ITEM_FIRST)
                + (crate::weapons::ITEM_END - crate::weapons::ITEM_FIRST)
                + item.0
                - 1470,
        ),
        1301..=1304 => Some(passive_icon_base() + item.0 - 1301),
        1040 => Some(turtle_icon()),
        1073 => Some(turtle_icon() + 2 + COPPER_ITEMS.len() as u16),
        1047 => Some(turtle_icon() + 1 + COPPER_ITEMS.len() as u16),
        1071 => Some(turtle_icon() + 3 + COPPER_ITEMS.len() as u16),
        i if (CUSHION_ITEM..CUSHION_ITEM + 16).contains(&i) => {
            Some(turtle_icon() + 4 + COPPER_ITEMS.len() as u16 + i - CUSHION_ITEM)
        }
        // The v0.12 decoration items follow the cushions.
        i if (DECOR_ITEM..DECOR_ITEM + DECOR_ITEMS).contains(&i) => {
            Some(turtle_icon() + 4 + COPPER_ITEMS.len() as u16 + 16 + i - DECOR_ITEM)
        }
        i if (HAND_ITEM..HAND_ITEM + HAND_ITEMS).contains(&i) => {
            Some(turtle_icon() + 4 + COPPER_ITEMS.len() as u16 + 16 + DECOR_ITEMS + i - HAND_ITEM)
        }
        i if (COPPER_ITEM..COPPER_ITEM + COPPER_ITEMS.len() as u16).contains(&i) => {
            Some(turtle_icon() + 1 + i - COPPER_ITEM)
        }
        i if (FIRST_ITEM..FIRST_ITEM + materials).contains(&i) => Some(i - FIRST_ITEM),
        i if item.as_tool().is_some() || item.as_armor().is_some() => Some(materials + i - FIRST_TOOL),
        _ if item.as_potion().is_some() => {
            Some(materials + TOOL_COUNT + ARMOR_COUNT + item.as_potion().unwrap().0 as u16)
        }
        i if (EXTRA_ITEM..EXTRA_ITEM + EXTRA_ITEMS.len() as u16).contains(&i) => {
            Some(materials + TOOL_COUNT + ARMOR_COUNT + POTION_COUNT + i - EXTRA_ITEM)
        }
        i if (SURVIVAL_ITEM..SURVIVAL_ITEM + SURVIVAL_ITEMS.len() as u16).contains(&i) => {
            Some(materials + TOOL_COUNT + ARMOR_COUNT + POTION_COUNT + EXTRA_ITEMS.len() as u16 + i - SURVIVAL_ITEM)
        }
        // The integration branch stored shears at 607. They are item 512 now;
        // a saved 607 still draws the same icon.
        607 => Some(materials + TOOL_COUNT + ARMOR_COUNT + POTION_COUNT + EXTRA_ITEMS.len() as u16),
        // Dyes and colour items, then the bastion/mob materials, after the survival items.
        576..=606 | 608..=610 => {
            let base = materials + TOOL_COUNT + ARMOR_COUNT + POTION_COUNT + EXTRA_ITEMS.len() as u16;
            let past_shears = u16::from(item.0 > 607);
            Some(base + SURVIVAL_ITEMS.len() as u16 + item.0 - 576 - past_shears)
        }
        i if (MOB_ITEM..MOB_ITEM + MOB_ITEMS.len() as u16).contains(&i) => Some(
            materials
                + TOOL_COUNT
                + ARMOR_COUNT
                + POTION_COUNT
                + EXTRA_ITEMS.len() as u16
                + SURVIVAL_ITEMS.len() as u16
                + 34
                + i
                - MOB_ITEM,
        ),
        // Splash potions come last, after every mob item.
        _ if item.as_splash_potion().is_some() => Some(
            materials
                + TOOL_COUNT
                + ARMOR_COUNT
                + POTION_COUNT
                + EXTRA_ITEMS.len() as u16
                + SURVIVAL_ITEMS.len() as u16
                + 34
                + MOB_ITEMS.len() as u16
                + item.as_splash_potion().unwrap().0 as u16,
        ),
        i if (VILLAGE_ITEM..VILLAGE_ITEM + VILLAGE_ITEMS.len() as u16).contains(&i) => Some(
            materials
                + TOOL_COUNT
                + ARMOR_COUNT
                + POTION_COUNT
                + EXTRA_ITEMS.len() as u16
                + SURVIVAL_ITEMS.len() as u16
                + 34
                + MOB_ITEMS.len() as u16
                + POTION_COUNT
                + i
                - VILLAGE_ITEM,
        ),
        760..=764 => Some(base_icon_count() as u16 - 5 - NETHER_MOB_ITEMS.len() as u16 + (item.0 - 760)),
        // Nether-mob items follow the fire charge.
        i if (NETHER_MOB_ITEM..NETHER_MOB_ITEM + NETHER_MOB_ITEMS.len() as u16).contains(&i) => {
            Some(base_icon_count() as u16 - NETHER_MOB_ITEMS.len() as u16 + i - NETHER_MOB_ITEM)
        }
        // v0.6 Overworld items come last.
        i if (OVERWORLD_ITEM..OVERWORLD_ITEM + OVERWORLD_ITEMS.len() as u16).contains(&i) => {
            Some(base_icon_count() as u16 + i - OVERWORLD_ITEM)
        }
        i if (MOUNT_ITEM..MOUNT_ITEM + MOUNT_ITEMS.len() as u16).contains(&i) => {
            Some(base_icon_count() as u16 + OVERWORLD_ITEMS.len() as u16 + i - MOUNT_ITEM)
        }
        i if (ANIMAL_ITEM..ANIMAL_ITEM + ANIMAL_ITEMS.len() as u16).contains(&i) => {
            Some(base_icon_count() as u16 + OVERWORLD_ITEMS.len() as u16 + MOUNT_ITEMS.len() as u16 + i - ANIMAL_ITEM)
        }
        _ => None,
    }
}

/// How many item icons there are (layers of the item texture array).
pub const fn icon_count() -> u32 {
    late_icon_base() as u32
        + 1 // Fermented spider eye.
        + crate::equipment::ICON_COUNT as u32
        + (crate::content::harness::ITEM_END - crate::content::harness::ITEM_FIRST) as u32
        + 1 // Experience bottle.
        + (crate::content::bundle::ITEM_END - crate::content::bundle::ITEM_FIRST) as u32
        + 3 // v0.15 Track B: spyglass, book and quill, written book.
        + (crate::content::banner_patterns::ITEM_END - crate::content::banner_patterns::ITEM_FIRST) as u32
        + TRACK_D_ICONS
        + TRACK_B16_ICONS
        + 1 // v0.16 Track C: the Nether star.
        + GEN5_ICONS
        + 1 // v0.17 Track D1: the furnace minecart.
        + (crate::content::spawn_egg::ALL_END - crate::content::spawn_egg::ITEM_FIRST) as u32 // v0.18 Track 4, v1.0 Track 7.
        + (crate::world::archaeology::TRAIL_ITEM_END - crate::world::archaeology::TRAIL_ITEM_FIRST) as u32 // v1.0 Track 5.
        + (crate::world::archaeology::DESERT_ITEM_END - crate::world::archaeology::DESERT_ITEM_FIRST) as u32 // v1.4 Track 4.
        + V19_ICONS
}

/// v1.9's items' icons, after the v1.4 sherds: Track 3's ice ball, then
/// Track 4's frostbite spawn egg.
const V19_ICONS: u32 = 2;

/// v0.16 Track B's items, in icon order (after v0.15 Track D's).
fn track_b16_items() -> impl Iterator<Item = Item> {
    [
        crate::content::elytra::ELYTRA,
        crate::content::fireworks::FIREWORK_ROCKET,
        crate::content::fireworks::FIREWORK_STAR,
    ]
    .into_iter()
}
const TRACK_B16_ICONS: u32 = 3;

/// v0.15 Track D's first icon, after Track B's.
const fn track_d_icon_base() -> u16 {
    track_b_icon_base() + 3 + (crate::content::banner_patterns::ITEM_END - crate::content::banner_patterns::ITEM_FIRST)
}

/// v0.15 Track B's first icon, after the bundles.
const fn track_b_icon_base() -> u16 {
    late_icon_base()
        + 1
        + crate::equipment::ICON_COUNT
        + (crate::content::harness::ITEM_END - crate::content::harness::ITEM_FIRST)
        + 1
        + (crate::content::bundle::ITEM_END - crate::content::bundle::ITEM_FIRST)
}

/// v0.15 Track D's items, in icon order.
fn track_d_items() -> impl Iterator<Item = Item> {
    [Item::SPECTRAL_ARROW, crate::content::farm_variant::BLUE_EGG, crate::content::farm_variant::BROWN_EGG]
        .into_iter()
        .chain(crate::content::trim::all())
}
const TRACK_D_ICONS: u32 = 3 + (crate::content::trim::ITEM_END - crate::content::trim::ITEM_FIRST) as u32;

/// v0.16 Track D's items (ids 1705..=1729), in icon order.
fn gen5_items() -> impl Iterator<Item = Item> {
    [Item::POPLAR_BOAT, Item::POPLAR_CHEST_BOAT, crate::entity::sulfur_cube::BUCKET].into_iter()
}
const GEN5_ICONS: u32 = 3;

/// The fermented spider eye's icon: icons appended in v0.14 follow it.
const fn late_icon_base() -> u16 {
    (passive_icon_base() as u32
        + 4
        + 5
        + 2
        + 7
        + 1
        + (crate::world::jukebox::ITEM_END - crate::world::jukebox::ITEM_FIRST) as u32
        + (crate::weapons::ITEM_END - crate::weapons::ITEM_FIRST) as u32
        + 9) as u16
}

const fn passive_icon_base() -> u16 {
    turtle_icon() + 1 + COPPER_ITEMS.len() as u16 + 3 + 16 + DECOR_ITEMS + HAND_ITEMS
}

/// The turtle helmet's icon follows the animal items; copper equipment follows it,
/// then the enchanted golden apple, the honey bottle and the powder snow bucket.
const fn turtle_icon() -> u16 {
    (base_icon_count() + OVERWORLD_ITEMS.len() as u32 + MOUNT_ITEMS.len() as u32 + ANIMAL_ITEMS.len() as u32) as u16
}

/// Icons up to and including the Nether-mob items.
const fn base_icon_count() -> u32 {
    ITEMS.len() as u32
        + (TOOL_COUNT + ARMOR_COUNT + POTION_COUNT) as u32
        + EXTRA_ITEMS.len() as u32
        + SURVIVAL_ITEMS.len() as u32
        + 34
        + MOB_ITEMS.len() as u32
        + POTION_COUNT as u32
        + VILLAGE_ITEMS.len() as u32
        + 5
        + NETHER_MOB_ITEMS.len() as u32
}

/// Compass needle frames, after the item icons. Frame 0 points up.
pub const COMPASS_FRAMES: u16 = 32;
/// Clock frames, after the compass. Frame 0 is noon.
pub const CLOCK_FRAMES: u16 = 64;

/// Recovery compass needle frames, after the clock. Frame 0 points up.
pub const RECOVERY_FRAMES: u16 = 32;

/// Extra icon layers for the compass, clock and recovery compass animations.
pub const fn animated_icons() -> u32 {
    COMPASS_FRAMES as u32 + CLOCK_FRAMES as u32 + RECOVERY_FRAMES as u32
}

/// Where the player is facing, where the world spawn is, and what time it is.
/// Inventory and hand icons read this when they draw a compass or clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct Dial {
    pub yaw: f32,
    pub x: f64,
    pub z: f64,
    pub spawn_x: f64,
    pub spawn_z: f64,
    pub spawn_dimension: crate::world::terrain::Dimension,
    pub dimension: crate::world::terrain::Dimension,
    /// A lodestone compass's needle: its lodestone (`None` once lost or in
    /// another dimension); see [`Dial::for_stack`].
    pub lodestone: Option<Option<(f64, f64)>>,
    /// 0 sunrise, 0.25 noon, 0.5 sunset, 0.75 midnight.
    pub day_time: f32,
    /// Wobbling needle turn (0..1) a compass shows where it has no natural target.
    pub spin: f32,
    /// Wobbling dial turn (0..1) a clock shows outside natural dimensions.
    pub clock_spin: f32,
    /// The holder's last death (`Player.getLastDeathLocation`), which a
    /// recovery compass points to in that dimension.
    pub death: Option<(glam::IVec3, crate::world::terrain::Dimension)>,
}

/// The client's `NeedleDirectionHelper.Wobbler`: eases a needle toward a target turn once
/// per game tick. A compass or clock outside the Overworld chases a fresh random target
/// every tick, which makes it jitter around the dial.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wobbler {
    rotation: f64,
    velocity: f64,
    tick: Option<u64>,
}

impl Wobbler {
    /// Steps once for game tick `tick` (later reads in the same tick change nothing) and
    /// returns the current turn in `0..1`.
    pub fn update(&mut self, tick: u64, target: f64) -> f64 {
        if self.tick != Some(tick) {
            self.tick = Some(tick);
            let toward = (target - self.rotation + 0.5).rem_euclid(1.0) - 0.5;
            self.velocity = (self.velocity + toward * 0.1) * 0.8;
            self.rotation = (self.rotation + self.velocity).rem_euclid(1.0);
        }
        self.rotation
    }
}

/// A uniform random number in `0..1` for visual-only effects (`Math.random()` on the client).
pub fn visual_random() -> f64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static STATE: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);
    let mut z = STATE.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

impl Dial {
    fn overworld(self) -> bool {
        self.dimension == crate::world::terrain::Dimension::Overworld
    }

    /// This dial as `stack` reads it (`CompassAngleState`): a lodestone
    /// compass points to its lodestone in this dimension and spins once the
    /// lodestone is gone or elsewhere.
    pub fn for_stack(self, stack: &crate::inventory::Stack) -> Self {
        let lodestone = stack
            .lodestone
            .map(|l| l.target.filter(|&(_, d)| d == self.dimension).map(|(p, _)| (p.x as f64 + 0.5, p.z as f64 + 0.5)));
        Self { lodestone, ..self }
    }

    /// Java's compass angle, as one of 32 frames. Outside the target level it wobbles at random.
    pub fn compass_frame(self) -> u16 {
        let target = match self.lodestone {
            Some(lodestone) => lodestone,
            None => (self.dimension == self.spawn_dimension).then_some((self.spawn_x, self.spawn_z)),
        };
        let Some((tx, tz)) = target else {
            return (self.spin.rem_euclid(1.0) * COMPASS_FRAMES as f32).round() as u16 % COMPASS_FRAMES;
        };
        let bearing = (tz - self.z).atan2(tx - self.x) as f32;
        let relative = (self.yaw - bearing).rem_euclid(std::f32::consts::TAU);
        ((relative / std::f32::consts::TAU) * COMPASS_FRAMES as f32).round() as u16 % COMPASS_FRAMES
    }

    /// `CompassAngleState` with the `RECOVERY` target: the needle points to
    /// the last death in this dimension, and wobbles at random otherwise.
    pub fn recovery_frame(self) -> u16 {
        let Some((at, _)) = self.death.filter(|&(_, d)| d == self.dimension) else {
            return (self.spin.rem_euclid(1.0) * RECOVERY_FRAMES as f32).round() as u16 % RECOVERY_FRAMES;
        };
        let (tx, tz) = (at.x as f64 + 0.5, at.z as f64 + 0.5);
        let bearing = (tz - self.z).atan2(tx - self.x) as f32;
        let relative = (self.yaw - bearing).rem_euclid(std::f32::consts::TAU);
        ((relative / std::f32::consts::TAU) * RECOVERY_FRAMES as f32).round() as u16 % RECOVERY_FRAMES
    }

    /// Java's celestial angle: frame 0 is noon. Outside the overworld it wobbles at random.
    pub fn clock_frame(self) -> u16 {
        if !self.overworld() {
            return (self.clock_spin.rem_euclid(1.0) * CLOCK_FRAMES as f32).round() as u16 % CLOCK_FRAMES;
        }
        let celestial = (self.day_time - 0.25).rem_euclid(1.0);
        (celestial * CLOCK_FRAMES as f32).round() as u16 % CLOCK_FRAMES
    }

    /// Same world and time, from another player's eyes.
    pub fn at(self, yaw: f32, x: f64, z: f64) -> Self {
        Self { yaw, x, z, ..self }
    }

    /// ItemModelResolver.updateForNonLiving uses the item's own entity
    /// as the owner. Only a player can have a recovery target.
    pub fn on_entity(self, position: glam::DVec3, yaw: f32) -> Self {
        Self { yaw, x: position.x, z: position.z, death: None, lodestone: None, ..self }
    }
}

impl Item {
    /// The animated layer for a compass or clock. Other items keep [`icon_layer`].
    pub fn dial_layer(self, dial: Dial) -> Option<u16> {
        let base = icon_count() as u16;
        if self == Self::COMPASS {
            Some(tex::item_layer(base + dial.compass_frame()))
        } else if self == Self::CLOCK {
            Some(tex::item_layer(base + COMPASS_FRAMES + dial.clock_frame()))
        } else if self == Self::RECOVERY_COMPASS {
            Some(tex::item_layer(base + COMPASS_FRAMES + CLOCK_FRAMES + dial.recovery_frame()))
        } else {
            None
        }
    }
}

/// v1.0 gap track 6: the block whose model a stack is drawn with as an
/// icon, a dropped item, a held item or a framed one (a copper golem statue
/// in its pose), or `None` when it is drawn as a flat sprite: its item
/// icon, or the block's own sprite for a flat block item.
pub fn model_block(stack: &crate::inventory::Stack) -> Option<crate::world::block::Block> {
    // v1.8 Track 3: a resource pack's model (a mesh, a flat sprite or
    // nothing) stands in for the block's.
    if crate::resource_pack::models::item_kind(stack) != crate::resource_pack::models::Kind::Own
        || crate::content::item_models::has_mesh(stack.item)
    {
        return None;
    }
    crate::world::copper_golem_statue::item_model(*stack).or_else(|| stack.item.block()).filter(|b| !b.flat_icon())
}

/// v1.8 Track 3: the animated compass or clock frame the game's own model
/// of `stack` shows ([`Item::dial_layer`]); none when a resource pack
/// draws the stack (its definition picks the frame itself). With no
/// owner, even a bound lodestone compass has a fixed dial.
pub fn own_dial_layer(stack: &crate::inventory::Stack, dial: impl Into<Option<Dial>>) -> Option<u16> {
    if crate::resource_pack::models::item_kind(stack) != crate::resource_pack::models::Kind::Own {
        return None;
    }
    // With no owner NeedleDirectionHelper returns zero, the frame
    // for noon on a clock or straight ahead on a compass.
    let dial = match dial.into() {
        Some(owner) => owner.for_stack(stack),
        None => Dial { day_time: 0.25, spawn_x: 1., ..Default::default() },
    };
    stack.item.dial_layer(dial)
}

/// v1.0 gap track 6b: whether a stack is drawn in 3D (a block model or an
/// item mesh, `content::item_models`) rather than as a flat sprite.
pub fn drawn_3d(stack: &crate::inventory::Stack) -> bool {
    model_block(stack).is_some() || crate::content::item_models::has_mesh_for(stack)
}

/// Layer of a status effect's icon: in the item icon array, after every
/// item and the compass and clock frames.
pub fn effect_icon_layer(effect: crate::simulation::effects::Effect) -> u16 {
    tex::item_layer(icon_count() as u16 + animated_icons() as u16 + effect as u16)
}

/// v1.0 gap track 6: the open-bundle icons, after the status effects: each
/// bundle's back then front, plain first (`bundle_open_back` and
/// `bundle_open_front` in Java's item models).
pub const OPEN_BUNDLE_ICONS: u32 = 2 * (crate::content::bundle::ITEM_END - crate::content::bundle::ITEM_FIRST) as u32;

/// The first open-bundle icon's index in the item icon array.
pub fn open_bundle_icon_base() -> u16 {
    (icon_count() + animated_icons() + crate::simulation::effects::Effect::ALL.len() as u32) as u16
}

/// v1.0 gap track 6: the layers of bundle `item`'s open back and front.
pub fn open_bundle_layers(item: Item) -> Option<(u16, u16)> {
    let i =
        item.0.checked_sub(crate::content::bundle::ITEM_FIRST).filter(|_| crate::content::bundle::is_bundle(item))?;
    let back = open_bundle_icon_base() + 2 * i;
    Some((tex::item_layer(back), tex::item_layer(back + 1)))
}

/// The open-bundle sprite on item icon `index` past the status effects.
pub fn open_bundle_sprite(index: u16) -> Option<Sprite> {
    let i = index.checked_sub(open_bundle_icon_base())?;
    let item = Item(crate::content::bundle::ITEM_FIRST + i / 2);
    let Sprite::Bundle(c) = crate::content::bundle::is_bundle(item).then(|| item.info().sprite)? else { return None };
    Some(if i % 2 == 0 { Sprite::BundleOpenBack(c) } else { Sprite::BundleOpenFront(c) })
}

/// v1.0 gap track 6b: the first icon of the block items Java draws as
/// sprites (`content::block_item_sprites`), after the open bundles.
pub fn block_item_icon_base() -> u16 {
    open_bundle_icon_base() + OPEN_BUNDLE_ICONS as u16
}

/// v1.0 second gap round R3: the icon of a crossbow loaded with a firework
/// rocket, after the block items drawn as sprites.
pub fn crossbow_firework_icon() -> u16 {
    block_item_icon_base() + crate::content::block_item_sprites::ICONS as u16
}

/// v1.0 second gap round R3: icons after the block items drawn as sprites
/// (the rocket-loaded crossbow).
pub const LATE_STACK_ICONS: u32 = 1;

/// v1.1 Track 7: icons after the rocket-loaded crossbow: the bow's three
/// pulling sprites, the crossbow's three, then a tipped arrow and a
/// lingering potion for every potion in [`crate::potion::Potion`] order
/// (Java's tinted layers, baked per potion as the potion and splash potion
/// icons are). v1.14 Track 19: last, a fishing rod whose line is out.
pub const TRACK7_ICONS: u32 = 6 + 2 * crate::potion::Potion::COUNT as u32 + 1;

/// The first of [`TRACK7_ICONS`].
pub fn track7_icon_base() -> u16 {
    crossbow_firework_icon() + LATE_STACK_ICONS as u16
}

/// The sprite on item icon `index` among [`TRACK7_ICONS`].
pub fn track7_sprite(index: u16) -> Option<Sprite> {
    let i = index.checked_sub(track7_icon_base())?;
    let potions = crate::potion::Potion::COUNT as u16;
    Some(match i {
        0..=2 => Sprite::BowPulling(i as u8),
        3..=5 => Sprite::CrossbowPulling(i as u8 - 3),
        _ if i < 6 + potions => Sprite::TintedArrow(crate::potion::Potion((i - 6) as u8).colour()),
        _ if i < 6 + 2 * potions => Sprite::LingeringBottle(crate::potion::Potion((i - 6 - potions) as u8).colour()),
        _ if i < TRACK7_ICONS as u16 => Sprite::FishingRodCast,
        _ => return None,
    })
}

/// v1.14 Track 19: the sprite `items/fishing_rod.json` draws while its
/// holder's line is out (`minecraft:fishing_rod/cast`).
pub fn cast_rod_layer() -> u16 {
    tex::item_layer(track7_icon_base() + TRACK7_ICONS as u16 - 1)
}

/// v1.1 Track 7: the sprite Java's `items/bow.json` and `items/crossbow.json`
/// draw while their holder is using the item (`minecraft:using_item`),
/// `used` ticks in: the bow by `minecraft:use_duration` scaled by 0.05
/// (`bow_pulling_1` from 0.65, `_2` from 0.9, `_0` below), the crossbow by
/// `minecraft:crossbow/pull`, the use over its charge time `charge`
/// (`crossbow_pulling_1` from 0.58, `_2` from 1.0). `None` for any other
/// item. Worked in `f32` as Java's `RangeSelectItemModel` does.
pub fn pulling_layer(item: Item, used: u32, charge: u32) -> Option<u16> {
    let stage = |value: f32, one: f32, two: f32| u16::from(value >= one) + u16::from(value >= two);
    let index = match item {
        Item::BOW => stage(used as f32 * 0.05, 0.65, 0.9),
        Item::CROSSBOW => 3 + stage(used as f32 / charge.max(1) as f32, 0.58, 1.0),
        _ => return None,
    };
    Some(tex::item_layer(track7_icon_base() + index))
}

/// v1.0 second gap round R3: the flat layer `stack` shows: its item's
/// [`Item::flat_layer`], except where Java's item model selects on the
/// stack. A loaded crossbow follows `items/crossbow.json`'s `charge_type`:
/// an arrow shows `crossbow_arrow` (the charged crossbow's own icon), a
/// rocket `crossbow_firework`.
pub fn stack_flat_layer(stack: &crate::inventory::Stack) -> Option<u16> {
    // v1.7 Track 3: a resource pack's `item/generated` model's sprite.
    if let Some((layer, _)) = crate::resource_pack::models::item_flat(stack) {
        return Some(layer);
    }
    if stack.item == Item::from_block(Block::LIGHT) {
        // Read the model selector directly. Resolving a placement builds a
        // property list, which the hotbar and hand don't need each frame.
        let level = stack.own().and_then(|o| o.block_state.as_ref()).and_then(|state| state.get("level"));
        // The model matches the property string exactly. "07" and "+7"
        // fall back to the default sprite, just like an unknown value.
        let level = level
            .filter(|s| s.len() == 1 || (s.len() == 2 && s.starts_with('1')))
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|&v| v < 16)
            .unwrap_or(15);
        return Some(crate::world::technical_blocks::t::LIGHT + level);
    }
    if stack.item == Item::CHARGED_CROSSBOW && stack.entity_data == crate::session::ranged::FIREWORK_BOLT {
        return Some(tex::item_layer(crossbow_firework_icon()));
    }
    // v1.1 Track 7: `items/tipped_arrow.json` and `lingering_potion.json`
    // tint their first layer by the stack's potion (`minecraft:potion`,
    // Java's default colour, water's, without one).
    let potions = crate::potion::Potion::COUNT as u16;
    let potion = |p: Option<crate::potion::Potion>| u16::from(p.unwrap_or(crate::potion::Potion::WATER).0);
    if stack.item == Item::TIPPED_ARROW {
        return Some(tex::item_layer(track7_icon_base() + 6 + potion(stack.arrow_potion())));
    }
    if stack.item == Item::LINGERING_POTION {
        return Some(tex::item_layer(track7_icon_base() + 6 + potions + potion(stack.lingering_contents())));
    }
    stack.item.flat_layer()
}

impl Item {
    /// The layer an item drawn flat shows (a slot icon, a held or dropped
    /// sprite): its own icon, or a flat block item's block sprite.
    pub fn flat_layer(self) -> Option<u16> {
        if let Some(i) = crate::content::block_item_sprites::index(self) {
            return Some(tex::item_layer(block_item_icon_base() + i));
        }
        // v1.8 Track 4: Java's grass-tinted items show the items' colour.
        if let Some(layer) = crate::content::grass_items::flat_layer(self) {
            return Some(layer);
        }
        self.block().map(|b| flat_block(b).info().tex[0]).or_else(|| self.icon_layer())
    }
}

/// The block whose sprite a flat block item shows: of a tall plant, its
/// upper half, where the flowers are (Java's `item/peony` shows
/// `block/peony_top`).
pub(crate) fn flat_block(block: Block) -> Block {
    use crate::world::{overworld_blocks::DOUBLE_PLANTS, sniffer_plants::PITCHER_PLANT};
    if DOUBLE_PLANTS.contains(&block) || block == PITCHER_PLANT { Block(block.0 + 1) } else { block }
}

/// v1.0 gap track 6b: whether a stack draws translucent held, dropped or
/// framed: Java gives a block item its block's chunk layer
/// (`ItemBlockRenderTypes`), so stained glass and its panes, tinted glass,
/// ice, slime and honey blocks blend; plain glass is cut out.
pub fn translucent(stack: &crate::inventory::Stack) -> bool {
    stack.item.block().is_some_and(crate::world::block::Block::item_translucent)
}

/// The sprite drawn on item icon `index` (see `tex::item_layer`).
pub fn sprite_for_layer(index: u16) -> Option<Sprite> {
    Item::all_items()
        // v0.16 Track A's chorus items draw block texture layers.
        .filter(|i| {
            !i.is_map()
                && !matches!(*i, Item::SUSPICIOUS_STEW | Item::DEBUG_STICK)
                && !crate::content::chorus::is_item(*i)
                && *i != crate::entity::crystal::END_CRYSTAL
                // v1.5 Track 4: so does the command block minecart.
                && *i != Item::COMMAND_BLOCK_MINECART
        })
        .nth(index as usize)
        .map(|i| i.info().sprite)
}

fn tool_name(kind: ToolKind, tier: Tier) -> &'static str {
    const NAMES: [[&str; 5]; 5] = [
        ["wooden pickaxe", "wooden shovel", "wooden axe", "wooden hoe", "wooden sword"],
        ["stone pickaxe", "stone shovel", "stone axe", "stone hoe", "stone sword"],
        ["iron pickaxe", "iron shovel", "iron axe", "iron hoe", "iron sword"],
        ["golden pickaxe", "golden shovel", "golden axe", "golden hoe", "golden sword"],
        ["diamond pickaxe", "diamond shovel", "diamond axe", "diamond hoe", "diamond sword"],
    ];
    NAMES[tier as usize][kind as usize]
}

fn armor_name(piece: ArmorPiece, material: ArmorMaterial) -> &'static str {
    const NAMES: [[&str; 4]; 4] = [
        ["leather cap", "leather tunic", "leather pants", "leather boots"],
        ["iron helmet", "iron chestplate", "iron leggings", "iron boots"],
        ["golden helmet", "golden chestplate", "golden leggings", "golden boots"],
        ["diamond helmet", "diamond chestplate", "diamond leggings", "diamond boots"],
    ];
    NAMES[material as usize][piece as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extended_block_items_do_not_collide_with_saved_item_ids() {
        for block in [Block::NETHERITE_BLOCK, Block(32765), Block(32766), Block(32767)] {
            let item = Item::from_block(block);
            assert_eq!(item.block(), Some(block));
            assert_eq!(Item::from_name(item.name()), Some(item));
        }
        assert_eq!(Item::from_block(Block::NETHERITE_BLOCK).0, 222);
        assert_eq!(Item::from_block(Block(256)).0, BLOCK_ITEM_BASE + 256);
        assert_eq!(Item(BLOCK_ITEM_BASE + 255).block(), None);
        assert_eq!(Item(BLOCK_ITEM_BASE - 1).block(), None);
        assert_eq!(Item(u16::MAX).block(), Some(Block(crate::world::block::STATE_CAPACITY as u16 - 1)));
        assert_eq!(Item::STICK.0, FIRST_ITEM);
        assert_eq!(Item::STICK.block(), None);
    }

    /// Java 26.3 `Foods`/`Consumables`/`Items` for both golden apples.
    #[test]
    fn golden_apples_match_the_reference_foods_and_effects() {
        use crate::simulation::effects::Effect::{Absorption, FireResistance, Regeneration, Resistance};
        assert_eq!(Item::GOLDEN_APPLE.food(), Some((4, 9.6)));
        assert_eq!(Item::ENCHANTED_GOLDEN_APPLE.food(), Some((4, 9.6)));
        assert_eq!(Item::GOLDEN_APPLE.food_effects(), &[(Regeneration, 1, 100), (Absorption, 0, 2400)]);
        assert_eq!(
            Item::ENCHANTED_GOLDEN_APPLE.food_effects(),
            &[(Regeneration, 1, 400), (Resistance, 0, 6000), (FireResistance, 0, 6000), (Absorption, 3, 2400)]
        );
        for apple in [Item::GOLDEN_APPLE, Item::ENCHANTED_GOLDEN_APPLE] {
            assert_eq!(apple.food_effect_chance(), 1.0);
            assert!(apple.always_edible() && apple.max_stack() == 64 && apple.durability().is_none());
            assert!(apple.icon_layer().is_some());
            assert!(Item::creative_palette().any(|i| i == apple));
        }
        // Only the enchanted one has the glint override and RARE rarity.
        assert!(Item::ENCHANTED_GOLDEN_APPLE.has_glint() && Item::ENCHANTED_GOLDEN_APPLE.is_rare());
        assert!(!Item::GOLDEN_APPLE.has_glint() && !Item::GOLDEN_APPLE.is_rare());
        // R14 (PRO-07): `Rarity.EPIC` registrations (light purple names).
        for name in ["mace", "heavy_core", "dragon_egg", "elytra", "silence_armor_trim_smithing_template"] {
            let item = Item::from_name(name).unwrap_or_else(|| panic!("{name}"));
            assert!(item.is_epic() && !item.is_rare(), "{name}");
        }
        assert!(!Item::from_name("trident").unwrap().is_epic());
        assert_eq!(Item::from_name("minecraft:enchanted_golden_apple"), Some(Item::ENCHANTED_GOLDEN_APPLE));
        assert_eq!(Item::ENCHANTED_GOLDEN_APPLE.name(), "enchanted golden apple");
        // Modern Java has no crafting recipe for it.
        assert!(!crate::crafting::recipes().iter().any(|r| r.result.item == Item::ENCHANTED_GOLDEN_APPLE));
        // Saved ids stay put: 1047 is the first id after the audit potion slots.
        assert_eq!(Item::ENCHANTED_GOLDEN_APPLE.0, 1047);
        assert_eq!(Item::GOLDEN_APPLE.0, 681);
    }

    #[test]
    fn armor_has_names_defense_and_durability() {
        let chest = Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Iron);
        assert_eq!(chest.name(), "iron chestplate");
        assert_eq!(chest.as_armor(), Some((ArmorPiece::Chestplate, ArmorMaterial::Iron)));
        assert_eq!(chest.durability(), Some(240));
        assert_eq!(chest.max_stack(), 1);
        assert_eq!(Item::tool(ToolKind::Sword, Tier::Diamond).as_armor(), None);
        let full: u8 = ArmorPiece::ALL.iter().map(|&p| ArmorMaterial::Diamond.defense(p)).sum();
        assert_eq!(full, 20);
    }

    #[test]
    fn netherite_resources_have_icons_names_and_survive_stack_saves() {
        for item in
            [Block::ANCIENT_DEBRIS.into(), Block::NETHERITE_BLOCK.into(), Item::NETHERITE_SCRAP, Item::NETHERITE_INGOT]
        {
            assert_eq!(Item::from_name(&item.name().replace(' ', "_")), Some(item));
            assert!(Item::creative_palette().any(|i| i == item));
            let stack = Some(crate::inventory::Stack::new(item, 64));
            let saved = crate::inventory::stack_to_string(stack);
            assert_eq!(crate::inventory::stack_from_str(&saved), Some(stack));
            if item.block().is_none() {
                assert!(item.icon_layer().is_some());
            }
        }
    }

    #[test]
    fn netherite_gear_has_java_ids_stats_and_fire_resistance() {
        use crate::inventory::{Stack, stack_from_str, stack_to_string};
        assert_eq!(Item::NETHERITE_UPGRADE, Item(310));
        assert_eq!(Item::NETHERITE_UPGRADE.name(), "netherite upgrade smithing template");
        assert!(!Item::NETHERITE_UPGRADE.fire_resistant(), "Java's templates burn");
        assert_eq!(Item::tool(ToolKind::Pickaxe, Tier::Netherite), Item(311));
        assert_eq!(Item::tool(ToolKind::Sword, Tier::Netherite), Item(315));
        assert_eq!(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Netherite), Item(316));
        assert_eq!(Item::armor(ArmorPiece::Boots, ArmorMaterial::Netherite), Item(319));
        // Every tier and material maps to its own id and back.
        let mut ids = std::collections::HashSet::new();
        for tier in Tier::ALL {
            for kind in TOOL_KINDS {
                let item = Item::tool(kind, tier);
                assert_eq!(item.as_tool(), Some((kind, tier)), "{item:?}");
                assert!(ids.insert(item));
            }
        }
        for material in ArmorMaterial::ALL {
            for piece in ArmorPiece::ALL {
                let item = Item::armor(piece, material);
                assert_eq!(item.as_armor(), Some((piece, material)), "{item:?}");
                assert!(ids.insert(item));
            }
        }
        let pick = Item::tool(ToolKind::Pickaxe, Tier::Netherite);
        assert_eq!((pick.name(), pick.durability(), pick.max_stack()), ("netherite pickaxe", Some(2031), 1));
        assert_eq!((Tier::Netherite.speed(), Tier::Netherite.level()), (9.0, 4));
        let durability: Vec<_> =
            ArmorPiece::ALL.map(|p| Item::armor(p, ArmorMaterial::Netherite).durability().unwrap()).into();
        assert_eq!(durability, [407, 592, 555, 481]);
        let full: u8 = ArmorPiece::ALL.iter().map(|&p| ArmorMaterial::Netherite.defense(p)).sum();
        assert_eq!(full, 20);
        assert_eq!((ArmorMaterial::Netherite.toughness(), ArmorMaterial::Diamond.toughness()), (3.0, 2.0));
        assert_eq!(ArmorMaterial::Netherite.knockback_resistance(), 0.1);
        assert_eq!(ArmorMaterial::Diamond.knockback_resistance(), 0.0);
        for item in Item::all_items().filter(|i| i.name().starts_with("netherite ") && *i != Item::NETHERITE_UPGRADE) {
            assert!(item.fire_resistant(), "{}", item.name());
        }
        assert!(!Item::tool(ToolKind::Sword, Tier::Diamond).fire_resistant());
        // Damage and enchantments survive a save.
        let enchants = crate::enchant::Enchants::NONE.with(crate::enchant::Enchantment::Sharpness, 5);
        let sword = Some(Stack {
            damage: 77,
            enchants,
            repair_cost: 7,
            ..Stack::new(Item::tool(ToolKind::Sword, Tier::Netherite), 1)
        });
        assert_eq!(stack_from_str(&stack_to_string(sword)), Some(sword));
    }

    #[test]
    fn blocks_are_items_with_the_same_id() {
        let i = Item::from(Block::COBBLESTONE);
        assert_eq!(i.block(), Some(Block::COBBLESTONE));
        assert_eq!(i.name(), "cobblestone");
        assert_eq!(Item::from(Block::AIR).block(), None);
        assert_eq!(Item::COAL.block(), None);
    }

    #[test]
    fn tools_have_names_tiers_and_durability() {
        let pick = Item::tool(ToolKind::Pickaxe, Tier::Iron);
        assert_eq!(pick.name(), "iron pickaxe");
        assert_eq!(pick.as_tool(), Some((ToolKind::Pickaxe, Tier::Iron)));
        assert_eq!(pick.durability(), Some(250));
        assert_eq!(pick.max_stack(), 1);
        assert_eq!(Item::tool(ToolKind::Sword, Tier::Gold).name(), "golden sword");
        assert_eq!(Item::STICK.as_tool(), None);
    }

    #[test]
    fn names_round_trip_and_ids_are_unique() {
        let all: Vec<Item> = Item::creative_palette().collect();
        for &i in &all {
            assert!(i.is_valid(), "{i:?}");
            assert_eq!(Item::from_name(i.name()), Some(i), "{}", i.name());
        }
        let names: std::collections::HashSet<_> = all.iter().map(|i| i.name()).collect();
        assert_eq!(names.len(), all.len());
        assert!(!Item(9999).is_valid());
    }

    #[test]
    fn icon_layers_fit_the_texture_array() {
        // v1.0 gap track 6b: the oak door (the one plain item among the block
        // items drawn as sprites) shows its new sprite, after the open
        // bundles; its old icon keeps its slot in the array.
        let door = crate::content::block_item_sprites::index(Item::OAK_DOOR).unwrap();
        assert_eq!(Item::OAK_DOOR.icon_layer(), Some(tex::item_layer(block_item_icon_base() + door)));
        let layer = |i: Item| {
            if crate::content::block_item_sprites::index(i).is_some() {
                sprite_index(i).map(tex::item_layer)
            } else {
                i.icon_layer()
            }
        };
        // Maps and v0.16 Track A's items draw their own texture layers.
        // So does v0.16 Track G's End crystal.
        for i in Item::all_items().filter(|i| {
            !i.is_map()
                && !crate::content::chorus::is_item(*i)
                && *i != crate::entity::crystal::END_CRYSTAL
                && *i != Item::COMMAND_BLOCK_MINECART
                && *i != crate::world::jukebox::FLURRY
        }) {
            let index = tex::item_index(layer(i).unwrap()).unwrap();
            assert!((index as u32) < icon_count());

            assert_eq!(sprite_for_layer(index), Some(i.info().sprite));
        }
        // Every atlas slot is covered; visually identical items can share one.
        let layers: std::collections::HashSet<_> = Item::all_items()
            .filter(|i| {
                !i.is_map()
                    && !crate::content::chorus::is_item(*i)
                    && *i != crate::entity::crystal::END_CRYSTAL
                    && *i != Item::COMMAND_BLOCK_MINECART
                    && *i != crate::world::jukebox::FLURRY
            })
            .map(|i| layer(i).unwrap())
            .collect();
        assert_eq!(layers.len() as u32, icon_count());
        assert_eq!(Item::SUSPICIOUS_STEW.icon_layer(), Item::MUSHROOM_STEW.icon_layer());
        // Icons stay addressable by the UI's and models' 16-bit layers.
        assert!(tex::ITEM_BASE as u32 + icon_count() + animated_icons() + 32 <= u16::MAX as u32);
        assert_eq!(Item::from(Block::STONE).icon_layer(), None);
    }

    /// Java's tall plants show their upper half as items, and a soup is a
    /// bowl of it.
    #[test]
    fn tall_plants_show_their_flowers_and_soups_their_bowls() {
        use crate::world::{overworld_blocks::DOUBLE_PLANTS, sniffer_plants::PITCHER_PLANT};
        for lower in DOUBLE_PLANTS.into_iter().chain([PITCHER_PLANT]) {
            let layer = Item::from_block(lower).flat_layer().unwrap();
            // Tall grass and the large fern have a layer in the items' green.
            let art = crate::content::grass_items::source(layer).unwrap_or(layer);
            assert_eq!(art, Block(lower.0 + 1).info().tex[0], "{}", lower.name());
        }
        for stew in [Item::MUSHROOM_STEW, Item::RABBIT_STEW, Item::BEETROOT_SOUP] {
            assert!(matches!(stew.info().sprite, Sprite::Bowl(Some(_))), "{}", stew.name());
        }
    }

    /// v1.1 Track 7 (UX-03c): a drawn bow and a loading crossbow show
    /// Java's pulling sprites at `items/bow.json`'s and
    /// `items/crossbow.json`'s thresholds, worked in `f32` as Java does:
    /// the bow's `use_duration` × 0.05 reaches 0.65 at 13 ticks and 0.9 at
    /// 18; the crossbow's pull reaches 0.58 of a 25-tick charge at 15 and
    /// all of it at 25 (with Quick Charge III's 10 ticks, at 6 and 10).
    #[test]
    fn drawn_bows_and_crossbows_show_javas_pulling_sprites() {
        let stage = |item, used, charge| {
            pulling_layer(item, used, charge).map(|l| tex::item_index(l).unwrap() - track7_icon_base())
        };
        let bow: Vec<_> = [0, 12, 13, 17, 18, 72_000].iter().map(|&t| stage(Item::BOW, t, 25)).collect();
        assert_eq!(bow, [0, 0, 1, 1, 2, 2].map(Some));
        let crossbow: Vec<_> = [0, 14, 15, 24, 25, 40].iter().map(|&t| stage(Item::CROSSBOW, t, 25)).collect();
        assert_eq!(crossbow, [3, 3, 4, 4, 5, 5].map(Some));
        let quick: Vec<_> = [5, 6, 9, 10].iter().map(|&t| stage(Item::CROSSBOW, t, 10)).collect();
        assert_eq!(quick, [3, 4, 4, 5].map(Some));
        assert_eq!(pulling_layer(Item::CHARGED_CROSSBOW, 30, 25), None);
        assert_eq!(pulling_layer(Item::STICK, 30, 25), None);
        let base = track7_icon_base();
        assert_eq!(track7_sprite(base), Some(Sprite::BowPulling(0)));
        assert_eq!(track7_sprite(base + 2), Some(Sprite::BowPulling(2)));
        assert_eq!(track7_sprite(base + 5), Some(Sprite::CrossbowPulling(2)));
        assert_eq!(track7_sprite(tex::item_index(cast_rod_layer()).unwrap()), Some(Sprite::FishingRodCast));
        assert_eq!(track7_sprite(base + TRACK7_ICONS as u16), None);
        assert_eq!(track7_sprite(base - 1), None);
    }

    /// v1.1 Track 7 (PRO-02): `items/tipped_arrow.json` and
    /// `items/lingering_potion.json` tint their first layer by the stack's
    /// potion: each potion's stack shows its own icon in its colour
    /// (`PotionContents.getColor`), and a stack without one Java's default
    /// (water's).
    #[test]
    fn tipped_arrows_and_lingering_potions_take_their_potions_colour() {
        use crate::inventory::Stack;
        use crate::potion::Potion;
        let sprite = |s: Stack| track7_sprite(tex::item_index(stack_flat_layer(&s).unwrap()).unwrap());
        let mut layers = std::collections::HashSet::new();
        for i in 0..Potion::COUNT as u8 {
            let p = Potion(i);
            assert_eq!(sprite(Stack::tipped_arrow(p, 1)), Some(Sprite::TintedArrow(p.colour())), "{p:?}");
            assert_eq!(sprite(Stack::lingering_potion(p)), Some(Sprite::LingeringBottle(p.colour())), "{p:?}");
            layers.insert(stack_flat_layer(&Stack::tipped_arrow(p, 1)));
            layers.insert(stack_flat_layer(&Stack::lingering_potion(p)));
        }
        assert_eq!(layers.len(), 2 * Potion::COUNT);
        let water = Potion::WATER.colour();
        assert_eq!(sprite(Stack::new(Item::TIPPED_ARROW, 1)), Some(Sprite::TintedArrow(water)));
        assert_eq!(sprite(Stack::new(Item::LINGERING_POTION, 1)), Some(Sprite::LingeringBottle(water)));
        // The item alone (a recipe or creative slot without a stack) shows
        // the default tint too.
        assert_eq!(Item::TIPPED_ARROW.info().sprite, Sprite::TintedArrow(water));
        assert_eq!(Item::LINGERING_POTION.info().sprite, Sprite::LingeringBottle(water));
        // The potions' effects give most of them colours of their own.
        let colours: std::collections::HashSet<_> = (0..Potion::COUNT as u8).map(|i| Potion(i).colour()).collect();
        assert!(colours.len() > 20, "{} colours", colours.len());
    }

    #[test]
    fn food_values() {
        assert_eq!(Item::COOKED_PORKCHOP.food(), Some((8, 12.8)));
        assert_eq!(Item::STICK.food(), None);
    }

    #[test]
    fn compass_points_at_spawn_and_clock_reads_noon() {
        let looking = Dial {
            yaw: 0.0,
            x: 0.0,
            z: 0.0,
            spawn_x: 10.0,
            spawn_z: 0.0,
            spawn_dimension: crate::world::terrain::Dimension::Overworld,
            dimension: crate::world::terrain::Dimension::Overworld,
            lodestone: None,
            day_time: 0.25,
            death: None,
            spin: 0.0,
            clock_spin: 0.0,
        };
        assert_eq!(looking.compass_frame(), 0, "yaw 0 looks +X, where the spawn is");
        assert_eq!(Item::COMPASS.dial_layer(looking), Some(tex::item_layer(icon_count() as u16)));
        let right = Dial { spawn_z: -10.0, spawn_x: 0.0, ..looking };
        assert_eq!(right.compass_frame(), 8, "spawn on the right is a quarter turn");
        let lost = Dial { dimension: crate::world::terrain::Dimension::Nether, spin: 0.5, clock_spin: 0.25, ..looking };
        assert_eq!(lost.compass_frame(), 16);
        let moved = Dial { spawn_dimension: lost.dimension, ..lost };
        assert_eq!(moved.compass_frame(), 0);
        assert_eq!(moved.clock_frame(), lost.clock_frame());
        assert_eq!(lost.clock_frame(), 16);
        assert_eq!(looking.clock_frame(), 0, "noon is frame 0");
        let sunrise = Dial { day_time: 0.0, ..looking };
        assert_eq!(sunrise.clock_frame(), 48);
        assert_eq!(Item::from_name("compass"), Some(Item::COMPASS));
        assert_eq!(Item::from_name("clock"), Some(Item::CLOCK));
        assert_eq!(Item::COMPASS.max_stack(), 64);
    }

    #[test]
    fn ownerless_displays_use_frame_zero_even_for_a_bound_compass() {
        use crate::inventory::{Lodestone, Stack};
        let mut bound = Stack::new(Item::COMPASS, 1);
        bound.lodestone = Some(Lodestone { target: Some((glam::IVec3::new(0, 0, 8), Default::default())) });
        let base = icon_count() as u16;
        let compass = Some(tex::item_layer(base));
        assert_ne!(own_dial_layer(&bound, Dial::default()), compass);
        assert_eq!(own_dial_layer(&bound, None), compass);
        let clock = Stack::new(Item::CLOCK, 1);
        assert_eq!(own_dial_layer(&clock, None), Some(tex::item_layer(base + COMPASS_FRAMES)));
        let recovery = Stack::new(Item::RECOVERY_COMPASS, 1);
        assert_eq!(own_dial_layer(&recovery, None), Some(tex::item_layer(base + COMPASS_FRAMES + CLOCK_FRAMES)));
    }

    #[test]
    fn wobbler_eases_toward_each_new_random_target_once_per_tick() {
        // Client `Wobbler.update`: velocity = (velocity + shortest_delta * 0.1) * 0.8 per tick.
        let mut w = Wobbler::default();
        let a = w.update(1, 0.25);
        assert!((a - 0.02).abs() < 1e-12, "first step {a}");
        assert_eq!(w.update(1, 0.9), a, "the same tick does not step again");
        let mut still = Wobbler::default();
        assert_eq!(still.update(1, 0.0), 0.0);
        // The shortest way round: from 0.95 toward 0.05 moves forward across the wrap.
        let mut wrap = Wobbler { rotation: 0.95, ..Wobbler::default() };
        assert!(wrap.update(1, 0.05) > 0.95);
        let mut spread = std::collections::BTreeSet::new();
        let mut lost = Wobbler::default();
        for tick in 0..400 {
            let r = lost.update(tick, visual_random());
            assert!((0.0..1.0).contains(&r));
            spread.insert((r * 8.0) as u8);
        }
        assert!(spread.len() >= 3, "a lost needle moves around the dial: {spread:?}");
    }
}
