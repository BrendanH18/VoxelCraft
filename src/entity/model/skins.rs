//! v1.2 Track 10 (owner decision 11): the textured mob renderer. Java
//! paints a mob's details on its boxes as texture: each `ModelPart.Cube`
//! takes its faces from a net laid out from `CubeListBuilder.texOffs` and
//! the `addBox` size (`ModelPart.Cube`'s polygons, the net's
//! `u, u + d, u + d + w, ...` columns and `v, v + d, v + d + h` rows), in a
//! texture whose size is the `LayerDefinition`'s. This module holds that
//! net ([`skin_uv`], mirrored as `CubeListBuilder.mirror()` mirrors it), a
//! mob texture atlas of this game's own art ([`Tex`], packed by [`pack`]
//! at compile time into one [`ATLAS_W`] × [`ATLAS_H`] texture) and the
//! instance the GPU expands a textured box from ([`SkinnedBox`]).
//!
//! A model opts in box by box: a [`Cuboid`] given a [`TexBox`] (with
//! `rig::jtex`) and a [`Part`] given a [`Skin`] draw from the atlas, up to
//! four textures layered in one box (Java's `VillagerProfessionLayer`
//! draws the same model again with each layer's texture; here the
//! fragment shader takes the last layer's opaque texel). Every other box,
//! and every part without a skin, draws in its colour on the box path as
//! before, so kinds move over one at a time. All of a frame's textured
//! boxes are one instanced draw from the one atlas.
//!
//! The textures are this game's own, drawn procedurally to Java's layouts
//! (`skin_art` and `villager_outfit::paint`); no Mojang texture is used.

use glam::{Quat, Vec3};

use super::{BoxFrame, Cuboid, EntityMesh, EntityVertex, Rgb};

pub(super) mod blended;
mod coat;
pub mod golems_illagers;
pub mod land_air;
mod monsters;
pub use coat::{Layer, coat, layer};
pub use golems_illagers::*;
pub use monsters::*;
// v1.14 Track 13: the water mobs', boats' and cushions' run.
pub mod water;
// The projectiles' run, after it.
pub mod projectiles;
pub use water::{
    AXOLOTL, AXOLOTL_BABY, BOAT, CHEST_BOAT, COD, CUSHION, DOLPHIN, DOLPHIN_BABY, FROG, GLOW_SQUID, GLOW_SQUID_BABY,
    PUFFERFISH, SALMON, SQUID, SQUID_BABY, TADPOLE, TROPICAL_A, TROPICAL_A_PATTERN, TROPICAL_B, TROPICAL_B_PATTERN,
    TURTLE, TURTLE_BABY,
};
// v1.14 Track 19: arrows, the trident, the hook, the orbs and the rest.
pub mod flying;
// v1.14 Track 19: what rolls, hangs and stands.
pub mod standing;
pub use standing::{
    ARMOR_STAND, CREEPER_ARMOR, ENCHANTING_TABLE_BOOK, END_CRYSTAL, END_CRYSTAL_BEAM, GLOW_ITEM_FRAME, GUARDIAN_BEAM,
    ITEM_FRAME, LEAD_KNOT, MINECART, PAINTING, PAINTING_BACK,
};

/// The mob atlas's size in texels: 14 MiB on the GPU and as much for
/// [`atlas`]'s copy. v1.14: twice as wide (it was 1024 × 2048), because
/// the last mobs' and the boats' textures need more than 2048 rows of 1024,
/// and 2048 is the largest texture some supported GPUs have
/// (`render::support`).
pub const ATLAS_W: usize = 2048;
pub const ATLAS_H: usize = 1792;

/// The entity shader's material number for a textured box's vertex
/// (the flat path's triangles; instances set it in `vs_skinned`).
pub const SKIN_MATERIAL: u8 = 11;

/// Java's texture net for one box: `texOffs(u, v)`, the `addBox` size
/// (the net is never grown by a `CubeDeformation`) and `mirror`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TexBox {
    pub uv: [i16; 2],
    pub size: [f32; 3],
    pub mirror: bool,
    /// v1.14 Track 13: the texture's width, for a net that runs past its
    /// left or right edge and comes back in on the other side (Java's
    /// entity textures repeat); 0 for the rest.
    pub wrap: u8,
}

// ------------------------------------------------------------ textures

/// One texture in the atlas, by index. Villager and zombie villager types
/// are in `villager_outfit::Type::ALL`'s order, professions in
/// `Profession::ALL`'s order without `None` (nitwit first), levels 1 to 5,
/// rabbits by `Rabbit.Variant` id (brown, white, black, white splotched,
/// gold, salt).
pub type Tex = u16;

pub const VILLAGER: Tex = 0;
pub const ZOMBIE_VILLAGER: Tex = 1;
pub const VILLAGER_TYPE: Tex = 2;
pub const ZOMBIE_VILLAGER_TYPE: Tex = VILLAGER_TYPE + 7;
pub const VILLAGER_PROFESSION: Tex = ZOMBIE_VILLAGER_TYPE + 7;
pub const ZOMBIE_VILLAGER_PROFESSION: Tex = VILLAGER_PROFESSION + 14;
pub const VILLAGER_LEVEL: Tex = ZOMBIE_VILLAGER_PROFESSION + 14;
pub const ZOMBIE_VILLAGER_LEVEL: Tex = VILLAGER_LEVEL + 5;
pub const RABBIT: Tex = ZOMBIE_VILLAGER_LEVEL + 5;
pub const RABBIT_TOAST: Tex = RABBIT + 6;
pub const RABBIT_EVIL: Tex = RABBIT_TOAST + 1;
pub const NAUTILUS: Tex = RABBIT_EVIL + 1;
pub const ZOMBIE_NAUTILUS: Tex = NAUTILUS + 1;
pub const ZOMBIE_NAUTILUS_CORAL: Tex = ZOMBIE_NAUTILUS + 1;
// v1.3 Track 1: textured mobs round 2 (wandering trader, villager & zombie
// villager babies, baby rabbits, baby nautilus).
pub const WANDERING_TRADER: Tex = ZOMBIE_NAUTILUS_CORAL + 1;
pub const VILLAGER_BABY: Tex = WANDERING_TRADER + 1;
pub const ZOMBIE_VILLAGER_BABY: Tex = VILLAGER_BABY + 1;
pub const VILLAGER_BABY_TYPE: Tex = ZOMBIE_VILLAGER_BABY + 1;
pub const ZOMBIE_VILLAGER_BABY_TYPE: Tex = VILLAGER_BABY_TYPE + 7;
pub const NAUTILUS_BABY: Tex = ZOMBIE_VILLAGER_BABY_TYPE + 7;
pub const RABBIT_BABY: Tex = NAUTILUS_BABY + 1;
pub const RABBIT_TOAST_BABY: Tex = RABBIT_BABY + 6;
pub const RABBIT_EVIL_BABY: Tex = RABBIT_TOAST_BABY + 1;
// v1.5 Track 1: the wolf coats, each `WolfVariant` (by index) wild, tame
// and angry, then the collar; the pups' (`baby_assets`) the same way.
pub const WOLF: Tex = RABBIT_EVIL_BABY + 1;
pub const WOLF_COLLAR: Tex = WOLF + 27;
pub const WOLF_BABY: Tex = WOLF_COLLAR + 1;
pub const WOLF_COLLAR_BABY: Tex = WOLF_BABY + 27;
// v1.10 Track 4: textured mobs, round 3. The camel's, the camel husk's
// and their saddles' (128 × 128), the nautilus saddle's and the five
// `nautilus_body` armors' in `equipment::NAUTILUS_MATERIALS`' order
// (copper, iron, gold, diamond, netherite; 128 × 128), the camel calf's
// (64 × 64); the pig's by `FarmVariant` (temperate, warm, cold) and the
// pig saddle (64 × 64); the creeper's, and the spider's, cave spider's and
// spider eyes' (64 × 32); the piglet's by variant (32 × 32).
pub const CAMEL: Tex = WOLF_COLLAR_BABY + 1;
pub const CAMEL_HUSK: Tex = CAMEL + 1;
pub const CAMEL_SADDLE: Tex = CAMEL_HUSK + 1;
pub const CAMEL_HUSK_SADDLE: Tex = CAMEL_SADDLE + 1;
pub const NAUTILUS_SADDLE: Tex = CAMEL_HUSK_SADDLE + 1;
pub const NAUTILUS_ARMOR: Tex = NAUTILUS_SADDLE + 1;
pub const CAMEL_BABY: Tex = NAUTILUS_ARMOR + 5;
pub const PIG: Tex = CAMEL_BABY + 1;
pub const PIG_SADDLE: Tex = PIG + 3;
pub const CREEPER: Tex = PIG_SADDLE + 1;
pub const SPIDER: Tex = CREEPER + 1;
pub const CAVE_SPIDER: Tex = SPIDER + 1;
pub const SPIDER_EYES: Tex = CAVE_SPIDER + 1;
pub const PIG_BABY: Tex = SPIDER_EYES + 1;
// Presentation-only atlas indices. Keep earlier paths stable for packs.
// Cow and chicken coats use the pig's temperate, warm, cold order.
pub const COW: Tex = PIG_BABY + 3;
pub const CALF: Tex = COW + 3;
pub const FUNGAL: Tex = CALF + 3;
pub const FUNGAL_CALF: Tex = FUNGAL + 2;
pub const CHICKEN: Tex = FUNGAL_CALF + 2;
pub const CHICK: Tex = CHICKEN + 3;
pub const SHEEP: Tex = CHICK + 3;
pub const LAMB: Tex = SHEEP + 1;
pub const UNDERCOAT: Tex = LAMB + 1;
pub const WOOL: Tex = UNDERCOAT + 1;
pub const LAMB_WOOL: Tex = WOOL + 1;
// Textured humanoids. The 32-high skeletal nets precede the 64-high
// double-layer and zombie nets.
pub const SKELETON: Tex = LAMB_WOOL + 1;
pub const WITHER_SKELETON: Tex = SKELETON + 1;
pub const STRAY: Tex = WITHER_SKELETON + 1;
pub const STRAY_OVERLAY: Tex = STRAY + 1;
pub const BOGGED: Tex = STRAY_OVERLAY + 1;
pub const BOGGED_OVERLAY: Tex = BOGGED + 1;
pub const PARCHED: Tex = BOGGED_OVERLAY + 1;
pub const ZOMBIE: Tex = PARCHED + 1;
pub const ZOMBIE_BABY: Tex = ZOMBIE + 1;
pub const HUSK: Tex = ZOMBIE_BABY + 1;
pub const HUSK_BABY: Tex = HUSK + 1;
pub const DROWNED: Tex = HUSK_BABY + 1;
pub const DROWNED_BABY: Tex = DROWNED + 1;
pub const DROWNED_OUTER_LAYER: Tex = DROWNED_BABY + 1;
pub const DROWNED_OUTER_LAYER_BABY: Tex = DROWNED_OUTER_LAYER + 1;
pub const FROSTBITE: Tex = DROWNED_OUTER_LAYER_BABY + 1;
pub const FROSTBITE_BABY: Tex = FROSTBITE + 1;
pub const FROSTBITE_OUTER_LAYER: Tex = FROSTBITE_BABY + 1;
// v1.12 Track 4: textured horses and llamas. The horse coats and their
// foals' in `Horse.Variant` order (white, creamy, chestnut, brown, black,
// gray, dark brown; `mounts::State::variant`), the four markings and the
// foals' (white, white field, white dots, black dots), the donkey's,
// mule's, skeleton horse's and zombie horse's coats with their foals', the
// five saddles (horse, donkey, mule, skeleton horse, zombie horse), and
// `horse_body` armor (leather, its overlay, then copper, iron, gold,
// diamond and netherite, `equipment::NAUTILUS_MATERIALS`' order), all
// 64 × 64; the llama coats in `Llama.Variant` order (creamy, white,
// brown, gray), the 16 carpets in `DyeColor` order and the trader
// llama's decor (128 × 64); the crias' coats and the trader cria's decor
// (64 × 64).
pub const HORSE: Tex = FROSTBITE_OUTER_LAYER + 1;
pub const HORSE_BABY: Tex = HORSE + 7;
pub const HORSE_MARKINGS: Tex = HORSE_BABY + 7;
pub const HORSE_MARKINGS_BABY: Tex = HORSE_MARKINGS + 4;
pub const DONKEY: Tex = HORSE_MARKINGS_BABY + 4;
pub const DONKEY_BABY: Tex = DONKEY + 1;
pub const MULE: Tex = DONKEY_BABY + 1;
pub const MULE_BABY: Tex = MULE + 1;
pub const SKELETON_HORSE: Tex = MULE_BABY + 1;
pub const SKELETON_HORSE_BABY: Tex = SKELETON_HORSE + 1;
pub const ZOMBIE_HORSE: Tex = SKELETON_HORSE_BABY + 1;
pub const ZOMBIE_HORSE_BABY: Tex = ZOMBIE_HORSE + 1;
pub const EQUINE_SADDLE: Tex = ZOMBIE_HORSE_BABY + 1;
pub const HORSE_ARMOR: Tex = EQUINE_SADDLE + 5;
/// `horse_body/leather`, the layer the stack's dye tints.
pub const HORSE_LEATHER_ARMOR: Tex = HORSE_ARMOR;
pub const LLAMA: Tex = HORSE_ARMOR + 7;
pub const LLAMA_CARPET: Tex = LLAMA + 4;
pub const TRADER_LLAMA: Tex = LLAMA_CARPET + 16;
pub const LLAMA_BABY: Tex = TRADER_LLAMA + 1;
pub const TRADER_LLAMA_BABY: Tex = LLAMA_BABY + 4;
// v1.12 Track 3: the End's and the Nether's mobs ([`nether_end_size`],
// [`nether_end_path`]).
pub const ENDERMAN: Tex = TRADER_LLAMA_BABY + 1;
pub const ENDERMAN_EYES: Tex = ENDERMAN + 1;
pub const ENDERMITE: Tex = ENDERMAN_EYES + 1;
pub const BLAZE: Tex = ENDERMITE + 1;
pub const GHAST: Tex = BLAZE + 1;
pub const GHAST_SHOOTING: Tex = GHAST + 1;
pub const MAGMA_CUBE: Tex = GHAST_SHOOTING + 1;
pub const PIGLIN: Tex = MAGMA_CUBE + 1;
pub const PIGLIN_BABY: Tex = PIGLIN + 1;
pub const PIGLIN_BRUTE: Tex = PIGLIN_BABY + 1;
pub const ZOMBIFIED_PIGLIN: Tex = PIGLIN_BRUTE + 1;
pub const ZOMBIFIED_PIGLIN_BABY: Tex = ZOMBIFIED_PIGLIN + 1;
pub const HOGLIN: Tex = ZOMBIFIED_PIGLIN_BABY + 1;
pub const ZOGLIN: Tex = HOGLIN + 1;
pub const HOGLIN_BABY: Tex = ZOGLIN + 1;
pub const ZOGLIN_BABY: Tex = HOGLIN_BABY + 1;
pub const STRIDER: Tex = ZOGLIN_BABY + 1;
pub const STRIDER_COLD: Tex = STRIDER + 1;
pub const STRIDER_SADDLE: Tex = STRIDER_COLD + 1;
pub const STRIDER_BABY: Tex = STRIDER_SADDLE + 1;
pub const STRIDER_COLD_BABY: Tex = STRIDER_BABY + 1;
/// v1.14 Track 12: the first of the land and air mobs' textures
/// ([`land_air`]), after Track 10's run ([`golems_illagers`]) and Track 11's
/// ([`monsters`]).
pub const LAND_AIR: Tex = MONSTERS_LAST + 1;
/// How many textures the atlas holds.
pub const COUNT: usize = standing::LAST as usize + 1;

/// Each texture's size: its `LayerDefinition`'s (`VillagerModel`,
/// `ZombieVillagerModel`, `BabyVillagerModel`, `BabyZombieVillagerModel`,
/// `AdultRabbitModel` and `NautilusModel.createBabyBodyLayer` are 64 × 64,
/// `NautilusModel` and `ZombieNautilusCoralModel` 128 × 128,
/// `BabyRabbitModel` 32 × 32; v1.5 Track 1: `AdultWolfModel` 64 × 32 and
/// `BabyWolfModel` 32 × 32).
pub const fn size(t: Tex) -> [usize; 2] {
    if golems_illagers::contains(t) {
        golems_illagers::size(t)
    } else if is_monster(t) {
        // v1.14 Track 11.
        monsters::size(t)
    } else if land_air::contains(t) {
        land_air::size(t)
    } else if water::has(t) {
        water::size_of(t)
    } else if projectiles::has(t) {
        projectiles::size_of(t)
    } else if flying::has(t) {
        flying::size_of(t)
    } else if standing::has(t) {
        standing::size_of(t)
    } else if t >= ENDERMAN && t <= STRIDER_COLD_BABY {
        nether_end_size(t)
    } else if t >= LLAMA && t < LLAMA_BABY {
        // v1.12 Track 4: `LlamaModel` and its decor layer.
        [128, 64]
    } else if t >= NAUTILUS && t <= ZOMBIE_NAUTILUS_CORAL {
        [128, 128]
    } else if t >= WOLF && t <= WOLF_COLLAR {
        [64, 32]
    } else if t >= RABBIT_BABY && t <= WOLF_COLLAR_BABY {
        [32, 32]
    } else if t >= CAMEL && t < CAMEL_BABY {
        // v1.10 Track 4: `AdultCamelModel`, `CamelSaddleModel`,
        // `NautilusSaddleModel` and `NautilusArmorModel`.
        [128, 128]
    } else if t >= CREEPER && t < PIG_BABY {
        // `CreeperModel` and `SpiderModel`.
        [64, 32]
    } else if t >= PIG_BABY && t < COW {
        // `BabyPigModel`.
        [32, 32]
    } else if t >= CHICK && t < SHEEP {
        [16, 16]
    } else if t >= CHICKEN && t < PARCHED {
        [64, 32]
    } else {
        [64, 64]
    }
}

/// v1.12 Track 3: the sizes of `EndermanModel`, `EndermiteModel`,
/// `BlazeModel` and `GhastModel` (64 × 32; Java's ghast sheets are drawn at
/// twice that, 128 × 64, and a pack's are scaled to fit), `MagmaCubeModel`,
/// the piglins' adult and baby models and `BabyHoglinModel` (64 × 64),
/// `HoglinModel` (128 × 64), `AdultStriderModel` and its saddle (64 × 128)
/// and `BabyStriderModel` (32 × 32).
const fn nether_end_size(t: Tex) -> [usize; 2] {
    if t <= GHAST_SHOOTING {
        [64, 32]
    } else if t >= HOGLIN && t <= ZOGLIN {
        [128, 64]
    } else if t >= STRIDER && t <= STRIDER_SADDLE {
        [64, 128]
    } else if t >= STRIDER_BABY && t <= STRIDER_COLD_BABY {
        [32, 32]
    } else {
        [64, 64]
    }
}

/// Java's resource path of the texture each index stands for (this game's
/// art in its place), for the record and the tests.
pub fn java_path(t: Tex) -> String {
    use crate::entity::villager::Profession;
    const TYPES: [&str; 7] = ["desert", "jungle", "plains", "savanna", "snow", "swamp", "taiga"];
    const LEVELS: [&str; 5] = ["stone", "iron", "gold", "emerald", "diamond"];
    const RABBITS: [&str; 6] = ["brown", "white", "black", "white_splotched", "gold", "salt"];
    let job = |i: Tex| format!("{:?}", Profession::ALL[usize::from(i) + 1]).to_lowercase();
    match t {
        t if water::has(t) => water::path_of(t),
        t if projectiles::has(t) => projectiles::path_of(t),
        t if flying::has(t) => flying::path_of(t),
        t if standing::has(t) => standing::path_of(t),
        VILLAGER => "villager/villager".into(),
        ZOMBIE_VILLAGER => "zombie_villager/zombie_villager".into(),
        t if t < ZOMBIE_VILLAGER_TYPE => format!("villager/type/{}", TYPES[usize::from(t - VILLAGER_TYPE)]),
        t if t < VILLAGER_PROFESSION => {
            format!("zombie_villager/type/{}", TYPES[usize::from(t - ZOMBIE_VILLAGER_TYPE)])
        }
        t if t < ZOMBIE_VILLAGER_PROFESSION => format!("villager/profession/{}", job(t - VILLAGER_PROFESSION)),
        t if t < VILLAGER_LEVEL => format!("zombie_villager/profession/{}", job(t - ZOMBIE_VILLAGER_PROFESSION)),
        t if t < ZOMBIE_VILLAGER_LEVEL => {
            format!("villager/profession_level/{}", LEVELS[usize::from(t - VILLAGER_LEVEL)])
        }
        t if t < RABBIT => {
            format!("zombie_villager/profession_level/{}", LEVELS[usize::from(t - ZOMBIE_VILLAGER_LEVEL)])
        }
        t if t < RABBIT_TOAST => format!("rabbit/rabbit_{}", RABBITS[usize::from(t - RABBIT)]),
        RABBIT_TOAST => "rabbit/rabbit_toast".into(),
        RABBIT_EVIL => "rabbit/rabbit_caerbannog".into(),
        NAUTILUS => "nautilus/nautilus".into(),
        ZOMBIE_NAUTILUS => "nautilus/zombie_nautilus".into(),
        ZOMBIE_NAUTILUS_CORAL => "nautilus/zombie_nautilus_coral".into(),
        WANDERING_TRADER => "wandering_trader/wandering_trader".into(),
        VILLAGER_BABY => "villager/villager_baby".into(),
        ZOMBIE_VILLAGER_BABY => "zombie_villager/zombie_villager_baby".into(),
        t if t < ZOMBIE_VILLAGER_BABY_TYPE => {
            format!("villager/baby/{}", TYPES[usize::from(t - VILLAGER_BABY_TYPE)])
        }
        t if t < NAUTILUS_BABY => {
            format!("zombie_villager/baby/{}", TYPES[usize::from(t - ZOMBIE_VILLAGER_BABY_TYPE)])
        }
        NAUTILUS_BABY => "nautilus/nautilus_baby".into(),
        t if t < RABBIT_TOAST_BABY => format!("rabbit/rabbit_{}_baby", RABBITS[usize::from(t - RABBIT_BABY)]),
        RABBIT_TOAST_BABY => "rabbit/rabbit_toast_baby".into(),
        RABBIT_EVIL_BABY => "rabbit/rabbit_caerbannog_baby".into(),
        WOLF_COLLAR => "wolf/wolf_collar".into(),
        WOLF_COLLAR_BABY => "wolf/wolf_collar_baby".into(),
        t if golems_illagers::contains(t) => golem_illager_path(t),
        t if is_monster(t) => monster_path(t),
        t if land_air::contains(t) => land_air::java_path(t),
        t if (ENDERMAN..=STRIDER_COLD_BABY).contains(&t) => nether_end_path(t),
        t if t >= CAMEL => round3_path(t),
        _ => {
            let (first, baby) = if t >= WOLF_BABY { (WOLF_BABY, "_baby") } else { (WOLF, "") };
            let i = t - first;
            let variant = crate::content::wolf_variant::WolfVariant::from_index((i / 3) as u8);
            format!("wolf/{}{}{baby}", variant.texture_stem(), ["", "_tame", "_angry"][usize::from(i % 3)])
        }
    }
}

/// v1.14 Track 19: where a resource pack keeps texture `t`, under
/// `textures/`.
pub fn pack_path(t: Tex) -> String {
    if standing::outside_entity(t) { java_path(t) } else { format!("entity/{}", java_path(t)) }
}

/// v1.10 Track 4: the Java paths of the round 3 textures (from [`CAMEL`]).
fn round3_path(t: Tex) -> String {
    const VARIANTS: [&str; 3] = ["temperate", "warm", "cold"];
    const ARMORS: [&str; 5] = ["copper", "iron", "gold", "diamond", "netherite"];
    let variant = |first: Tex| VARIANTS[usize::from(t - first)];
    match t {
        CAMEL => "camel/camel".into(),
        CAMEL_HUSK => "camel/camel_husk".into(),
        CAMEL_SADDLE => "equipment/camel_saddle/saddle".into(),
        CAMEL_HUSK_SADDLE => "equipment/camel_husk_saddle/saddle".into(),
        NAUTILUS_SADDLE => "equipment/nautilus_saddle/saddle".into(),
        t if t < CAMEL_BABY => format!("equipment/nautilus_body/{}", ARMORS[usize::from(t - NAUTILUS_ARMOR)]),
        CAMEL_BABY => "camel/camel_baby".into(),
        t if t < PIG_SADDLE => format!("pig/pig_{}", variant(PIG)),
        PIG_SADDLE => "equipment/pig_saddle/saddle".into(),
        CREEPER => "creeper/creeper".into(),
        SPIDER => "spider/spider".into(),
        CAVE_SPIDER => "spider/cave_spider".into(),
        SPIDER_EYES => "spider/spider_eyes".into(),
        t if t < COW => format!("pig/pig_{}_baby", variant(PIG_BABY)),
        t if t < CALF => format!("cow/cow_{}", variant(COW)),
        t if t < FUNGAL => format!("cow/cow_{}_baby", variant(CALF)),
        t if t < CHICKEN => {
            let coat = if (t - FUNGAL).is_multiple_of(2) { "red" } else { "brown" };
            let baby = if t >= FUNGAL_CALF { "_baby" } else { "" };
            format!("cow/mooshroom_{coat}{baby}")
        }
        t if t < CHICK => format!("chicken/chicken_{}", variant(CHICKEN)),
        t if t < SHEEP => format!("chicken/chicken_{}_baby", variant(CHICK)),
        SHEEP => "sheep/sheep".into(),
        LAMB => "sheep/sheep_baby".into(),
        UNDERCOAT => "sheep/sheep_wool_undercoat".into(),
        WOOL => "sheep/sheep_wool".into(),
        LAMB_WOOL => "sheep/sheep_wool_baby".into(),
        SKELETON => "skeleton/skeleton".into(),
        WITHER_SKELETON => "skeleton/wither_skeleton".into(),
        STRAY => "skeleton/stray".into(),
        STRAY_OVERLAY => "skeleton/stray_overlay".into(),
        BOGGED => "skeleton/bogged".into(),
        BOGGED_OVERLAY => "skeleton/bogged_overlay".into(),
        PARCHED => "skeleton/parched".into(),
        ZOMBIE => "zombie/zombie".into(),
        ZOMBIE_BABY => "zombie/zombie_baby".into(),
        HUSK => "zombie/husk".into(),
        HUSK_BABY => "zombie/husk_baby".into(),
        DROWNED => "zombie/drowned".into(),
        DROWNED_BABY => "zombie/drowned_baby".into(),
        DROWNED_OUTER_LAYER => "zombie/drowned_outer_layer".into(),
        DROWNED_OUTER_LAYER_BABY => "zombie/drowned_outer_layer_baby".into(),
        FROSTBITE => "zombie/frostbite".into(),
        FROSTBITE_BABY => "zombie/frostbite_baby".into(),
        FROSTBITE_OUTER_LAYER => "zombie/frostbite_outer_layer".into(),
        t if (HORSE..=TRADER_LLAMA_BABY).contains(&t) => equine_path(t),
        _ => unreachable!("unknown texture {t}"),
    }
}

/// Java's dye colour names, in `DyeColor` order.
pub const DYE_NAMES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// v1.12 Track 4: the Java paths of the horses' and llamas' textures
/// (from [`HORSE`]): `HorseRenderer`'s, `HorseMarkingLayer`'s,
/// `DonkeyRenderer`'s, `UndeadHorseRenderer`'s and `LlamaRenderer`'s, and
/// the `horse_body`, `*_saddle` and `llama_body` equipment layers'.
fn equine_path(t: Tex) -> String {
    const COATS: [&str; 7] = ["white", "creamy", "chestnut", "brown", "black", "gray", "darkbrown"];
    const MARKINGS: [&str; 4] = ["white", "whitefield", "whitedots", "blackdots"];
    const SADDLES: [&str; 5] = ["horse", "donkey", "mule", "skeleton_horse", "zombie_horse"];
    const ARMORS: [&str; 7] = ["leather", "leather_overlay", "copper", "iron", "gold", "diamond", "netherite"];
    const LLAMAS: [&str; 4] = ["creamy", "white", "brown", "gray"];
    let i = |first: Tex| usize::from(t - first);
    match t {
        t if t < HORSE_BABY => format!("horse/horse_{}", COATS[i(HORSE)]),
        t if t < HORSE_MARKINGS => format!("horse/horse_{}_baby", COATS[i(HORSE_BABY)]),
        t if t < HORSE_MARKINGS_BABY => format!("horse/horse_markings_{}", MARKINGS[i(HORSE_MARKINGS)]),
        t if t < DONKEY => format!("horse/horse_markings_{}_baby", MARKINGS[i(HORSE_MARKINGS_BABY)]),
        DONKEY => "horse/donkey".into(),
        DONKEY_BABY => "horse/donkey_baby".into(),
        MULE => "horse/mule".into(),
        MULE_BABY => "horse/mule_baby".into(),
        SKELETON_HORSE => "horse/horse_skeleton".into(),
        SKELETON_HORSE_BABY => "horse/horse_skeleton_baby".into(),
        ZOMBIE_HORSE => "horse/horse_zombie".into(),
        ZOMBIE_HORSE_BABY => "horse/horse_zombie_baby".into(),
        t if t < HORSE_ARMOR => format!("equipment/{}_saddle/saddle", SADDLES[i(EQUINE_SADDLE)]),
        t if t < LLAMA => format!("equipment/horse_body/{}", ARMORS[i(HORSE_ARMOR)]),
        t if t < LLAMA_CARPET => format!("llama/llama_{}", LLAMAS[i(LLAMA)]),
        t if t < TRADER_LLAMA => format!("equipment/llama_body/{}", DYE_NAMES[i(LLAMA_CARPET)]),
        TRADER_LLAMA => "equipment/llama_body/trader_llama".into(),
        t if t < TRADER_LLAMA_BABY => format!("llama/llama_{}_baby", LLAMAS[i(LLAMA_BABY)]),
        _ => "equipment/llama_body/trader_llama_baby".into(),
    }
}

/// Which of a box's layers its colour tints (bit i for layer i): only
/// `horse_body/leather` under its overlay on dyed horse armor, and only
/// the wool over a sheep's or lamb's base (its face and legs keep their
/// paint); every layer otherwise (white for none).
fn tint_layers(skin: Skin) -> u8 {
    let leather = skin.0.iter().enumerate().filter(|(_, t)| **t == HORSE_LEATHER_ARMOR).fold(0, |m, (i, _)| m | 1 << i);
    if leather != 0 {
        leather
    } else if let Some(dyed) = land_air::tint_layers(skin) {
        dyed
    } else if matches!(skin.0[0], SHEEP | LAMB) {
        0b0010
    } else {
        0b1111
    }
}

/// v1.12 Track 3: the Java paths of the End's and the Nether's mobs (from
/// [`ENDERMAN`]).
fn nether_end_path(t: Tex) -> String {
    match t {
        ENDERMAN => "enderman/enderman",
        ENDERMAN_EYES => "enderman/enderman_eyes",
        ENDERMITE => "endermite/endermite",
        BLAZE => "blaze/blaze",
        GHAST => "ghast/ghast",
        GHAST_SHOOTING => "ghast/ghast_shooting",
        MAGMA_CUBE => "slime/magmacube",
        PIGLIN => "piglin/piglin",
        PIGLIN_BABY => "piglin/piglin_baby",
        PIGLIN_BRUTE => "piglin/piglin_brute",
        ZOMBIFIED_PIGLIN => "piglin/zombified_piglin",
        ZOMBIFIED_PIGLIN_BABY => "piglin/zombified_piglin_baby",
        HOGLIN => "hoglin/hoglin",
        ZOGLIN => "hoglin/zoglin",
        HOGLIN_BABY => "hoglin/hoglin_baby",
        ZOGLIN_BABY => "hoglin/zoglin_baby",
        STRIDER => "strider/strider",
        STRIDER_COLD => "strider/strider_cold",
        STRIDER_SADDLE => "equipment/strider_saddle/saddle",
        STRIDER_BABY => "strider/strider_baby",
        STRIDER_COLD_BABY => "strider/strider_cold_baby",
        _ => unreachable!("unknown texture {t}"),
    }
    .into()
}

/// Shelf packing, tallest first (256, 192, 128, 64, 48, 32, 16, then 8): left to right,
/// a new shelf when a row is full. Computed at compile time.
pub const fn pack() -> [[u16; 2]; COUNT] {
    let mut out = [[0u16; 2]; COUNT];
    let mut x = 0;
    let mut y = 0;
    let mut shelf = 0;
    let heights = [256usize, 192, 128, 64, 48, 32, 16, 8];
    let mut pass = 0;
    while pass < heights.len() {
        let height = heights[pass];
        let mut i = 0;
        while i < COUNT {
            let [w, h] = size(i as Tex);
            if h == height {
                if x + w > ATLAS_W {
                    x = 0;
                    y += shelf;
                    shelf = 0;
                }
                out[i] = [x as u16, y as u16];
                x += w;
                if h > shelf {
                    shelf = h;
                }
            }
            i += 1;
        }
        pass += 1;
    }
    assert!(y + shelf <= ATLAS_H, "the mob atlas is full");
    out
}

/// Where each texture sits in the atlas (its top left texel).
pub const ORIGINS: [[u16; 2]; COUNT] = pack();

/// A texture's origin packed as the shader reads it: `x | y << 16`.
const fn packed(t: Tex) -> u32 {
    let [x, y] = ORIGINS[t as usize];
    x as u32 | (y as u32) << 16
}

/// No texture in a [`Skin`] layer.
const NO_LAYER: u16 = u16::MAX;
/// A layer the shader skips.
pub const NO_ORIGIN: u32 = u32::MAX;

/// The textures a part's textured boxes draw with, bottom first: one, or
/// up to four layered (a villager's base, type, profession and level).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Skin(pub [u16; 4]);

impl Skin {
    pub const NONE: Skin = Skin([NO_LAYER; 4]);

    pub const fn one(t: Tex) -> Skin {
        Skin([t, NO_LAYER, NO_LAYER, NO_LAYER])
    }

    /// The layers, bottom first (at most four; `None`s are skipped).
    pub fn layers(layers: &[Option<Tex>]) -> Skin {
        let mut out = Skin::NONE;
        for (slot, t) in out.0.iter_mut().zip(layers.iter().flatten()) {
            *slot = *t;
        }
        out
    }

    pub fn is_none(self) -> bool {
        self.0[0] == NO_LAYER
    }

    /// The textures it names, bottom first.
    pub fn textures(self) -> impl Iterator<Item = Tex> {
        self.0.into_iter().filter(|&t| t != NO_LAYER)
    }

    /// Each layer's atlas origin as the shader reads it.
    pub(super) fn origins(self) -> [u32; 4] {
        self.0.map(|t| if t == NO_LAYER { NO_ORIGIN } else { packed(t) })
    }

    /// v1.14: this skin on a custom mob. Its own texture is its whole coat,
    /// so the markings over the base's go and what lies over them moves
    /// down: the shader stops at the first empty layer, and takes a box
    /// whose first one is empty for a vertex of the flat path.
    fn on_custom(self, mob: Option<&crate::mods::mobs::Definition>) -> Skin {
        let Some(mob) = mob else { return self };
        let gone = |t: Tex| crate::mods::mobs::textures::origin(mob, t) == Some(NO_ORIGIN);
        let mut out = Skin::NONE;
        for (slot, t) in out.0.iter_mut().zip(self.textures().filter(|&t| !gone(t))) {
            *slot = t;
        }
        out
    }

    /// v1.13 Track 3: [`Self::origins`] of a custom mob, whose own texture
    /// takes the place of its base's coat.
    fn origins_of(self, mob: Option<&crate::mods::mobs::Definition>) -> [u32; 4] {
        let Some(mob) = mob else { return self.origins() };
        self.0.map(|t| match t {
            NO_LAYER => NO_ORIGIN,
            t => crate::mods::mobs::textures::origin(mob, t).unwrap_or(packed(t)),
        })
    }
}

// ------------------------------------------------------------ the UV net

/// The Java `Direction` a face of a box in this game's axes shows
/// (`rig::jbox` keeps x and turns y and z round): -X is Java's west
/// (`minX`), +X east, -Y up (`maxY`), +Y down (`minY`), -Z south (`maxZ`)
/// and +Z north (`minZ`, the model's front). Mirroring swaps which
/// polygon sits at `minX` and `maxX` (`ModelPart.Cube` swaps the x
/// bounds).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Down,
    Up,
    West,
    North,
    East,
    South,
}

/// The face Java draws at this game's face `index` (-X, +X, -Y, +Y, -Z,
/// +Z, the order `BoxInstance` expands).
pub const fn face_at(index: usize, mirror: bool) -> Face {
    match index {
        0 if mirror => Face::East,
        0 => Face::West,
        1 if mirror => Face::West,
        1 => Face::East,
        2 => Face::Up,
        3 => Face::Down,
        4 => Face::South,
        _ => Face::North,
    }
}

/// A face's rectangle in the net: left, top, width and height in texels
/// (`ModelPart.Cube`'s `u0..u4` columns and `v0..v2` rows).
pub fn rect(face: Face, tex: &TexBox) -> [f32; 4] {
    let [u, v] = tex.uv.map(f32::from);
    let [w, h, d] = tex.size;
    match face {
        Face::Down => [u + d, v, w, d],
        Face::Up => [u + d + w, v, w, d],
        Face::West => [u, v + d, d, h],
        Face::North => [u + d, v + d, w, h],
        Face::East => [u + d + w, v + d, d, h],
        Face::South => [u + d + w + d, v + d, w, h],
    }
}

/// The texel coordinate (in the texture, before the atlas origin) of the
/// point at fractions `t` along this game's x, y and z of a box, on the
/// face at `index` (-X, +X, -Y, +Y, -Z, +Z). This is
/// `ModelPart.Cube`'s polygon UVs: with Java's fractions `fx = t.x`
/// (`1 - t.x` mirrored, except on the side faces, which move instead),
/// `fy = 1 - t.y` and `fz = 1 - t.z`, west is `u1 - fz d`, east
/// `u2 + fz d`, down `(u1 + fx w, v0 + (1 - fz) d)`, up
/// `(u2 + fx w, v1 - fz d)`, north `u1 + fx w` and south `u4 - fx w`, the
/// sides' v `v1 + fy h`. `entity.wgsl`'s `skin_uv` is the same.
pub fn skin_uv(index: usize, t: Vec3, tex: &TexBox) -> [f32; 2] {
    let [u0, v0] = tex.uv.map(f32::from);
    let [w, h, d] = tex.size;
    let fx = if tex.mirror { 1.0 - t.x } else { t.x };
    let (fy, fz) = (1.0 - t.y, 1.0 - t.z);
    let (u1, u2, v1) = (u0 + d, u0 + d + w, v0 + d);
    match face_at(index, tex.mirror) {
        Face::West => [u1 - fz * d, v1 + fy * h],
        Face::East => [u2 + fz * d, v1 + fy * h],
        Face::Down => [u1 + fx * w, v0 + t.z * d],
        Face::Up => [u2 + fx * w, v1 - fz * d],
        Face::North => [u1 + fx * w, v1 + fy * h],
        Face::South => [u2 + d + w - fx * w, v1 + fy * h],
    }
}

/// The fractions along this game's axes of face `index`'s corner at
/// parameters `(a, b)` along its two in-plane axes, as `BoxInstance`
/// places them (the face's own axis at 0 or 1).
pub fn corner_fractions(index: usize, (a, b): (f32, f32)) -> Vec3 {
    let (axis, side) = (index / 2, index % 2 == 1);
    let mut t = Vec3::ZERO;
    t[axis] = if side { 1.0 } else { 0.0 };
    t[(axis + 1) % 3] = a;
    t[(axis + 2) % 3] = b;
    t
}

/// Every texel of a textured box's net: its face index (-X, +X, -Y, +Y,
/// -Z, +Z), its texel in the texture and the point at its centre (box
/// space), found by inverting [`skin_uv`] on the face. Used to paint
/// textures from box art and to check the net.
pub(super) fn texels(c: &Cuboid, tex: &TexBox) -> Vec<(usize, [i32; 2], Vec3)> {
    let mut out = Vec::new();
    let (min, max) = (Vec3::from_array(c.min), Vec3::from_array(c.max));
    for index in 0..6 {
        let [x0, y0, w, h] = rect(face_at(index, tex.mirror), tex);
        if w <= 0.0 || h <= 0.0 {
            continue;
        }
        // The UV is affine in the face's two parameters.
        let at = |a, b| glam::Vec2::from(skin_uv(index, corner_fractions(index, (a, b)), tex));
        let (o, da, db) = (at(0.0, 0.0), at(1.0, 0.0) - at(0.0, 0.0), at(0.0, 1.0) - at(0.0, 0.0));
        let det = da.x * db.y - da.y * db.x;
        for ty in 0..h as i32 {
            for tx in 0..w as i32 {
                let q = glam::Vec2::new(x0 + tx as f32 + 0.5, y0 + ty as f32 + 0.5) - o;
                let a = (q.x * db.y - q.y * db.x) / det;
                let b = (da.x * q.y - da.y * q.x) / det;
                let t = corner_fractions(index, (a, b));
                out.push((index, [x0 as i32 + tx, y0 as i32 + ty], min + (max - min) * t));
            }
        }
    }
    out
}

// ------------------------------------------------------------ instances

/// One textured box for the GPU to expand into its six faces
/// (`vs_skinned` in `entity.wgsl`, mirrored by [`SkinnedBox::vertex`]).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable, Debug, PartialEq)]
pub struct SkinnedBox {
    /// Rows of the affine map from box space to camera-relative blocks.
    pub rows: [[f32; 4]; 3],
    /// Low corner in box space; w: `texOffs` u.
    pub min: [f32; 4],
    /// High corner in box space; w: `texOffs` v.
    pub max: [f32; 4],
    /// The `addBox` size (the net's width, height and depth); w: 1 when
    /// mirrored, plus twice [`TexBox::wrap`].
    pub net: [f32; 4],
    /// Each layer's atlas origin (`x | y << 16`), bottom first;
    /// [`NO_ORIGIN`] for none.
    pub skins: [u32; 4],
    /// rgb: tint (white for none). Bit i of a selects it for layer i.
    /// v1.14 Track 11: with [`DISSOLVE`] in a, the last layer is a mask
    /// and r how much of its alpha still shows.
    pub color: [u8; 4],
    /// x: sky light, y: block light, z: hurt tint ([`white_flash`] for a
    /// lit fuse's), w: emissive.
    pub light: [u8; 4],
    /// Directional shade of the -X, +X, -Y, +Y, -Z and +Z faces, one spare,
    /// then Surface Detail's highlight (`super::SHEEN_IRON` and the rest) in
    /// the low four bits, with [`GLINT`] and [`ONE_SIDED`].
    pub shade: [u8; 8],
}

/// v1.14 Track 19: the bit of `SkinnedBox::shade[7]` that lays the
/// enchantment glint over a box (`SKIN_GLINT` in entity.wgsl).
pub const GLINT: u8 = 64;
/// v1.14 Track 19: the bit that drops the side of a flat box turned away
/// from the eye (`SKIN_ONE_SIDED`), as `entityCutoutCull` does: an arrow's
/// planes show a different half of the net on each side.
pub const ONE_SIDED: u8 = 128;

impl SkinnedBox {
    pub fn tex(&self) -> TexBox {
        TexBox {
            uv: [self.min[3] as i16, self.max[3] as i16],
            size: [self.net[0], self.net[1], self.net[2]],
            mirror: self.net[3] % 2.0 > 0.5,
            wrap: (self.net[3] / 2.0) as u8,
        }
    }

    /// Vertex `index` (0..36) of `layer`, as `vs_skinned` computes it but
    /// with the layer's atlas origin added to the UV, for the flat path
    /// (one set of triangles per layer).
    pub fn vertex(&self, index: u32, layer: usize) -> EntityVertex {
        let (face, corner) = ((index / 6) as usize, (index % 6) as usize);
        let (a, b) = super::corner_order(face % 2 == 1)[corner];
        let (min, max) = (Vec3::from_slice(&self.min), Vec3::from_slice(&self.max));
        let t = corner_fractions(face, (a, b));
        let p = min + (max - min) * t;
        // Every corner of a side that isn't drawn falls on one point.
        let p = if self.turned_away(face) { min } else { p };
        let row = |r: [f32; 4]| Vec3::new(r[0], r[1], r[2]).dot(p) + r[3];
        let [u, v] = skin_uv(face, t, &self.tex());
        let origin = self.skins[layer];
        EntityVertex {
            pos: self.rows.map(row),
            uv: [u + (origin & 0xffff) as f32, v + (origin >> 16) as f32],
            color: if self.color[3] & (1 << layer) == 0 {
                [255, 255, 255, 0]
            } else {
                [self.color[0], self.color[1], self.color[2], 0]
            },
            light: [self.light[0], self.shade[face], self.light[2], self.light[3]],
            // v1.14 Track 13: a net that wraps needs its texture's width and
            // left edge (in 16s: [`wrap_texel`]).
            torch: [self.light[1], SKIN_MATERIAL, self.tex().wrap, ((origin & 0xffff) / 16) as u8],
        }
    }

    /// v1.14 Track 19: whether `face` is the far side of a [`ONE_SIDED`]
    /// box without thickness, seen from the camera at the origin.
    fn turned_away(&self, face: usize) -> bool {
        let axis = face / 2;
        if self.shade[7] & ONE_SIDED == 0 || self.min[axis] != self.max[axis] {
            return false;
        }
        let out = if face % 2 == 1 { 1.0 } else { -1.0 };
        let toward: f32 =
            self.rows.iter().map(|r| r[axis] * (0..3).map(|i| r[i] * self.min[i]).sum::<f32>() + r[axis] * r[3]).sum();
        toward * out > 0.0
    }

    /// v1.14 Track 11: draws the box dissolving, `left` of `mask`'s alpha
    /// still showing (`RenderTypes.entityCutoutDissolve`).
    pub(super) fn dissolve(&mut self, mask: Tex, left: f32) {
        self.skins[3] = packed(mask);
        self.color[0] = (left.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.color[3] |= DISSOLVE;
    }

    /// v1.14 Track 11: the box carried by the affine map `to`, its faces'
    /// shades kept.
    pub(super) fn placed(&self, to: &glam::Mat4) -> Self {
        let [x, y, z] = self.rows.map(glam::Vec4::from_array);
        let row = |r: glam::Vec4| (x * r.x + y * r.y + z * r.z + glam::Vec4::W * r.w).to_array();
        Self { rows: [row(to.row(0)), row(to.row(1)), row(to.row(2))], ..*self }
    }

    /// Every layer's 36 vertices, bottom layer first.
    pub fn expand(&self) -> impl Iterator<Item = EntityVertex> + '_ {
        let layers = if self.color[3] & DISSOLVE != 0 { 3 } else { 4 };
        (0..layers)
            .filter(|&l| self.skins[l] != NO_ORIGIN)
            .flat_map(move |l| (0..super::BOX_VERTICES).map(move |i| self.vertex(i, l)))
    }
}

/// v1.14 Track 11: the bit of a box's colour alpha that makes its fourth
/// layer a mask it dissolves by (`SKIN_DISSOLVE` in entity.wgsl).
pub const DISSOLVE: u8 = 16;

/// v1.14 Track 11: the overlay byte (`light[2]`) of a mob flashing white by
/// `amount`: under half the range, which is the red hurt overlay's.
pub fn white_flash(amount: f32) -> u8 {
    (amount.clamp(0.0, 1.0) * 126.0).round() as u8
}

/// The overlay byte of a mob tinted by `tint`: red while it is `hurt`, else
/// its white flash. White over a texture's white tint would change nothing.
pub(super) fn overlay(hurt: u8, (to, amount): ([f32; 3], f32)) -> u8 {
    if hurt == 0 && to == [255.0; 3] { white_flash(amount) } else { hurt }
}

/// Appends a textured box of a part whose map and shades are `frame`
/// (`rows`, `shade`), drawn with `skin`'s layers: one instance, or in a
/// flat mesh each layer's triangles.
pub(super) fn push(
    out: &mut EntityMesh,
    c: &Cuboid,
    tex: &TexBox,
    (skin, mob): (Skin, Option<&crate::mods::mobs::Definition>),
    frame: &BoxFrame,
    (light, torch): ([u8; 4], u8),
    tint: ([f32; 3], f32),
) {
    // A custom mob's box that would show the base's markings alone.
    let skin = skin.on_custom(mob);
    if !skin.is_none() {
        emit(out, instance(c, tex, (skin, mob), frame, (light, torch), tint));
    }
}

/// The instance [`push`] draws.
pub(super) fn instance(
    c: &Cuboid,
    tex: &TexBox,
    (skin, mob): (Skin, Option<&crate::mods::mobs::Definition>),
    frame: &BoxFrame,
    (light, torch): ([u8; 4], u8),
    tint: ([f32; 3], f32),
) -> SkinnedBox {
    let s = frame.shade;
    let colour = super::tinted(c, tint);
    SkinnedBox {
        rows: frame.rows,
        min: [c.min[0], c.min[1], c.min[2], f32::from(tex.uv[0])],
        max: [c.max[0], c.max[1], c.max[2], f32::from(tex.uv[1])],
        net: [tex.size[0], tex.size[1], tex.size[2], f32::from(tex.wrap) * 2.0 + if tex.mirror { 1.0 } else { 0.0 }],
        skins: skin.origins_of(mob),
        color: [colour[0], colour[1], colour[2], tint_layers(skin)],
        light: [light[0], torch, overlay(light[2], tint), light[3]],
        shade: [s[0], s[1], s[2], s[3], s[4], s[5], 0, 0],
    }
}

/// Appends an instance (expanded, to a flat mesh).
pub(super) fn emit(out: &mut EntityMesh, b: SkinnedBox) {
    if out.flat {
        out.verts.extend(b.expand());
    } else {
        out.skinned.push(b);
    }
}

// ------------------------------------------------------------ painting

pub type Rgba = [u8; 4];

/// A texture being painted: RGBA texels, transparent where nothing is
/// painted (Java's cutout draws nothing there).
#[derive(Clone)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub px: Vec<Rgba>,
}

impl Image {
    pub fn new([w, h]: [usize; 2]) -> Self {
        Self { w, h, px: vec![[0; 4]; w * h] }
    }

    pub fn get(&self, x: i32, y: i32) -> Rgba {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return [0; 4];
        }
        self.px[y as usize * self.w + x as usize]
    }

    pub fn set(&mut self, x: i32, y: i32, c: Rgba) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return;
        }
        self.px[y as usize * self.w + x as usize] = c;
    }

    /// Paints every face of a box's net: `f(face, x, y, w, h)` gives the
    /// texel at `(x, y)` of a `w` × `h` face (as seen from outside: x
    /// from the viewer's left, y from the top; the top face's last row and
    /// the bottom face's last row are at the box's front), or `None` to
    /// leave it transparent. A face already painted by an earlier box (two
    /// boxes sharing a net, a mirrored pair) keeps its texels.
    pub fn paint_box(&mut self, tex: &TexBox, mut f: impl FnMut(Face, i32, i32, i32, i32) -> Option<Rgba>) {
        for face in [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South] {
            let [x0, y0, w, h] = rect(face, tex).map(|v| v as i32);
            for y in 0..h {
                for x in 0..w {
                    if self.get(x0 + x, y0 + y)[3] != 0 {
                        continue;
                    }
                    if let Some(c) = f(face, x, y, w, h) {
                        self.set(x0 + x, y0 + y, c);
                    }
                }
            }
        }
    }
}

/// A deterministic value in 0..1 for a texel and a seed.
pub fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h =
        (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h & 0xFFFF) as f32 / 65535.0
}

/// A colour scaled by `k` (clamped), opaque.
pub fn shade(c: Rgb, k: f32) -> Rgba {
    let s = |v: u8| (f32::from(v) * k).round().clamp(0.0, 255.0) as u8;
    [s(c[0]), s(c[1]), s(c[2]), 255]
}

/// A colour with a texel's grain: `amount` of brightness noise.
pub fn grain(c: Rgb, x: i32, y: i32, seed: u32, amount: f32) -> Rgba {
    shade(c, 1.0 + (hash(x, y, seed) - 0.5) * 2.0 * amount)
}

/// Paints one texture.
fn paint(t: Tex) -> Image {
    let mut img = Image::new(size(t));
    if flying::has(t) {
        flying::paint(t, &mut img);
    } else if t >= CAMEL {
        super::mob_skins::paint(t, &mut img);
    } else if t >= WOLF {
        super::wolf::paint(t, &mut img);
    } else if t < RABBIT || t == WANDERING_TRADER {
        super::villager_outfit::paint(t, &mut img);
    } else if t < NAUTILUS {
        super::skin_art::rabbit(t, &mut img);
    } else if t <= ZOMBIE_NAUTILUS_CORAL {
        super::skin_art::nautilus(t, &mut img);
    } else if t < NAUTILUS_BABY {
        super::villager_outfit::paint_baby(t, &mut img);
    } else if t == NAUTILUS_BABY {
        super::skin_art::nautilus_baby(&mut img);
    } else {
        super::skin_art::rabbit_baby(t, &mut img);
    }
    img
}

/// Every texture, painted, by index.
pub fn textures() -> Vec<Image> {
    (0..COUNT as Tex).map(paint).collect()
}

/// The atlas: every texture at its [`ORIGINS`], RGBA rows of [`ATLAS_W`]
/// texels, transparent between them.
pub fn atlas_pixels() -> Vec<u8> {
    let mut out = vec![0u8; ATLAS_W * ATLAS_H * 4];
    for (t, img) in textures().into_iter().enumerate() {
        let [ox, oy] = ORIGINS[t].map(usize::from);
        for y in 0..img.h {
            for x in 0..img.w {
                let i = ((oy + y) * ATLAS_W + ox + x) * 4;
                out[i..i + 4].copy_from_slice(&img.px[y * img.w + x]);
            }
        }
    }
    out
}

/// The atlas, painted once, for the CPU's own drawing (the mount screen's
/// model preview).
pub fn atlas() -> &'static [u8] {
    static ATLAS: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(atlas_pixels);
    &ATLAS
}

/// v1.14 Track 13: the atlas column a flat-path vertex's texel `x` reads,
/// for a net that leaves its texture at one side and comes in again at the
/// other ([`TexBox::wrap`]). `torch` is the vertex's.
pub fn wrap_texel(x: i32, torch: [u8; 4]) -> i32 {
    let (wrap, left) = (i32::from(torch[2]), i32::from(torch[3]) * 16);
    if wrap == 0 { x } else { left + (x - left).rem_euclid(wrap) }
}

/// The atlas texel at `(x, y)`.
pub fn atlas_texel(x: i32, y: i32) -> Rgba {
    if x < 0 || y < 0 || x as usize >= ATLAS_W || y as usize >= ATLAS_H {
        // v1.13 Track 3: custom mobs' textures lie below.
        return crate::mods::mobs::textures::texel(x, y);
    }
    let i = (y as usize * ATLAS_W + x as usize) * 4;
    let a = atlas();
    [a[i], a[i + 1], a[i + 2], a[i + 3]]
}

// ------------------------------------------------------------ box art

/// Paints a texture from box art: every texel of each `target` box's net
/// takes the colour of the outermost of `art`'s boxes a ray from outside
/// reaches first on its way in to the texel (at most `reach` pixels out,
/// at least `inner` in), as the box model drew it seen from outside; a
/// texel no box covers stays transparent. `place` maps a target's box
/// space into the art's space (a rotated child part's rim, an offset
/// nose); `colour` resolves an art box's colour (a palette's keys).
pub(super) struct Target {
    pub cuboid: Cuboid,
    pub tex: TexBox,
    pub place: (Quat, Vec3),
    pub inner: f32,
    pub reach: f32,
    /// Which texels (by their point in the art's space) take art.
    pub keep: fn(Vec3) -> bool,
}

pub(super) fn paint_from_boxes(img: &mut Image, targets: &[Target], art: &[Cuboid], colour: &dyn Fn(&Cuboid) -> Rgb) {
    for target in targets {
        let (rot, offset) = target.place;
        for (face, [tx, ty], p) in texels(&target.cuboid, &target.tex) {
            if img.get(tx, ty)[3] != 0 {
                continue;
            }
            let mut n = Vec3::ZERO;
            n[face / 2] = if face % 2 == 1 { 1.0 } else { -1.0 };
            let (p, n) = (offset + rot * p, rot * n);
            if !(target.keep)(p) {
                continue;
            }
            let a = n.abs();
            let axis = if a.x >= a.y && a.x >= a.z {
                0
            } else if a.y >= a.z {
                1
            } else {
                2
            };
            let sign = n[axis].signum();
            let mut best: Option<(f32, &Cuboid)> = None;
            for c in art {
                let inside = (0..3).filter(|&k| k != axis).all(|k| c.min[k] - 1e-3 <= p[k] && p[k] <= c.max[k] + 1e-3);
                if !inside {
                    continue;
                }
                // The box's outer face along the normal, measured outward
                // from the texel.
                let (near, far) = if sign > 0.0 { (c.min[axis], c.max[axis]) } else { (-c.max[axis], -c.min[axis]) };
                let at = sign * p[axis];
                let outer = far - at;
                if outer < -target.inner || near - at > target.reach {
                    continue;
                }
                let outer = outer.min(target.reach);
                if best.is_none_or(|(o, _)| outer >= o - 1e-4) {
                    best = Some((outer, c));
                }
            }
            if let Some((_, c)) = best {
                let base = colour(c);
                let seed = u32::from(c.color[0]) << 16 | u32::from(c.color[1]) << 8 | u32::from(c.color[2]);
                img.set(tx, ty, texel_grain(base, c, tx, ty, seed));
            }
        }
    }
}

/// A box colour's texel with the box's grain: its pattern's look in
/// miniature (weave, tufts, strands, blotches) or its plain noise.
fn texel_grain(base: Rgb, c: &Cuboid, x: i32, y: i32, seed: u32) -> Rgba {
    use super::Pattern as P;
    let n = |s: u32| hash(x, y, seed ^ s) - 0.5;
    let k = match P::ALL.into_iter().find(|p| *p as u8 == c.pattern) {
        Some(P::Cloth) => 1.0 + if (x + y) % 2 == 0 { 0.05 } else { -0.05 } + n(1) * 0.06,
        Some(P::Wool) => 1.04 - (((x % 3) - 1).abs() + ((y % 3) - 1).abs()) as f32 * 0.05 + n(2) * 0.05,
        Some(P::Fur) => 0.94 + hash(x, y / 3 + x * 7, seed ^ 3) * 0.14,
        Some(P::Hide) => 1.0 + n(4) * 0.06 - if hash(x, y, seed ^ 5) > 0.92 { 0.06 } else { 0.0 },
        Some(P::Mottle) => [0.84, 1.0, 1.1, 0.92][(hash(x / 2, y / 2, seed ^ 6) * 3.99) as usize] + n(7) * 0.05,
        Some(P::Rot) => 1.0 + n(8) * 0.14 - if hash(x, y, seed ^ 9) > 0.85 { 0.1 } else { 0.0 },
        Some(_) => 1.0 + n(10) * 0.1,
        None => 1.0 + n(11) * f32::from(c.noise) / 255.0 * 0.6,
    };
    shade(base, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ModelPart.Cube`'s polygons, ported as Java builds them: the eight
    /// corners (x bounds swapped when mirrored), each polygon's four
    /// corners and its `(u0, v0, u1, v1)`, the UVs given round the
    /// corners as `Polygon` remaps them (`[u1 v0] [u0 v0] [u0 v1] [u1 v1]`).
    /// Returns each corner's Java position with its UV.
    type Polygon = (&'static str, [([f32; 3], [f32; 2]); 4]);

    fn java_polygons(o: [f32; 3], s: [f32; 3], tex: &TexBox) -> Vec<Polygon> {
        let [w, h, d] = s;
        let (mut x0, y0, z0) = (o[0], o[1], o[2]);
        let (mut x1, y1, z1) = (o[0] + w, o[1] + h, o[2] + d);
        if tex.mirror {
            std::mem::swap(&mut x0, &mut x1);
        }
        let t0 = [x0, y0, z0];
        let t1 = [x1, y0, z0];
        let t2 = [x1, y1, z0];
        let t3 = [x0, y1, z0];
        let l0 = [x0, y0, z1];
        let l1 = [x1, y0, z1];
        let l2 = [x1, y1, z1];
        let l3 = [x0, y1, z1];
        let [u, v] = tex.uv.map(f32::from);
        let (u0, u1, u2, u22, u3, u4) = (u, u + d, u + d + w, u + d + w + w, u + d + w + d, u + d + w + d + w);
        let (v0, v1, v2) = (v, v + d, v + d + h);
        let poly = |name, c: [[f32; 3]; 4], a: f32, b: f32, cc: f32, dd: f32| {
            (name, [(c[0], [cc, b]), (c[1], [a, b]), (c[2], [a, dd]), (c[3], [cc, dd])])
        };
        vec![
            poly("down", [l1, l0, t0, t1], u1, v0, u2, v1),
            poly("up", [t2, t3, l3, l2], u2, v1, u22, v0),
            poly("west", [t0, l0, l3, t3], u0, v1, u1, v2),
            poly("north", [t1, t0, t3, t2], u1, v1, u2, v2),
            poly("east", [l1, t1, t2, l2], u2, v1, u3, v2),
            poly("south", [l0, l1, l2, l3], u3, v1, u4, v2),
        ]
    }

    /// Every corner Java gives a UV gets the same UV from [`skin_uv`] at
    /// that corner (this game's axes: x kept, y and z turned round), for
    /// boxes of every shape, mirrored or not, with negative `texOffs`.
    #[test]
    fn the_net_is_java_s_model_part_cube() {
        for (o, s, uv, mirror) in [
            ([-4.0, -10.0, -4.0], [8.0, 10.0, 8.0], [0, 0], false),
            ([-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], [0, 22], true),
            ([4.0, -2.0, -2.0], [4.0, 8.0, 4.0], [44, 22], true),
            ([-7.0, 0.0, 6.0], [14.0, 8.0, 0.0], [48, 26], false),
            ([-4.5, 4.5, 0.0], [6.0, 0.0, 8.0], [-8, 94], false),
            ([-1.0, -4.2929, -0.1213], [2.0, 5.0, 1.0], [32, 0], false),
        ] {
            let tex = TexBox { uv, size: s, mirror, wrap: 0 };
            let c = super::super::rig::jbox(o, s, [0; 3], 0);
            let (min, max) = (Vec3::from_array(c.min), Vec3::from_array(c.max));
            for (name, corners) in java_polygons(o, s, &tex) {
                for (jp, juv) in corners {
                    // Java's corner in this game's axes, then which face
                    // of ours it lies on: the face whose fixed coordinate
                    // it has and whose polygon this is.
                    let p = Vec3::new(jp[0], -jp[1], -jp[2]);
                    let index = match (name, mirror) {
                        ("west", false) | ("east", true) => 0,
                        ("east", false) | ("west", true) => 1,
                        ("up", _) => 2,
                        ("down", _) => 3,
                        ("south", _) => 4,
                        _ => 5,
                    };
                    let size = max - min;
                    let t = Vec3::new(
                        if size.x > 0.0 { (p.x - min.x) / size.x } else { 0.0 },
                        if size.y > 0.0 { (p.y - min.y) / size.y } else { 0.0 },
                        if size.z > 0.0 { (p.z - min.z) / size.z } else { 0.0 },
                    );
                    let mut t = t;
                    // A face's own axis sits at its side (a flat box's
                    // two faces share the plane).
                    t[index / 2] = (index % 2) as f32;
                    let ours = skin_uv(index, t, &tex);
                    assert!(
                        (ours[0] - juv[0]).abs() < 1e-4 && (ours[1] - juv[1]).abs() < 1e-4,
                        "{name} corner {jp:?} of {o:?} {s:?} mirror {mirror}: ours {ours:?}, Java {juv:?}"
                    );
                }
            }
        }
    }

    /// The instance's vertices put each face's corners at the box's
    /// corners and their UVs on the face's rectangle, offset by the
    /// layer's atlas origin.
    #[test]
    fn instances_expand_onto_the_net_in_the_atlas() {
        let tex = TexBox { uv: [0, 16], size: [5.0, 5.0, 5.0], mirror: false, wrap: 0 };
        let c = super::super::rig::jbox([-2.5, -3.0, -4.0], [5.0, 5.0, 5.0], [255; 3], 0);
        let frame =
            BoxFrame { rows: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]], shade: [200; 6] };
        let mut out = EntityMesh::flat();
        push(
            &mut out,
            &c,
            &tex,
            (Skin::layers(&[Some(RABBIT), Some(RABBIT_TOAST)]), None),
            &frame,
            ([255, 0, 0, 0], 0),
            ([0.0; 3], 0.0),
        );
        assert_eq!(out.len(), 72, "two layers of 36");
        let [ox, oy] = ORIGINS[RABBIT as usize].map(f32::from);
        for (i, v) in out[..36].iter().enumerate() {
            let face = i / 6;
            let [x, y, w, h] = rect(face_at(face, false), &tex);
            let (u, vv) = (v.uv[0] - ox, v.uv[1] - oy);
            assert!(u >= x - 1e-4 && u <= x + w + 1e-4 && vv >= y - 1e-4 && vv <= y + h + 1e-4, "{i}: {u} {vv}");
            assert_eq!(v.torch[1], SKIN_MATERIAL);
        }
        let [tx, ty] = ORIGINS[RABBIT_TOAST as usize].map(f32::from);
        assert!((out[36].uv[0] - out[0].uv[0] - (tx - ox)).abs() < 1e-4);
        assert!((out[36].uv[1] - out[0].uv[1] - (ty - oy)).abs() < 1e-4);
        // The instanced form carries the same box and net.
        let mut gpu = EntityMesh::default();
        push(&mut gpu, &c, &tex, (Skin::one(RABBIT), None), &frame, ([255, 0, 0, 0], 0), ([0.0; 3], 0.0));
        assert_eq!(gpu.skinned().len(), 1);
        assert_eq!(gpu.skinned()[0].tex(), tex);
        assert!(gpu.is_empty() && gpu.boxes().is_empty());
    }

    /// Each texel's centre, mapped back through [`skin_uv`], lands in that
    /// texel, on the face it came from.
    #[test]
    fn texel_centres_invert_the_net() {
        for mirror in [false, true] {
            let tex = TexBox { uv: [10, 4], size: [3.0, 5.0, 2.0], mirror, wrap: 0 };
            let c = super::super::rig::jboxg([-1.0, -2.0, -3.0], [3.0, 5.0, 2.0], 0.5, [0; 3], 0);
            let all = texels(&c, &tex);
            assert_eq!(all.len(), 2 * (3 * 5 + 2 * 5 + 3 * 2));
            let (min, max) = (Vec3::from_array(c.min), Vec3::from_array(c.max));
            for (face, [tx, ty], p) in all {
                let t = (p - min) / (max - min);
                let [u, v] = skin_uv(face, t, &tex);
                assert_eq!([u.floor() as i32, v.floor() as i32], [tx, ty], "face {face} mirror {mirror}");
            }
        }
    }

    #[test]
    fn pasture_and_undead_pack_sheets_match_the_archive_metadata() {
        let mut ours = (COW..=FROSTBITE_OUTER_LAYER)
            .map(|t| {
                let [w, h] = size(t);
                format!("{} {w} {h}", java_path(t))
            })
            .collect::<Vec<_>>();
        ours.sort();
        let metadata = include_str!("../../../tests/fixtures/java/26.4/actor_sheets.txt");
        assert_eq!(ours, metadata.lines().collect::<Vec<_>>());
    }

    /// v1.12 Track 4: the horses' and llamas' paths and sizes are the
    /// 26.4 client's (`tests/fixtures/java/26.4/equine_sheets.txt`).
    #[test]
    fn equine_and_llama_sheets_match_the_archive_metadata() {
        let mut ours = (HORSE..=TRADER_LLAMA_BABY)
            .map(|t| {
                let [w, h] = size(t);
                format!("{} {w} {h}", java_path(t))
            })
            .collect::<Vec<_>>();
        ours.sort();
        let metadata = include_str!("../../../tests/fixtures/java/26.4/equine_sheets.txt");
        assert_eq!(ours, metadata.lines().collect::<Vec<_>>());
    }

    /// Only the dyed leather layer of horse armor takes the box's tint.
    #[test]
    fn the_tint_reaches_only_dyed_layers() {
        let leather = Skin([HORSE + 2, HORSE_MARKINGS, HORSE_LEATHER_ARMOR, HORSE_LEATHER_ARMOR + 1]);
        assert_eq!(tint_layers(leather), 0b0100);
        assert_eq!(tint_layers(Skin::layers(&[Some(HORSE), Some(HORSE_ARMOR + 3)])), 0b1111);
        assert_eq!(tint_layers(Skin([SHEEP, WOOL, NO_LAYER, NO_LAYER])), 0b0010);
    }

    /// v1.12 Track 3: the End's and the Nether's sheets are Java's names and
    /// sizes (the ghast's drawn at twice its model's size in Java).
    #[test]
    fn nether_and_end_sheets_match_the_archive_metadata() {
        let mut ours = (ENDERMAN..=STRIDER_COLD_BABY)
            .map(|t| {
                let [w, h] = size(t);
                let k = if matches!(t, GHAST | GHAST_SHOOTING) { 2 } else { 1 };
                format!("{} {} {}", java_path(t), w * k, h * k)
            })
            .collect::<Vec<_>>();
        ours.sort();
        let metadata = include_str!("../../../tests/fixtures/java/26.4/nether_end_sheets.txt");
        assert_eq!(ours, metadata.lines().collect::<Vec<_>>());
    }

    /// v1.14 Track 10: the golems', the witch's, the illagers', the vex's,
    /// the ravager's and the fangs' sheets are Java's names and sizes
    /// (`tests/fixtures/java/26.4/golem_illager_sheets.txt`).
    #[test]
    fn golem_and_illager_sheets_match_the_archive_metadata() {
        let mut ours = (IRON_GOLEM..=EVOKER_FANGS)
            .map(|t| {
                let [w, h] = size(t);
                format!("{} {w} {h}", java_path(t))
            })
            .collect::<Vec<_>>();
        ours.sort();
        let metadata = include_str!("../../../tests/fixtures/java/26.4/golem_illager_sheets.txt");
        assert_eq!(ours, metadata.lines().collect::<Vec<_>>());
    }

    /// v1.14 Track 12: the land and air mobs' sheets are Java 26.4.1's
    /// names and sizes, all of them.
    #[test]
    fn land_and_air_sheets_match_the_archive_metadata() {
        let mut ours = (LAND_AIR..land_air::END)
            .map(|t| {
                let [w, h] = size(t);
                format!("{} {w} {h}", java_path(t))
            })
            .collect::<Vec<_>>();
        ours.sort();
        let metadata = include_str!("../../../tests/fixtures/java/26.4.1/land_air_sheets.txt");
        assert_eq!(ours, metadata.lines().collect::<Vec<_>>());
    }

    /// The atlas holds every texture without overlap, inside its bounds.
    #[test]
    fn the_atlas_packs_every_texture_apart() {
        let rects: Vec<[usize; 4]> = (0..COUNT)
            .map(|t| {
                let [x, y] = ORIGINS[t].map(usize::from);
                let [w, h] = size(t as Tex);
                [x, y, w, h]
            })
            .collect();
        let height = rects.iter().map(|r| r[1] + r[3]).max().unwrap();
        let area: usize = rects.iter().map(|r| r[2] * r[3]).sum();
        eprintln!("Mob atlas: {COUNT} textures, {area} occupied texels, last shelf ends at {height}/{ATLAS_H}");
        for (i, a) in rects.iter().enumerate() {
            assert!(a[0] + a[2] <= ATLAS_W && a[1] + a[3] <= ATLAS_H, "{i} out of bounds");
            for b in &rects[i + 1..] {
                let apart = a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1];
                assert!(apart, "{a:?} overlaps {b:?}");
            }
        }
        assert_eq!(java_path(VILLAGER_PROFESSION), "villager/profession/nitwit");
        assert_eq!(java_path(ZOMBIE_VILLAGER_PROFESSION + 13), "zombie_villager/profession/mason");
        assert_eq!(java_path(RABBIT + 3), "rabbit/rabbit_white_splotched");
        assert_eq!(java_path(ZOMBIE_NAUTILUS_CORAL), "nautilus/zombie_nautilus_coral");
        let pixels = atlas_pixels();
        assert_eq!(pixels.len(), ATLAS_W * ATLAS_H * 4);
        // Every texture paints something.
        for (t, img) in textures().iter().enumerate() {
            assert!(img.px.iter().any(|p| p[3] != 0), "{} is empty", java_path(t as Tex));
        }
    }
}
