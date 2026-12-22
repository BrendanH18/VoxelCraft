//! v1.2 Track 9 (owner decision 12; UX-03b, UX-02): Java 26.3's biome
//! colours and Biome Blend.
//!
//! Java tints grass, foliage, dry foliage and water by the biome under each
//! block (`BlockColors`, `BlockTintSources`): `BiomeColors`' four
//! `ColorResolver`s read the biome's `BiomeSpecialEffects` (an explicit
//! colour, or the colormap at the biome's clamped temperature and downfall,
//! `ColorMapColorUtil.get`), and grass applies the biome's
//! `GrassColorModifier` at the block's x and z (the swamp's
//! `BIOME_INFO_NOISE`, the dark forest's average with `#28340A`).
//! `ClientLevel.calculateBlockTint` averages that colour over the
//! `(2r + 1)²` columns around the block at its height, `r` being the Biome
//! Blend option (`biomeBlendRadius`, 0 to 7, default 2), each channel's sum
//! divided by the count with integer division.
//!
//! [`BIOMES`] holds each biome's resolved colours, read from the 26.3
//! client jar's biome definitions and colormaps
//! (`tests/fixtures/java/26.3/biome_colors.json`): the colormap lookups
//! happen only at each biome's own temperature and downfall, so their
//! results are all the game needs, and the colormap images aren't shipped.
//!
//! VoxelCraft keeps one biome per column (its surface biome, or the Nether
//! or End biome), so a chunk's colours are worked out once per column
//! ([`ChunkTints`]), with a box sum over the columns around it, and every
//! face of a block in that column takes them.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use super::biome::Biome;
use super::block::{Block, STATE_CAPACITY};
use super::chunk::{CHUNK_SIZE, CHUNK_SIZE_I};
use super::nether_biome::NetherBiome;

/// `BiomeSpecialEffects.GrassColorModifier`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GrassModifier {
    None,
    Swamp,
    DarkForest,
}

/// One biome's colours as `0xRRGGBB`: grass before its modifier, foliage,
/// dry foliage and water.
#[derive(Clone, Copy, Debug)]
pub struct BiomeColours {
    pub name: &'static str,
    pub grass: u32,
    pub modifier: GrassModifier,
    pub foliage: u32,
    pub dry_foliage: u32,
    pub water: u32,
}

macro_rules! biomes {
    ($($name:ident $grass:literal $modifier:ident $foliage:literal $dry:literal $water:literal),* $(,)?) => {
        /// Every Java 26.3 biome's colours, by name, and Java 26.4's ice
        /// caves (v1.9 Track 5: its water names its colour; grass and
        /// foliage read the colour maps at temperature and downfall 0, the
        /// corner every frozen biome reads).
        pub const BIOMES: [BiomeColours; [$(stringify!($name)),*].len()] = [$(BiomeColours {
            name: stringify!($name),
            grass: $grass,
            modifier: GrassModifier::$modifier,
            foliage: $foliage,
            dry_foliage: $dry,
            water: $water,
        }),*];
    };
}

biomes! {
    badlands 0x90814D None 0x9E814D 0xA38046 0x3F76E4,
    bamboo_jungle 0x59C93C None 0x30BB0B 0xA36346 0x3F76E4,
    basalt_deltas 0xBFB755 None 0xAEA42A 0xA38046 0x3F76E4,
    beach 0x91BD59 None 0x77AB2F 0xA37546 0x3F76E4,
    birch_forest 0x88BB66 None 0x6BA940 0xA37246 0x3F76E4,
    cherry_grove 0xB6DB61 None 0xB6DB61 0xA17148 0x5DB7EF,
    cold_ocean 0x8EB971 None 0x71A74D 0xA17448 0x3D57D6,
    crimson_forest 0xBFB755 None 0xAEA42A 0xA38046 0x3F76E4,
    dappled_forest 0xDF6827 None 0xE68E30 0x8C3A04 0x375154,
    dark_forest 0x79C05A DarkForest 0x59AE30 0x7B5334 0x3F76E4,
    deep_cold_ocean 0x8EB971 None 0x71A74D 0xA17448 0x3D57D6,
    deep_dark 0x91BD59 None 0x77AB2F 0xA37546 0x3F76E4,
    deep_frozen_ocean 0x8EB971 None 0x71A74D 0xA17448 0x3938C9,
    deep_lukewarm_ocean 0x8EB971 None 0x71A74D 0xA17448 0x45ADF2,
    deep_ocean 0x8EB971 None 0x71A74D 0xA17448 0x3F76E4,
    desert 0xBFB755 None 0xAEA42A 0xA38046 0x3F76E4,
    dripstone_caves 0x91BD59 None 0x77AB2F 0xA37546 0x3F76E4,
    end_barrens 0x8EB971 None 0x71A74D 0xA17448 0x3F76E4,
    end_highlands 0x8EB971 None 0x71A74D 0xA17448 0x3F76E4,
    end_midlands 0x8EB971 None 0x71A74D 0xA17448 0x3F76E4,
    eroded_badlands 0x90814D None 0x9E814D 0xA38046 0x3F76E4,
    flower_forest 0x79C05A None 0x59AE30 0xA36D46 0x3F76E4,
    forest 0x79C05A None 0x59AE30 0xA36D46 0x3F76E4,
    frozen_ocean 0x80B497 None 0x60A17B 0x8F7A5A 0x3938C9,
    frozen_peaks 0x80B497 None 0x60A17B 0x8F7A5A 0x3F76E4,
    frozen_river 0x80B497 None 0x60A17B 0x8F7A5A 0x3938C9,
    grove 0x80B497 None 0x60A17B 0x8F7A5A 0x3F76E4,
    ice_caves 0x80B497 None 0x60A17B 0x8F7A5A 0x14559B,
    ice_spikes 0x80B497 None 0x60A17B 0x8F7A5A 0x3F76E4,
    jagged_peaks 0x80B497 None 0x60A17B 0x8F7A5A 0x3F76E4,
    jungle 0x59C93C None 0x30BB0B 0xA36346 0x3F76E4,
    lukewarm_ocean 0x8EB971 None 0x71A74D 0xA17448 0x45ADF2,
    lush_caves 0x8EB971 None 0x71A74D 0xA17448 0x3F76E4,
    mangrove_swamp 0x6AC44E Swamp 0x8DB127 0x7B5334 0x3A7A6A,
    meadow 0x83BB6D None 0x63A948 0xA17148 0x0E4ECF,
    mushroom_fields 0x55C93F None 0x2BBB0F 0xA36246 0x3F76E4,
    nether_wastes 0xBFB755 None 0xAEA42A 0xA38046 0x3F76E4,
    ocean 0x8EB971 None 0x71A74D 0xA17448 0x3F76E4,
    old_growth_birch_forest 0x88BB66 None 0x6BA940 0xA37246 0x3F76E4,
    old_growth_pine_taiga 0x86B87F None 0x68A55F 0x9C754D 0x3F76E4,
    old_growth_spruce_taiga 0x86B783 None 0x68A464 0x9A764F 0x3F76E4,
    pale_garden 0x778272 None 0x878D76 0xA0A69C 0x76889D,
    plains 0x91BD59 None 0x77AB2F 0xA37546 0x3F76E4,
    river 0x8EB971 None 0x71A74D 0xA17448 0x3F76E4,
    savanna 0xBFB755 None 0xAEA42A 0xA38046 0x3F76E4,
    savanna_plateau 0xBFB755 None 0xAEA42A 0xA38046 0x3F76E4,
    small_end_islands 0x8EB971 None 0x71A74D 0xA17448 0x3F76E4,
    snowy_beach 0x83B593 None 0x64A278 0x917958 0x3D57D6,
    snowy_plains 0x80B497 None 0x60A17B 0x8F7A5A 0x3F76E4,
    snowy_slopes 0x80B497 None 0x60A17B 0x8F7A5A 0x3F76E4,
    snowy_taiga 0x80B497 None 0x60A17B 0x8F7A5A 0x3D57D6,
    soul_sand_valley 0xBFB755 None 0xAEA42A 0xA38046 0x3F76E4,
    sparse_jungle 0x64C73F None 0x3EB80F 0xA36646 0x3F76E4,
    stony_peaks 0x9ABE4B None 0x82AC1E 0xA37946 0x3F76E4,
    stony_shore 0x8AB689 None 0x6DA36B 0x967753 0x3F76E4,
    sulfur_caves 0xABA64F None 0x77AB2F 0xA37546 0x34BF89,
    sunflower_plains 0x91BD59 None 0x77AB2F 0xA37546 0x3F76E4,
    swamp 0x6AC44E Swamp 0x6A7039 0x7B5334 0x617B64,
    taiga 0x86B783 None 0x68A464 0x9A764F 0x3F76E4,
    the_end 0x8EB971 None 0x71A74D 0xA17448 0x3F76E4,
    the_void 0x8EB971 None 0x71A74D 0xA17448 0x3F76E4,
    warm_ocean 0x8EB971 None 0x71A74D 0xA17448 0x43D5EE,
    warped_forest 0xBFB755 None 0xAEA42A 0xA38046 0x3F76E4,
    windswept_forest 0x8AB689 None 0x6DA36B 0x967753 0x3F76E4,
    windswept_gravelly_hills 0x8AB689 None 0x6DA36B 0x967753 0x3F76E4,
    windswept_hills 0x8AB689 None 0x6DA36B 0x967753 0x3F76E4,
    windswept_savanna 0xBFB755 None 0xAEA42A 0xA38046 0x3F76E4,
    wooded_badlands 0x90814D None 0x9E814D 0xA38046 0x3F76E4,
}

/// v1.7 Track 4 (DEF-05): each biome's climate as its colours read the
/// colour maps (`Biome.getGrassColorFromTexture` and the foliage and dry
/// foliage ones): `(temperature, downfall, explicit)`, where `explicit`
/// has bit 0 when the biome names its grass colour itself
/// (`BiomeSpecialEffects`), bit 1 its foliage, bit 2 its dry foliage, so
/// no colour map changes it. In [`BIOMES`] order, from `biome_colors.json`
/// (the ice caves from `26.4/ice_caves.json`).
pub const CLIMATE: [(f64, f64, u8); BIOMES.len()] = [
    (2.0, 0.0, 3),
    (0.95, 0.9, 0),
    (2.0, 0.0, 0),
    (0.8, 0.4, 0),
    (0.6, 0.6, 0),
    (0.5, 0.8, 3),
    (0.5, 0.5, 0),
    (2.0, 0.0, 0),
    (0.6, 0.6, 7),
    (0.7, 0.8, 4),
    (0.5, 0.5, 0),
    (0.8, 0.4, 0),
    (0.5, 0.5, 0),
    (0.5, 0.5, 0),
    (0.5, 0.5, 0),
    (2.0, 0.0, 0),
    (0.8, 0.4, 0),
    (0.5, 0.5, 0),
    (0.5, 0.5, 0),
    (0.5, 0.5, 0),
    (2.0, 0.0, 3),
    (0.7, 0.8, 0),
    (0.7, 0.8, 0),
    (0.0, 0.5, 0),
    (-0.7, 0.9, 0),
    (0.0, 0.5, 0),
    (-0.2, 0.8, 0),
    (0.0, 0.0, 0),
    (0.0, 0.5, 0),
    (-0.7, 0.9, 0),
    (0.95, 0.9, 0),
    (0.5, 0.5, 0),
    (0.5, 0.5, 0),
    (0.8, 0.9, 6),
    (0.5, 0.8, 0),
    (0.9, 1.0, 0),
    (2.0, 0.0, 0),
    (0.5, 0.5, 0),
    (0.6, 0.6, 0),
    (0.3, 0.8, 0),
    (0.25, 0.8, 0),
    (0.7, 0.8, 7),
    (0.8, 0.4, 0),
    (0.5, 0.5, 0),
    (2.0, 0.0, 0),
    (2.0, 0.0, 0),
    (0.5, 0.5, 0),
    (0.05, 0.3, 0),
    (0.0, 0.5, 0),
    (-0.3, 0.9, 0),
    (-0.5, 0.4, 0),
    (2.0, 0.0, 0),
    (0.95, 0.8, 0),
    (1.0, 0.3, 0),
    (0.2, 0.3, 0),
    (0.8, 0.4, 1),
    (0.8, 0.4, 0),
    (0.8, 0.9, 6),
    (0.25, 0.8, 0),
    (0.5, 0.5, 0),
    (0.5, 0.5, 0),
    (0.5, 0.5, 0),
    (2.0, 0.0, 0),
    (0.2, 0.3, 0),
    (0.2, 0.3, 0),
    (0.2, 0.3, 0),
    (2.0, 0.0, 0),
    (2.0, 0.0, 3),
];

/// `GrassColor`, `FoliageColor` and `DryFoliageColor`'s colours for a
/// lookup past the end of a smaller map (Java's `-65281`,
/// `FOLIAGE_DEFAULT` and `FOLIAGE_DRY_DEFAULT`).
pub const COLORMAP_DEFAULTS: [u32; 3] = [0xFF00FF, 0x48B518, 0x5C3C32];

/// `ColorMapColorUtil.get`: the pixel at `(1 - temp, 1 - rain · temp)`
/// times 255 (rows of 256, whatever the image's width), or `default` past
/// the end of `pixels`.
pub fn colormap_get(temp: f64, rain: f64, pixels: &[u32], default: u32) -> u32 {
    let rain = rain * temp;
    let x = ((1.0 - temp) * 255.0) as i64;
    let y = ((1.0 - rain) * 255.0) as i64;
    let index = (y << 8) | x;
    usize::try_from(index).ok().and_then(|i| pixels.get(i)).copied().unwrap_or(default)
}

/// The colours resource packs' colour maps give each biome: grass, foliage
/// and dry foliage per biome (`maps` in that order, `None` for the game's
/// own), `None` where the game's own colour stands.
pub fn pack_colours(maps: [Option<&[u32]>; 3]) -> Vec<[Option<u32>; 3]> {
    CLIMATE
        .iter()
        .map(|&(temp, downfall, explicit)| {
            std::array::from_fn(|k| {
                let map = maps[k].filter(|_| explicit & (1 << k) == 0)?;
                let (t, d) = (temp.clamp(0.0, 1.0), downfall.clamp(0.0, 1.0));
                Some(colormap_get(t, d, map, COLORMAP_DEFAULTS[k]) & 0xFF_FFFF)
            })
        })
        .collect()
}

/// v1.8 Track 3: `GrassColor.get(temperature, downfall)` as nearly as the
/// game's own colours give it: the grass colour of the biome whose
/// climate is nearest (the biomes with a grass colour of their own left
/// out), which a resource pack's `grass` item tint names.
pub fn grass_near(temperature: f32, downfall: f32) -> u32 {
    let mut best = (f32::MAX, 0u8);
    for (id, &(temp, rain, explicit)) in CLIMATE.iter().enumerate() {
        if explicit & 1 != 0 {
            continue;
        }
        let (t, d) = (temp.clamp(0.0, 1.0) as f32, rain.clamp(0.0, 1.0) as f32);
        let distance = (t - temperature).powi(2) + (d * t - downfall * temperature).powi(2);
        if distance < best.0 {
            best = (distance, id as u8);
        }
    }
    colour(best.1, TintKind::Grass, 0, 0) & 0xFF_FFFF
}

/// No pack colour: the game's own.
const OWN: u32 = u32::MAX;
/// The selected packs' colours, as [`pack_colours`] gives them.
static PACK_COLOURS: [AtomicU32; BIOMES.len() * 3] = [const { AtomicU32::new(OWN) }; BIOMES.len() * 3];
/// Counts changes of [`PACK_COLOURS`], so worlds mesh again.
static PACK_GENERATION: AtomicU32 = AtomicU32::new(0);

/// v1.7 Track 4: makes the packs' colour maps current (the game's own for
/// `None`), as Java's `GrassColorReloadListener` and the foliage ones
/// do. Returns whether any colour changed.
pub fn set_colormaps(maps: [Option<&[u32]>; 3]) -> bool {
    let mut changed = false;
    for (i, colours) in pack_colours(maps).into_iter().enumerate() {
        for (k, c) in colours.into_iter().enumerate() {
            let old = PACK_COLOURS[i * 3 + k].swap(c.unwrap_or(OWN), Ordering::Relaxed);
            changed |= old != c.unwrap_or(OWN);
        }
    }
    if changed {
        PACK_GENERATION.fetch_add(1, Ordering::Relaxed);
    }
    changed
}

/// How many times the packs' colours changed: a world meshes its chunks
/// again when this moves.
pub fn pack_generation() -> u32 {
    PACK_GENERATION.load(Ordering::Relaxed)
}

/// Biome `id`'s colour `k` (0 grass, 1 foliage, 2 dry foliage): a pack's,
/// else `own`.
#[inline]
fn pack_or(id: u8, k: usize, own: u32) -> u32 {
    match PACK_COLOURS[usize::from(id) * 3 + k].load(Ordering::Relaxed) {
        OWN => own,
        c => c,
    }
}

/// The four `ColorResolver`s of `BiomeColors`, as the quad and the shader
/// name them (0 is untinted).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[repr(u8)]
pub enum TintKind {
    Grass = 1,
    Foliage = 2,
    DryFoliage = 3,
    Water = 4,
}

impl TintKind {
    pub const ALL: [TintKind; 4] = [TintKind::Grass, TintKind::Foliage, TintKind::DryFoliage, TintKind::Water];

    pub fn index(self) -> usize {
        self as usize - 1
    }

    /// The colour VoxelCraft's original tinted art is painted in: the
    /// plains' (grass, foliage and dry foliage) and the default water
    /// colour. A tinted texel's grey is its luma over this one's
    /// ([`tinted`]).
    pub fn reference(self) -> u32 {
        let plains = &BIOMES[id_of("plains").unwrap() as usize];
        match self {
            TintKind::Grass => plains.grass,
            TintKind::Foliage => plains.foliage,
            TintKind::DryFoliage => plains.dry_foliage,
            TintKind::Water => plains.water,
        }
    }
}

/// [`BIOMES`]' index of a Java biome name.
pub fn id_of(name: &str) -> Option<u8> {
    BIOMES.iter().position(|b| b.name == name).map(|i| i as u8)
}

/// The colour id of an Overworld biome.
pub fn overworld(biome: Biome) -> u8 {
    static IDS: OnceLock<Vec<u8>> = OnceLock::new();
    let ids = IDS.get_or_init(|| {
        Biome::ALL.iter().map(|b| id_of(b.name()).unwrap_or_else(|| panic!("no colours for {}", b.name()))).collect()
    });
    ids[Biome::ALL.iter().position(|&b| b == biome).unwrap()]
}

/// The colour id of a Nether biome.
pub fn nether(biome: NetherBiome) -> u8 {
    id_of(biome.name()).expect("Nether biome colours")
}

/// The colour id of the End's biomes (Java's five End biomes share it).
pub fn the_end() -> u8 {
    id_of("the_end").unwrap()
}

/// `Biome.BIOME_INFO_NOISE`.
fn info_noise() -> &'static super::end_islands::Simplex {
    static NOISE: OnceLock<super::end_islands::Simplex> = OnceLock::new();
    NOISE.get_or_init(|| super::end_islands::Simplex::without_offset(2345))
}

/// `GrassColorModifier.modifyColor` at block column `(x, z)`.
pub fn modify_grass(modifier: GrassModifier, x: i32, z: i32, base: u32) -> u32 {
    match modifier {
        GrassModifier::None => base,
        GrassModifier::DarkForest => ((base & 0xFE_FEFE) + 0x28_340A) >> 1,
        GrassModifier::Swamp => {
            let ground = info_noise().get(f64::from(x) * 0.0225, f64::from(z) * 0.0225);
            if f64::from(ground) < -0.1 { 0x4C_763C } else { 0x6A_7039 }
        }
    }
}

/// The colour `kind` resolves to in biome `id` at block column `(x, z)`
/// (`ColorResolver.getColor`).
pub fn colour(id: u8, kind: TintKind, x: i32, z: i32) -> u32 {
    let b = &BIOMES[usize::from(id)];
    match kind {
        TintKind::Grass => modify_grass(b.modifier, x, z, pack_or(id, 0, b.grass)),
        TintKind::Foliage => pack_or(id, 1, b.foliage),
        TintKind::DryFoliage => pack_or(id, 2, b.dry_foliage),
        TintKind::Water => b.water,
    }
}

/// How a block takes a biome colour (`BlockColors.createDefault`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BlockTint {
    None,
    Kind(TintKind),
    /// Only its water-textured faces take the water colour (a water
    /// cauldron's water).
    WaterLayer,
}

/// Which `ColorResolver` tints `b` in the world: grass for grass blocks,
/// short and tall grass, ferns, potted ferns, bushes, sugar cane and the
/// stems of pink petals and wildflowers; foliage for oak, jungle, acacia,
/// dark oak and mangrove leaves and vines; dry foliage for leaf litter;
/// water for water (bubble columns are water) and a water cauldron's water.
/// Spruce and birch leaves, lily pads and stems keep Java's constant
/// colours, which their art is drawn in.
pub fn block_tint(b: Block) -> BlockTint {
    static TABLE: OnceLock<Box<[BlockTint]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        crate::mods::content::seal();
        (0..STATE_CAPACITY).map(|id| block_tint_of(Block(id as u16))).collect()
    })[usize::from(b.0)]
}

fn block_tint_of(b: Block) -> BlockTint {
    if b.is_water() {
        return BlockTint::Kind(TintKind::Water);
    }
    match b.canonical().name() {
        "grass"
        | "snowy grass"
        | "tall grass"
        | "tall grass plant"
        | "tall grass plant top"
        | "fern"
        | "large fern"
        | "large fern top"
        | "potted fern"
        | "bush"
        | "sugar cane"
        | "pink petals"
        | "wildflowers" => BlockTint::Kind(TintKind::Grass),
        "oak leaves" | "jungle leaves" | "acacia leaves" | "dark oak leaves" | "mangrove leaves" | "vines" => {
            BlockTint::Kind(TintKind::Foliage)
        }
        "leaf litter" => BlockTint::Kind(TintKind::DryFoliage),
        "water cauldron" => BlockTint::WaterLayer,
        _ => BlockTint::None,
    }
}

/// An `0xRRGGBB` colour as sRGB channels in 0..1.
pub fn rgb(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| (c >> s & 0xFF) as f32 / 255.0)
}

/// Rec. 601 luma of sRGB channels.
pub fn luma(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

/// A texel of VoxelCraft's tinted art (sRGB channels) in `colour`, as
/// `chunk.wgsl`'s `apply_tint` draws it: Java multiplies a grey texture by
/// the colour, and the art is painted in `kind`'s
/// [`TintKind::reference`], so the texel's grey is its luma over the
/// reference's, and the result is the colour times that grey. A texel of
/// the reference colour is drawn in exactly `colour`.
pub fn tinted(kind: TintKind, colour: u32, texel: [f32; 3]) -> [f32; 3] {
    let grey = luma(texel) / luma(rgb(kind.reference()));
    rgb(colour).map(|v| v * grey)
}

/// Biome Blend's range (`biomeBlendRadius`) and default.
pub const BLEND_RADIUS: (u8, u8) = (0, 7);
pub const DEFAULT_BLEND_RADIUS: u8 = 2;

/// `ClientLevel.calculateBlockTint` at column `(x, z)`, the biome id of any
/// column coming from `id_at` (`None` where unknown: the nearest known
/// column along each axis stands in, which never happens in a loaded world).
pub fn blend_at(id_at: impl Fn(i32, i32) -> Option<u8>, x: i32, z: i32, radius: u8, kind: TintKind) -> Option<u32> {
    let r = i32::from(radius);
    if r == 0 {
        return id_at(x, z).map(|id| colour(id, kind, x, z));
    }
    let (mut sum, mut any) = ([0u32; 3], false);
    for sz in z - r..=z + r {
        for sx in x - r..=x + r {
            let id = id_at(sx, sz).or_else(|| id_at(x, z))?;
            any = true;
            add(&mut sum, colour(id, kind, sx, sz));
        }
    }
    any.then(|| average(sum, (2 * r + 1) * (2 * r + 1)))
}

fn add(sum: &mut [u32; 3], c: u32) {
    sum[0] += c >> 16 & 0xFF;
    sum[1] += c >> 8 & 0xFF;
    sum[2] += c & 0xFF;
}

fn average(sum: [u32; 3], count: i32) -> u32 {
    let n = count as u32;
    (sum[0] / n) << 16 | (sum[1] / n) << 8 | (sum[2] / n)
}

/// One chunk column's biome colour ids, indexed `x + z * CHUNK_SIZE`.
pub type ColumnIds = Arc<[u8; CHUNK_SIZE * CHUNK_SIZE]>;

/// A chunk's blended colours, worked out once per column and kind on first
/// use: Java's per-block `calculateBlockTint`, every block of a column
/// sharing its colour because VoxelCraft's biome is the column's.
pub struct ChunkTints<'a> {
    /// The 3 × 3 chunk columns' ids, index `(dx + 1) + (dz + 1) * 3`.
    ids: &'a [Option<ColumnIds>; 9],
    /// World x and z of the chunk's first column.
    origin: (i32, i32),
    radius: u8,
    blended: [Option<Box<[u32; CHUNK_SIZE * CHUNK_SIZE]>>; 4],
}

impl<'a> ChunkTints<'a> {
    pub fn new(ids: &'a [Option<ColumnIds>; 9], origin: (i32, i32), radius: u8) -> Self {
        Self { ids, origin, radius: radius.min(BLEND_RADIUS.1), blended: Default::default() }
    }

    /// The blended colour of `kind` at local column `(x, z)`.
    #[inline]
    pub fn get(&mut self, kind: TintKind, x: usize, z: usize) -> u32 {
        let (ids, origin, radius) = (self.ids, self.origin, self.radius);
        self.blended[kind.index()].get_or_insert_with(|| blend_chunk(ids, origin, radius, kind))[x + z * CHUNK_SIZE]
    }
}

/// The biome id at local column `(lx, lz)` of the 3 × 3 columns, which may
/// run 32 blocks past the centre column each way. A missing column takes
/// the centre column's nearest cell (plains when that is missing too).
fn id_in(ids: &[Option<ColumnIds>; 9], lx: i32, lz: i32) -> u8 {
    let n = CHUNK_SIZE_I;
    let (cx, cz) = (lx.div_euclid(n), lz.div_euclid(n));
    if let Some(col) = &ids[((cx + 1) + (cz + 1) * 3) as usize] {
        return col[(lx.rem_euclid(n) + lz.rem_euclid(n) * n) as usize];
    }
    let (x, z) = (lx.clamp(0, n - 1), lz.clamp(0, n - 1));
    ids[4].as_ref().map_or_else(|| id_of("plains").unwrap(), |c| c[(x + z * n) as usize])
}

/// Every column's blended `kind` colour: a box sum over the field of
/// `(32 + 2r)²` columns, rows then columns.
fn blend_chunk(
    ids: &[Option<ColumnIds>; 9],
    origin: (i32, i32),
    radius: u8,
    kind: TintKind,
) -> Box<[u32; CHUNK_SIZE * CHUNK_SIZE]> {
    let r = i32::from(radius);
    let w = CHUNK_SIZE_I + 2 * r;
    let mut out = Box::new([0u32; CHUNK_SIZE * CHUNK_SIZE]);
    // The field's colours; a field of one biome without a positional
    // modifier is one colour.
    let mut field = vec![0u32; (w * w) as usize];
    let first = id_in(ids, -r, -r);
    let mut uniform = !(kind == TintKind::Grass && BIOMES[usize::from(first)].modifier != GrassModifier::None);
    for fz in 0..w {
        for fx in 0..w {
            let (lx, lz) = (fx - r, fz - r);
            let id = id_in(ids, lx, lz);
            uniform &= id == first;
            field[(fx + fz * w) as usize] = colour(id, kind, origin.0 + lx, origin.1 + lz);
        }
    }
    if uniform || r == 0 {
        for z in 0..CHUNK_SIZE_I {
            for x in 0..CHUNK_SIZE_I {
                out[(x + z * CHUNK_SIZE_I) as usize] = field[((x + r) + (z + r) * w) as usize];
            }
        }
        return out;
    }
    // Rows: each field row's window sums for the chunk's 32 columns.
    let span = (2 * r + 1) as usize;
    let mut rows = vec![[0u32; 3]; w as usize * CHUNK_SIZE];
    for fz in 0..w as usize {
        let row = &field[fz * w as usize..(fz + 1) * w as usize];
        let mut sum = [0u32; 3];
        row[..span].iter().for_each(|&c| add(&mut sum, c));
        for x in 0..CHUNK_SIZE {
            rows[fz * CHUNK_SIZE + x] = sum;
            if x + 1 < CHUNK_SIZE {
                let (gone, next) = (row[x], row[x + span]);
                sum[0] = sum[0] + (next >> 16 & 0xFF) - (gone >> 16 & 0xFF);
                sum[1] = sum[1] + (next >> 8 & 0xFF) - (gone >> 8 & 0xFF);
                sum[2] = sum[2] + (next & 0xFF) - (gone & 0xFF);
            }
        }
    }
    // Columns of those sums.
    let count = (span * span) as i32;
    for x in 0..CHUNK_SIZE {
        let mut sum = [0u32; 3];
        for row in rows.iter().skip(x).step_by(CHUNK_SIZE).take(span) {
            (0..3).for_each(|k| sum[k] += row[k]);
        }
        for z in 0..CHUNK_SIZE {
            out[x + z * CHUNK_SIZE] = average(sum, count);
            if z + 1 < CHUNK_SIZE {
                let (gone, next) = (rows[z * CHUNK_SIZE + x], rows[(z + span) * CHUNK_SIZE + x]);
                (0..3).for_each(|k| sum[k] = sum[k] + next[k] - gone[k]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> serde_json::Value {
        serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/biome_colors.json")).unwrap()
    }

    fn hex(v: &serde_json::Value) -> u32 {
        u32::from_str_radix(v.as_str().unwrap().trim_start_matches('#'), 16).unwrap()
    }

    /// Every Java 26.3 biome's colours, as read from the jar's biome
    /// definitions and colormaps.
    #[test]
    fn colours_match_java_per_biome() {
        let java = fixture();
        let biomes = java["biomes"].as_object().unwrap();
        // Java 26.3's biomes and 26.4's ice caves.
        assert_eq!(biomes.len() + 1, BIOMES.len());
        let ice: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.4/ice_caves.json")).unwrap();
        let ice_caves = &BIOMES[id_of("ice_caves").unwrap() as usize];
        assert_eq!(ice_caves.water, hex(&ice["biome"]["effects"]["water_color"]));
        assert!(
            ice["biome"]["effects"].get("grass_color").is_none()
                && ice["biome"]["effects"].get("foliage_color").is_none()
        );
        // Temperature and downfall 0 read the colour maps' corner, as the
        // snowy plains (temperature 0, which zeroes the downfall term) do.
        let snowy = &BIOMES[id_of("snowy_plains").unwrap() as usize];
        assert_eq!(
            (ice_caves.grass, ice_caves.foliage, ice_caves.dry_foliage),
            (snowy.grass, snowy.foliage, snowy.dry_foliage)
        );
        assert_eq!(ice_caves.modifier, GrassModifier::None);
        for (name, j) in biomes {
            let b = &BIOMES[id_of(name).unwrap_or_else(|| panic!("{name}")) as usize];
            assert_eq!(b.grass, hex(&j["grass"]), "{name} grass");
            assert_eq!(b.foliage, hex(&j["foliage"]), "{name} foliage");
            assert_eq!(b.dry_foliage, hex(&j["dry_foliage"]), "{name} dry foliage");
            assert_eq!(b.water, hex(&j["water"]), "{name} water");
            let modifier = match j["grass_color_modifier"].as_str().unwrap() {
                "swamp" => GrassModifier::Swamp,
                "dark_forest" => GrassModifier::DarkForest,
                _ => GrassModifier::None,
            };
            assert_eq!(b.modifier, modifier, "{name} modifier");
        }
        // Every biome the game generates has its colours.
        for biome in Biome::ALL {
            assert_eq!(BIOMES[overworld(biome) as usize].name, biome.name());
        }
        for biome in [
            NetherBiome::NetherWastes,
            NetherBiome::SoulSandValley,
            NetherBiome::CrimsonForest,
            NetherBiome::WarpedForest,
            NetherBiome::BasaltDeltas,
        ] {
            assert_eq!(BIOMES[nether(biome) as usize].name, biome.name());
        }
    }

    /// The swamp's grass noise and the dark forest's average against values
    /// computed by the jar's `GrassColorModifier.modifyColor`.
    /// v1.7 Track 4: a pack's colour map read as `ColorMapColorUtil` reads
    /// it: a map whose pixel is its index gives each biome the index of its
    /// climate, except where the biome names its colour; Java's own maps
    /// give the game's colours back.
    #[test]
    fn colour_maps_sample_at_each_biomes_climate() {
        let index: Vec<u32> = (0..65536).collect();
        let colours = pack_colours([Some(&index), None, Some(&index[..256])]);
        let plains = id_of("plains").unwrap() as usize;
        // Plains: temperature 0.8, downfall 0.4: x = 0.2 · 255, y = (1 - 0.32) · 255.
        let x = ((1.0 - 0.8f64) * 255.0) as u32;
        let y = ((1.0 - 0.4f64 * 0.8) * 255.0) as u32;
        assert_eq!(colours[plains][0], Some((y << 8) | x));
        assert_eq!(colours[plains][1], None, "no foliage map");
        // A map too small for the lookup gives Java's default.
        assert_eq!(colours[plains][2], Some(COLORMAP_DEFAULTS[2]));
        // Badlands names its grass colour; its temperature 2 clamps to 1.
        let badlands = id_of("badlands").unwrap() as usize;
        assert_eq!(colours[badlands][0], None);
        let desert = id_of("desert").unwrap() as usize;
        assert_eq!(colours[desert][0], Some(255 << 8));
        assert_eq!(colormap_get(0.5, 1.0, &[], 7), 7);
        // Java's corners, from the fixture: each biome's colour is the
        // map's at its climate, so a map with those colours where the
        // biomes read it gives the game's colours.
        let fixture = fixture();
        let ice: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.4/ice_caves.json")).unwrap();
        for (i, b) in BIOMES.iter().enumerate() {
            let j = if b.name == "ice_caves" { &ice["biome"] } else { &fixture["biomes"][b.name] };
            let (t, d, explicit) = CLIMATE[i];
            assert_eq!((j["temperature"].as_f64(), j["downfall"].as_f64()), (Some(t), Some(d)), "{}", b.name);
            assert_eq!(explicit & 1 != 0, j["grass_override"] == true, "{}", b.name);
            assert_eq!(explicit & 2 != 0, j["foliage_override"] == true, "{}", b.name);
            assert_eq!(explicit & 4 != 0, j["dry_foliage_override"] == true, "{}", b.name);
        }
    }

    #[test]
    fn grass_modifiers_match_java() {
        let java = fixture();
        for case in java["grass_modifier_samples"].as_array().unwrap() {
            let (x, z) = (case["x"].as_i64().unwrap() as i32, case["z"].as_i64().unwrap() as i32);
            let modifier = match case["modifier"].as_str().unwrap() {
                "swamp" => GrassModifier::Swamp,
                _ => GrassModifier::DarkForest,
            };
            let base = hex(&case["base"]);
            assert_eq!(modify_grass(modifier, x, z, base), hex(&case["color"]), "{case}");
        }
    }

    /// `calculateBlockTint` sums of the jar's own blend at a few biome
    /// borders, against [`blend_at`] and the chunk's box sum.
    #[test]
    fn blends_at_borders_match_java() {
        let java = fixture();
        for case in java["blend_samples"].as_array().unwrap() {
            // A straight border: `west` for x < border, `east` from it.
            let west = id_of(case["west"].as_str().unwrap()).unwrap();
            let east = id_of(case["east"].as_str().unwrap()).unwrap();
            let border = case["border"].as_i64().unwrap() as i32;
            let kind = match case["kind"].as_str().unwrap() {
                "grass" => TintKind::Grass,
                "foliage" => TintKind::Foliage,
                "dry_foliage" => TintKind::DryFoliage,
                _ => TintKind::Water,
            };
            let radius = case["radius"].as_u64().unwrap() as u8;
            let id_at = |x: i32, _z: i32| Some(if x < border { west } else { east });
            for s in case["samples"].as_array().unwrap() {
                let (x, z) = (s["x"].as_i64().unwrap() as i32, s["z"].as_i64().unwrap() as i32);
                assert_eq!(blend_at(id_at, x, z, radius, kind), Some(hex(&s["color"])), "{case} at {x} {z}");
            }
        }
    }

    /// The capture poses of the Track 9 record: on seed 42, walking east
    /// from the nearest column of each biome, its first column of another
    /// biome (`POSE x z height first next`). Run with `--ignored
    /// --nocapture`.
    #[test]
    #[ignore = "prints capture poses"]
    fn border_poses() {
        use crate::world::terrain::Generator;
        let g = Generator::new(42);
        for a in [Biome::Swamp, Biome::Jungle, Biome::WarmOcean, Biome::DarkForest] {
            let Some(p) = g.nearest_biome(glam::IVec2::ZERO, a, 20_000) else { continue };
            if let Some(x) = (p.x..p.x + 2000).find(|&x| g.column(x, p.z).biome != a) {
                let c = g.column(x, p.z);
                println!("POSE {x} {} {} {} {}", p.z, c.height, a.name(), c.biome.name());
            }
        }
    }

    /// The art's reference colour tints to exactly Java's colour, and a
    /// texel keeps its brightness relative to the reference.
    #[test]
    fn tinted_art_takes_javas_colour() {
        for kind in TintKind::ALL {
            let swamp = colour(id_of("swamp").unwrap(), kind, 0, 0);
            let got = tinted(kind, swamp, rgb(kind.reference()));
            for (g, w) in got.iter().zip(rgb(swamp)) {
                assert!((g - w).abs() < 1e-6, "{kind:?}");
            }
            let half = tinted(kind, swamp, rgb(kind.reference()).map(|v| v / 2.0));
            for (g, w) in half.iter().zip(rgb(swamp)) {
                assert!((g - w / 2.0).abs() < 1e-6, "{kind:?}");
            }
        }
    }

    /// The chunk's box sums equal the per-column sum everywhere, across
    /// chunk-column edges, for every radius.
    #[test]
    fn chunk_blend_matches_per_column_blend() {
        let swamp = id_of("swamp").unwrap();
        let ids: [Option<ColumnIds>; 9] = std::array::from_fn(|i| {
            Some(Arc::new(std::array::from_fn(|c| {
                let (x, z) = ((i % 3) as i32 * 32 + (c % 32) as i32, (i / 3) as i32 * 32 + (c / 32) as i32);
                // A plains, desert and swamp patchwork crossing the edges.
                match ((x / 7) + (z / 11)) % 3 {
                    0 => id_of("plains").unwrap(),
                    1 => id_of("desert").unwrap(),
                    _ => swamp,
                }
            })))
        });
        let origin = (-64, 96);
        let id_at = |x: i32, z: i32| Some(id_in(&ids, x - origin.0, z - origin.1));
        for radius in 0..=7 {
            let mut tints = ChunkTints::new(&ids, origin, radius);
            for kind in TintKind::ALL {
                for (x, z) in [(0, 0), (31, 0), (0, 31), (31, 31), (5, 17), (16, 3)] {
                    assert_eq!(
                        tints.get(kind, x, z),
                        blend_at(id_at, origin.0 + x as i32, origin.1 + z as i32, radius, kind).unwrap(),
                        "radius {radius} {kind:?} at {x} {z}"
                    );
                }
            }
        }
    }
}
