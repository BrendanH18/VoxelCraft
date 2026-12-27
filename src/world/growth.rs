//! Things that grow and decay on their own, driven by Minecraft-style random
//! block ticks: wheat and nether wart ripen, saplings become trees, grass
//! spreads over lit dirt (and dies under cover), farmland gets wet near
//! water or dries back to dirt (`world::farmland`), leaves cut off from their
//! tree's logs fall away (`world::leaves`).

use glam::{DVec3, IVec3};

use super::World;
use super::block::Block;
use super::chunk::{CHUNK_BITS, CHUNK_SIZE_I};
use super::noise::splitmix64;
use super::random_ticks::{Ticking, marked};
use super::redstone_order::{ShapeUpdate, flags};
use crate::datapack::game_loot::Break;
use crate::inventory::Stack;
use crate::item::{Item, ToolKind};

/// Random block ticks per chunk per second: Minecraft's 3 per 16³ section
/// per game tick, so each block is picked about once every 68 seconds.
const TICKS_PER_SECTION: f64 = 60.0;

/// v1.0 gap Track 2h: where `BoneMealItem.addGrowthParticles` (level event
/// 1505) puts its happy-villager particles, by the block there after the
/// bone meal: `BonemealableBlock.getType` and `getParticlePos`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoneMealKind {
    /// `NEIGHBOR_SPREADER` (grass, nylium, netherrack, moss and pale moss):
    /// spread over the blocks above.
    Spreader,
    /// The water block (seagrass grows from it), spread from it.
    Water,
    /// `GROWER`: within its own cell.
    Grower,
    /// `GROWER` with its particles in the cell below (rooted dirt,
    /// mangrove leaves).
    GrowerBelow,
}

/// v1.0 gap Track 2h: the [`BoneMealKind`] of `b`, or none when Java's
/// block isn't a `BonemealableBlock` (no particles): air, full blocks such
/// as the logs a sapling became, the torchflower a crop grew into, and the
/// double plants (`DoublePlantBlock`: tall grass, large fern, tall
/// seagrass) short grass and seagrass become. Other plants and shaped
/// growers count as growers: the game reads the block's render kind
/// (crossed planes or a shape) in place of Java's class.
pub fn bone_meal_kind(b: Block) -> Option<BoneMealKind> {
    use super::block::RenderKind;
    use super::overworld_blocks as ob;
    if b == Block::GRASS
        || super::nether_biome_blocks::is_nylium(b)
        || b == Block::NETHERRACK
        || b == ob::MOSS_BLOCK
        || b == ob::PALE_MOSS_BLOCK
    {
        return Some(BoneMealKind::Spreader);
    }
    // v1.14 Track 2: seagrass or a coral in the cell came up in the water
    // that was there: bone meal turns old seagrass tall, and corals take none.
    let from_water = b == ob::SEAGRASS || ob::coral_of(b).is_some() || super::utilities::wall_fan_of(b).is_some();
    if b.is_water() && !super::bubble::is_column(b) || from_water {
        return Some(BoneMealKind::Water);
    }
    if b == ob::ROOTED_DIRT || b.base() == ob::MANGROVE_LEAVES {
        return Some(BoneMealKind::GrowerBelow);
    }
    let double_plant = (2049..=2052).contains(&b.0) || b == ob::TALL_SEAGRASS || b == ob::TALL_SEAGRASS_TOP;
    if b == Block::AIR || double_plant || b == super::sniffer_plants::TORCHFLOWER {
        return None;
    }
    // v1.14 Track 1: `FlowerBedBlock`, which has a model of its own.
    let bed = super::petals::state(b).is_some_and(|p| p.family != super::biome_plants::LEAF_LITTER);
    (bed || matches!(b.kind(), RenderKind::Cross | RenderKind::Shaped)).then_some(BoneMealKind::Grower)
}

/// One in this many random ticks ages nether wart (Java's rate).
const WART_GROWTH: u64 = 10;
/// One in this many random ticks grows a sapling into a tree.
const SAPLING_GROWTH: u64 = 7;

/// What a random tick does to a block, by the block alone (Java's
/// `isRandomlyTicking` and the block's `randomTick`). Most random ticks land
/// on blocks with no rule, so [`random_rule`] reads this from a table
/// instead of testing each rule in turn 30,000 times a tick.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RandomRule {
    None,
    Fire,
    Lava,
    Grass,
    Farmland,
    Sapling,
    Snow,
    /// v1.14 Track 2: `IceBlock.randomTick`.
    Ice,
    /// v1.14 Track 2: a leaf cut off from every log.
    Leaf,
    Cactus,
    Bamboo,
    GlowingOre,
    Cane,
    Eyeblossom,
    Copper,
    Statue,
    DriedGhast,
    ChorusFlower,
    Mushroom,
    NetherFlora,
    Flora,
    SnifferCrop,
    Crop,
    Stem,
    Wart,
    /// v0.16 Track H: hanging sulfur spikes grow (`SpeleothemBlock.randomTick`).
    Speleothem,
    /// v1.2 Track 8: `VineBlock.randomTick`, every vine state.
    Vine,
    /// v1.13 Track 1: a mod's block with `random_ticks`.
    Mod,
    /// v1.14 Track 5: `NetherPortalBlock.randomTick`.
    Portal,
}

/// The rule for `b`: fire and lava first, then the first matching growth rule.
fn classify_random_rule(b: Block) -> RandomRule {
    if b.fire_age().is_some() {
        RandomRule::Fire
    } else if b.is_lava() {
        RandomRule::Lava
    } else {
        growth_rule(b)
    }
}

/// The growth rules, in the order they are tried.
fn growth_rule(b: Block) -> RandomRule {
    use super::redstone_blocks::{Component, component};
    // v1.13 Track 1: a mod's block grows by no rule of the game's.
    if crate::mods::content::owns_state(b.0) {
        let ticks = crate::mods::content::block_type(b).is_some_and(|t| t.def.random_ticks);
        return if ticks { RandomRule::Mod } else { RandomRule::None };
    }
    match b {
        // v1.2 Track 8: a snowy grass block is still a `GrassBlock`.
        Block::GRASS | Block::SNOWY_GRASS => RandomRule::Grass,
        // `LeavesBlock.isRandomlyTicking`: at distance 7 and not persistent.
        b if let Some(kind) = super::growth_states::leaf(b) => {
            if kind == super::growth_states::Leaf::CutOff {
                RandomRule::Leaf
            } else {
                RandomRule::None
            }
        }
        b if super::growth_states::cactus_age(b).is_some() => RandomRule::Cactus,
        super::overworld_blocks::BAMBOO_SAPLING => RandomRule::Bamboo,
        // `BambooStalkBlock.isRandomlyTicking`: `stage=0`.
        b if let Some((_, _, stage)) = super::growth_states::bamboo(b) => {
            if stage == 0 {
                RandomRule::Bamboo
            } else {
                RandomRule::None
            }
        }
        Block::ICE => RandomRule::Ice,
        b if super::vines::is_vine(b) => RandomRule::Vine,
        // v1.2 Track 8: kelp and cave vine heads below age 25 only
        // (`GrowingPlantHeadBlock.isRandomlyTicking`); snowy mycelium.
        b if super::plant_ages::head(b).is_some() => {
            if super::plant_ages::ticks(b) {
                RandomRule::Flora
            } else {
                RandomRule::None
            }
        }
        super::snowy::SNOWY_MYCELIUM => RandomRule::Flora,
        b if super::farmland::is_farmland(b) => RandomRule::Farmland,
        b if b.is_sapling() => RandomRule::Sapling,
        b if super::overworld_blocks::snow_layers(b).is_some() => RandomRule::Snow,
        b if matches!(component(b), Some(Component::GlowingOre(_))) => RandomRule::GlowingOre,
        b if super::sugar_cane::is_cane(b) => RandomRule::Cane,
        super::eyeblossom::OPEN | super::eyeblossom::CLOSED => RandomRule::Eyeblossom,
        b if super::copper::ages(b) => RandomRule::Copper,
        b if super::copper_golem_statue::ages(b) => RandomRule::Statue,
        b if super::dried_ghast::owns(b.0) => RandomRule::DriedGhast,
        // `ChorusFlowerBlock.isRandomlyTicking`: below the dead age.
        b if super::end_blocks::flower_age(b).is_some_and(|a| a < super::end_blocks::DEAD_AGE) => {
            RandomRule::ChorusFlower
        }
        b if b.is_mushroom() => RandomRule::Mushroom,
        b if matches!(super::gen5_blocks::spike_of(b), Some((true, _, _))) => RandomRule::Speleothem,
        // v1.9 Track 2: every icicle ticks (`IcicleBlock.randomTick` melts
        // stalagmites too; only a run's start grows).
        b if super::ice_blocks::icicle_of(b).is_some() => RandomRule::Speleothem,
        b if (1600..=1687).contains(&b.0) => RandomRule::NetherFlora,
        b if (super::overworld_blocks::FIRST..=super::overworld_blocks::LAST).contains(&b.canonical().0)
            || (2150..=2157).contains(&b.0)
            || (2160..=2164).contains(&b.canonical().0) =>
        {
            RandomRule::Flora
        }
        b if super::sniffer_plants::owns(b.0) => RandomRule::SnifferCrop,
        b if b.as_crop().is_some() => RandomRule::Crop,
        b if super::crops::stem(b).is_some() => RandomRule::Stem,
        b if b.wart_age().is_some_and(|a| a < 3) => RandomRule::Wart,
        b if super::portal::is_portal(b) => RandomRule::Portal,
        _ => RandomRule::None,
    }
}

/// [`classify_random_rule`], from a table over every state id.
fn random_rule(b: Block) -> RandomRule {
    static RULES: std::sync::OnceLock<Box<[RandomRule]>> = std::sync::OnceLock::new();
    let rules = RULES.get_or_init(|| {
        crate::mods::content::seal();
        (0..super::block::STATE_CAPACITY as u16).map(|id| classify_random_rule(Block(id))).collect()
    });
    rules.get(b.0 as usize).copied().unwrap_or_else(|| classify_random_rule(b))
}

/// Whether random ticks may change `b` (Java's `isRandomlyTicking`).
pub(super) fn ticks_randomly(b: Block) -> bool {
    !matches!(random_rule(b), RandomRule::None)
}

/// The least corners of a chunk's 16³ sections, in the order of
/// [`super::random_ticks::section_of`].
const SECTIONS: [IVec3; 8] = [
    IVec3::new(0, 0, 0),
    IVec3::new(16, 0, 0),
    IVec3::new(0, 0, 16),
    IVec3::new(16, 0, 16),
    IVec3::new(0, 16, 0),
    IVec3::new(16, 16, 0),
    IVec3::new(0, 16, 16),
    IVec3::new(16, 16, 16),
];

impl World {
    pub(crate) fn roll(&mut self) -> u64 {
        splitmix64(&mut self.rng)
    }

    /// Uniform in `0..=n`, without a roll for 0 (fortune bonuses).
    pub(super) fn up_to(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.roll() % (n + 1) }
    }

    /// True with probability `1 / n`.
    pub(super) fn one_in(&mut self, n: u64) -> bool {
        self.roll().is_multiple_of(n)
    }

    /// v1.7 Track 2: the growth random's state, for a pack table's roll.
    pub(crate) fn rng_state(&self) -> u64 {
        self.rng
    }

    pub(crate) fn set_rng_state(&mut self, state: u64) {
        self.rng = state;
    }

    /// Queues what `block`, gone from `p`, drops: its usual item, plus
    /// Minecraft's chance drops (seeds from grass and ripe wheat, saplings
    /// and apples from leaves).
    ///
    /// Nothing breaks it here (melting, water, lost support, pistons), so
    /// snow layers, whose Java table needs an entity (`entity_properties`
    /// on `this`), drop nothing.
    pub fn spill_block(&mut self, p: IVec3, block: Block) {
        if self.pack_spill(p, block, Break::default()) {
            return;
        }
        if super::overworld_blocks::snow_layers(block.canonical()).is_some() {
            return;
        }
        self.spill_loot(p, block, crate::enchant::Enchants::NONE, false);
    }

    /// v1.7 Track 2: a data pack's `blocks/<id>` table in place of the
    /// built-in drops, when a pack replaces it; true when it did.
    pub(super) fn pack_spill(&mut self, p: IVec3, block: Block, how: Break) -> bool {
        if !self.tile_drops || !crate::datapack::game_loot::any_for(block) {
            return false;
        }
        let block = if block == super::redstone_blocks::MOVING {
            match self.moving_piston_drop(p) {
                Some(moved) => moved,
                None => return false,
            }
        } else {
            block
        };
        let Some(stacks) = self.pack_block_drops(p, block, how) else { return false };
        self.drops.extend(stacks.into_iter().map(|s| (p, s)));
        true
    }

    /// [`World::spill_block`] for a block mined with a tool enchanted with
    /// `tool`: silk touch drops the block itself, fortune adds to ore and
    /// crop drops (Java's loot tables).
    pub fn spill_with_item(&mut self, p: IVec3, block: Block, held: Option<Stack>) {
        self.spill_with_item_by(p, block, held, None);
    }

    /// [`World::spill_with_item`] for a block a player at `by` broke (the
    /// `this` entity of a pack table's context).
    pub fn spill_with_item_by(&mut self, p: IVec3, block: Block, held: Option<Stack>, by: Option<glam::DVec3>) {
        self.spill_mined_by(p, block, Break { tool: held, breaker: by, ..Default::default() });
    }

    pub(crate) fn spill_mined_by(&mut self, p: IVec3, block: Block, how: Break) {
        if self.pack_spill(p, block, how) {
            return;
        }
        let held = how.tool;
        let block = super::utilities::shattered(block.canonical(), held);
        if self.tile_drops
            && held.is_some_and(|s| s.item == Item::SHEARS)
            && let Some(stack) = Self::shear_loot(block)
        {
            self.drops.push((p, stack));
        } else {
            // `#cluster_max_harvestables`: the pickaxes.
            let pickaxe = held.and_then(|s| s.item.as_tool()).is_some_and(|(kind, _)| kind == ToolKind::Pickaxe);
            self.spill_loot(p, block, held.map_or(Default::default(), |s| s.active_enchants()), pickaxe);
        }
    }

    /// What Java's loot tables give `block` under `tool/can_shear` instead of
    /// the usual roll: the plant or leaf itself, and two for the tall grass,
    /// large fern and tall seagrass pools (`tests/fixtures/java/26.3/mining.json`).
    fn shear_loot(block: Block) -> Option<Stack> {
        if let Some(stack) = super::cave_blocks::sheared(block) {
            return Some(stack);
        }
        let count = if matches!(block.0, 1963 | 1964 | 2049..=2052) { 2 } else { 1 };
        let item = match block {
            Block::TALL_GRASS | Block::FERN | Block::DEAD_BUSH | Block::COBWEB => block.into(),
            b if b.is_leaves() => b.base().into(),
            b => super::nether_biome_blocks::sheared_drop(b)
                .or_else(|| super::overworld_blocks::sheared_drop(b))
                .or_else(|| super::biome_plants::sheared_drop(b))?,
        };
        Some(Stack::new(item, count))
    }

    pub fn spill_mined(&mut self, p: IVec3, block: Block, tool: crate::enchant::Enchants) {
        if self.pack_spill(p, block, Break::default()) {
            return;
        }
        self.spill_loot(p, block, tool, false);
    }

    /// [`World::spill_mined`]; `pickaxe` is whether the tool is one. v1.1
    /// Track 5: the drop takes the block entity's components its loot
    /// table copies ([`World::copy_kept_components`]).
    fn spill_loot(&mut self, p: IVec3, block: Block, tool: crate::enchant::Enchants, pickaxe: bool) {
        let start = self.drops.len();
        self.spill_loot_rolled(p, block, tool, pickaxe);
        let block =
            if block == super::redstone_blocks::MOVING { self.moving_piston_drop(p).unwrap_or(block) } else { block };
        self.copy_kept_components(p, block, start);
    }

    /// What a block of the mods' range drops without a loot table. One whose
    /// mod is missing gives an item that keeps its name.
    fn mod_block_drop(&self, p: IVec3, block: Block) -> Option<Stack> {
        use crate::mods::content::{block_type, define::Drops, saved};
        if let Some(name) = self.missing_block_name(p, block) {
            return Some(Stack::of_missing(saved::id_of_name(&name), 1));
        }
        let ty = block_type(block).filter(|t| t.def.drops == Drops::Itself)?;
        Some(Stack::new(ty.default_state(), 1))
    }

    fn spill_loot_rolled(&mut self, p: IVec3, block: Block, tool: crate::enchant::Enchants, pickaxe: bool) {
        if !self.tile_drops {
            return;
        }
        // v0.17 Track B: `MovingPistonBlock.getDrops` are its moved block's.
        let block = if block == super::redstone_blocks::MOVING {
            match self.moving_piston_drop(p) {
                Some(moved) => moved,
                None => return,
            }
        } else {
            block
        };
        // v1.13 Track 1: a mod's block. A loot table's drops came before
        // this ([`World::pack_spill`]).
        if crate::mods::content::owns_state(block.0) {
            self.drops.extend(self.mod_block_drop(p, block).map(|s| (p, s)));
            return;
        }
        if let Some(statue) = super::copper_golem_statue::decode(block) {
            self.drops.push((p, statue.item_stack(self.copper_golem_statue_name(p))));
            return;
        }
        // `copy_components` from the banner's block entity.
        if let Some(stack) = self.banner_drop(p, block) {
            self.drops.push((p, stack));
            return;
        }
        // v1.0 second gap round R5: a pot with its sides, or its sides once
        // cracked.
        if let Some(stacks) = self.pot_drops(p, block) {
            self.drops.extend(stacks.into_iter().map(|s| (p, s)));
            return;
        }
        // v0.16 Track B: the box with its contents (`copy_components`).
        if let Some(stack) = self.shulker_box_drop(p, block) {
            self.drops.push((p, stack));
            return;
        }
        if super::creaking::heart(block).is_some() {
            let silk = tool.has(crate::enchant::Enchantment::SilkTouch);
            let item = if silk { super::creaking::HEART } else { super::creaking::RESIN_CLUMP };
            let count = if silk {
                1
            } else {
                (1 + self.roll() % 3 + self.roll() % (u64::from(tool.level(crate::enchant::Enchantment::Fortune)) + 1))
                    .min(9) as u8
            };
            self.drops.push((p, Stack::new(item, count)));
            return;
        }
        if let Some((super::cave_blocks::Multiface::ResinClump, faces, _)) = super::cave_blocks::multiface_of(block) {
            self.drops.push((p, Stack::new(super::creaking::RESIN_CLUMP, faces.count_ones() as u8)));
            return;
        }
        // A waterlogged block drops what its dry original does.
        // v1.2 Track 8: an aged kelp or cave vine head drops as its age-0
        // state (cave vines with berries their glow berries).
        let block = super::plant_ages::plain(block.canonical());
        use crate::enchant::Enchantment;
        if tool.has(Enchantment::SilkTouch)
            && let Some(item) = crate::mining::silk_drop(block)
        {
            // Silk-touched snow keeps every layer, and eight are a snow
            // block; a double slab is two slabs.
            let stack = match super::overworld_blocks::snow_layers(block) {
                Some(8) => Stack::new(Block::SNOW, 1),
                layers => Stack::new(
                    item,
                    layers.unwrap_or(1) * double_slab_count(block) * super::cave_blocks::drop_count(block),
                ),
            };
            self.drops.push((p, stack));
            return;
        }
        let fortune = tool.level(Enchantment::Fortune) as u64;
        // `blocks/nether_gold_ore`: two to six nuggets, times Java's ore
        // bonus with Fortune.
        if block == super::gen5_blocks::NETHER_GOLD_ORE {
            let times = 1 + (self.roll() % (fortune + 2)).saturating_sub(1);
            let n = ((2 + self.roll() % 5) * times).min(64);
            self.drops.push((p, Stack::new(Item::GOLD_NUGGET, n as u8)));
            return;
        }
        let mut out = Vec::new();
        // Java's slab loot table: two for `type=double`; candles, one per
        // candle; a grown shelf mushroom, two.
        let count = double_slab_count(block)
            * super::colour_blocks::drop_count(block)
            * super::biome_plants::drop_count(block)
            * super::gen5_blocks::drop_count(block);
        out.extend(block.drop().map(|item| Stack::new(item, count)));
        out.extend(super::utilities::extra_drops(block));
        self.chorus_plant_drops(block, &mut out);
        self.crop_drops(block, fortune, &mut out);
        if (super::overworld_blocks::FIRST..=super::overworld_blocks::LAST).contains(&block.0)
            || super::overworld_blocks::snow_layers(block).is_some()
            || super::overworld_blocks::bud_facing(block).is_some()
        {
            self.overworld_drops(block, fortune, pickaxe, &mut out);
        }
        // A full composter also gives its bone meal.
        if super::composter::level(block) == Some(8) {
            out.push(Stack::new(Item::BONE_MEAL, 1));
        }
        // Leaves: one or two sticks, 2% of the time (more with fortune).
        if block.is_leaves() && self.loot_chance([0.02, 0.022_222_223, 0.025, 0.033_333_335][fortune.min(3) as usize]) {
            out.push(Stack::new(Item::STICK, (1 + self.roll() % 2) as u8));
        }
        match block.as_stone_ore() {
            // Java's ore bonus: the drop times 1 + max(0, rand(fortune + 2) - 1).
            Block::COAL_ORE
            | Block::IRON_ORE
            | Block::GOLD_ORE
            | Block::DIAMOND_ORE
            | Block::EMERALD_ORE
            | Block::QUARTZ_ORE
                if fortune > 0 =>
            {
                let times = 1 + (self.roll() % (fortune + 2)).saturating_sub(1) as u8;
                if let Some(s) = out.first_mut() {
                    s.count = times;
                }
            }
            b if b.as_crop() == Some((crate::world::block::Crop::Wheat, 7)) => {
                // One seed, plus three tries (and one more per fortune
                // level) at 4 in 7.
                let seeds = 1 + (0..3 + fortune).filter(|_| self.roll() % 7 < 4).count() as u8;
                out.push(Stack::new(Item::WHEAT_SEEDS, seeds));
            }
            b if matches!(
                b.as_crop(),
                Some((crate::world::block::Crop::Carrot | crate::world::block::Crop::Potato, 7))
            ) =>
            {
                // Java's crop bonus: one item, and a second pool's one more
                // plus three (plus fortune) tries at 4 in 7.
                let extra = 1 + (0..3 + fortune).filter(|_| self.roll() % 7 < 4).count() as u8;
                if let Some(stack) = out.first_mut() {
                    stack.count = stack.count.saturating_add(extra);
                }
                if b.as_crop().is_some_and(|(crop, _)| crop == crate::world::block::Crop::Potato) && self.one_in(50) {
                    out.push(Stack::new(Item::POISONOUS_POTATO, 1));
                }
            }
            // Ripe wart drops 2-4 in all, plus 0..fortune.
            b if b.wart_age() == Some(3) => {
                let n = 1 + self.roll() % 3 + self.up_to(fortune);
                out.push(Stack::new(Item::NETHER_WART, n as u8));
            }
            // A seed one time in eight, plus 0..2 per fortune level.
            Block::TALL_GRASS | Block::FERN if self.one_in(8) => {
                let n = 1 + self.up_to(2 * fortune);
                out.push(Stack::new(Item::WHEAT_SEEDS, n as u8))
            }
            // Copper: 2-5 raw copper, times Java's ore bonus.
            Block::COPPER_ORE => {
                let times = 1 + (self.roll() % (fortune + 2)).saturating_sub(1);
                let n = ((2 + self.roll() % 4) * times).min(64);
                out.push(Stack::new(Item::RAW_COPPER, n as u8));
            }
            // Redstone: 4-5, plus a uniform 0..=fortune (Java's uniform_bonus_count).
            Block::REDSTONE_ORE => {
                let n = (4 + self.roll() % 2 + self.up_to(fortune)).min(64);
                out.push(Stack::new(Item::REDSTONE, n as u8));
            }
            // Lapis: 4-9, times Java's ore bonus with fortune.
            Block::LAPIS_ORE => {
                let times = 1 + (self.roll() % (fortune + 2)).saturating_sub(1);
                let n = ((4 + self.roll() % 6) * times).min(64);
                out.push(Stack::new(Item::LAPIS_LAZULI, n as u8));
            }
            b if let Some((item, chance)) = super::nether_biome_blocks::vine_drop_chance(b, fortune as u8) => {
                if (self.roll() % 1_000_000) as f32 / 1_000_000.0 < chance {
                    out.push(Stack::new(item, 1));
                }
            }
            // Zero to two sticks.
            Block::DEAD_BUSH => {
                let n = self.roll() % 3;
                if n > 0 {
                    out.push(Stack::new(Item::STICK, n as u8));
                }
            }
            Block::CLAY => out.push(Stack::new(Item::CLAY_BALL, 3)),
            Block::SNOW => out.push(Stack::new(Item::SNOWBALL, 4)),
            Block::BOOKSHELF => out.push(Stack::new(Item::BOOK, 3)),
            // 2-4 dust, plus 0..fortune, at most 4.
            Block::GLOWSTONE => {
                let n = (2 + self.roll() % 3 + self.up_to(fortune)).min(4);
                out.push(Stack::new(Item::GLOWSTONE_DUST, n as u8));
            }
            // Gravel sometimes gives flint instead of itself (10%, 14%,
            // 25%, then always with fortune).
            Block::GILDED_BLACKSTONE if self.one_in([10, 7, 4, 1][fortune.min(3) as usize]) => {
                out = vec![Stack::new(Item::GOLD_NUGGET, (2 + self.roll() % 4) as u8)];
            }
            Block::GRAVEL if self.one_in([10, 7, 4, 1][fortune.min(3) as usize]) => {
                out = vec![Stack::new(Item::FLINT, 1)]
            }
            // The Overworld module's leaves roll their own drops above.
            b if b.is_leaves() && !(super::overworld_blocks::FIRST..=super::overworld_blocks::LAST).contains(&b.0) => {
                // Jungle leaves drop saplings less often, like Minecraft;
                // fortune raises both chances.
                let f = fortune.min(3) as usize;
                let odds = if b == Block::JUNGLE_LEAVES { [40, 36, 32, 24][f] } else { [20, 16, 12, 10][f] };
                if self.one_in(odds)
                    && let Some(wood) = b.wood()
                {
                    out.push(Stack::new(wood.sapling(), 1));
                }
                if block == Block::LEAVES && self.one_in([200, 180, 160, 120][f]) {
                    out.push(Stack::new(Item::APPLE, 1));
                }
            }
            _ => {}
        }
        self.drops.extend(out.into_iter().map(|s| (p, s)));
    }

    /// True with probability `p`, Java's `nextFloat() < p`.
    pub(super) fn loot_chance(&mut self, p: f32) -> bool {
        ((self.roll() >> 40) as f32 / (1u64 << 24) as f32) < p
    }

    /// Runs random block ticks in the chunks around `player`.
    pub fn tick_random(&mut self, dt: f64, player: DVec3) {
        self.tick_random_speed(dt, player, 3);
    }

    /// Random ticks at Java's `randomTickSpeed` (three by default).
    pub fn tick_random_speed(&mut self, dt: f64, player: DVec3, speed: u32) {
        self.tick_random_rules(dt, player, speed, true);
    }

    /// Random block ticks with Java's `doFireTick` controlling fire and lava
    /// ignition while crops and other blocks continue ticking.
    pub fn tick_random_rules(&mut self, dt: f64, player: DVec3, speed: u32, fire_tick: bool) {
        self.simulation_player(player);
        self.random_ticks += dt * TICKS_PER_SECTION * speed as f64 / 3.0;
        let n = self.random_ticks as u32;
        self.random_ticks -= n as f64;
        if n == 0 {
            return;
        }
        // A storage chunk contains eight Java 16³ sections. Tick only the
        // sections whose horizontal Java chunk is entity-ticking (v1.0 round
        // 2 R1; block-ticking before); the boundary may split a storage chunk
        // in half.
        let mut chunks: Vec<_> = match self.activity.block_columns() {
            // Only storage columns that reach the block-ticking border, not
            // every loaded chunk; the loop below passes over those that
            // aren't loaded.
            Some(bounds) => {
                let lo_y = self.generator.dimension.min_y() >> CHUNK_BITS;
                let hi_y = lo_y + self.generator.dimension.column_chunks();
                let mut keys = Vec::new();
                for (lo, hi) in bounds {
                    for x in lo.x..=hi.x {
                        for y in lo_y..hi_y {
                            keys.extend((lo.y..=hi.y).map(|z| IVec3::new(x, y, z)));
                        }
                    }
                }
                keys
            }
            None => self.chunks.keys().copied().collect(),
        };
        if !chunks.is_sorted_by_key(|p| (p.x, p.y, p.z)) {
            chunks.sort_unstable_by_key(|p| (p.x, p.y, p.z));
        }
        chunks.dedup();
        // Reading whole chunks is spread over the ticks after a world loads.
        // Until then every pick looks at its block.
        let mut to_read = 24;
        for cpos in chunks {
            let Some(slot) = self.chunks.get_mut(&cpos) else { continue };
            if slot.ticking == Ticking::Unknown {
                let uniform = slot.data.uniform().is_some();
                if uniform || to_read > 0 {
                    slot.ticking = Ticking::of(&slot.data);
                    to_read -= i32::from(!uniform);
                }
            }
            if slot.ticking == Ticking::Still {
                continue;
            }
            // v1.0 round 2 R1: `ChunkMap.forEachBlockTickingChunk` walks
            // `forEachEntityTickingChunk`: random ticks reach entity-ticking
            // chunks (level 31), not the block-ticking ring beyond them.
            let ticking =
                |sx: i32, sz: i32| self.activity.contains(cpos * CHUNK_SIZE_I + IVec3::new(sx * 16, 0, sz * 16), false);
            let ticking = [[ticking(0, 0), ticking(1, 0)], [ticking(0, 1), ticking(1, 1)]];
            if slot.ticking == Ticking::Picks {
                // Nothing in the chunk ticks: only its rolls count.
                let columns = ticking.as_flattened().iter().filter(|&&t| t).count() as u64;
                super::noise::splitmix64_skip(&mut self.rng, 2 * columns * u64::from(n));
                continue;
            }
            // The chunk's blocks, read here instead of through a map lookup
            // per random tick (v0.18 Track 10). Most picks are blocks with
            // no random rule; the others run as before. Every pick still
            // rolls, so the random sequence is unchanged.
            let mut slot = Some(&*slot);
            let mut rng = self.rng;
            for (section, corner) in SECTIONS.into_iter().enumerate() {
                if !ticking[corner.z as usize / 16][corner.x as usize / 16] {
                    continue;
                }
                let places = |slot: Option<&super::ChunkSlot>| slot.map_or(0, |s| s.ticking.section(section));
                let mut marks = places(slot);
                if marks == 0 {
                    super::noise::splitmix64_skip(&mut rng, u64::from(n));
                    continue;
                }
                for _ in 0..n {
                    let r = splitmix64(&mut rng);
                    let l = IVec3::new((r & 15) as i32, (r >> 4 & 15) as i32, (r >> 8 & 15) as i32);
                    let c = corner + l;
                    let (x, y, z) = (c.x as usize, c.y as usize, c.z as usize);
                    if !marked(marks, x, y, z) || slot.is_none_or(|s| !ticks_randomly(s.data.get(x, y, z))) {
                        continue;
                    }
                    self.rng = rng;
                    self.random_tick_rules(cpos * CHUNK_SIZE_I + c, fire_tick);
                    rng = self.rng;
                    // The rule may have put something to tick in a section
                    // still to come, or changed this one.
                    slot = self.chunks.get(&cpos);
                    marks = places(slot);
                }
            }
            self.rng = rng;
        }
    }

    pub(super) fn random_tick(&mut self, p: IVec3) {
        self.random_tick_rules(p, true);
    }

    fn random_tick_rules(&mut self, p: IVec3, fire_tick: bool) {
        let Some(b) = self.get_block(p) else { return };
        match random_rule(b) {
            // v1.13 Track 1: the mod hears of it (`block.random_tick`).
            RandomRule::Mod => crate::mods::content::random_tick(self, p, b),
            RandomRule::None => {}
            RandomRule::Fire => {
                if fire_tick && self.fire_may_spread(p) {
                    self.tick_fire_block(p, b.fire_age().unwrap())
                }
            }
            RandomRule::Lava => {
                if fire_tick && self.fire_may_spread(p) {
                    self.tick_lava_fire(p)
                }
            }
            RandomRule::Grass => self.tick_grass(p),
            RandomRule::Farmland => self.tick_farmland(p, b),
            RandomRule::Sapling => {
                if self.grows_here(p) && self.one_in(SAPLING_GROWTH) {
                    self.advance_tree(p);
                }
            }
            // `SnowLayerBlock.randomTick`: block light above 11 melts it
            // (`dropResources` without an entity: no snowballs).
            RandomRule::Snow => {
                self.settle_light_at(p);
                if self.block_light(p) > 11 {
                    self.spill_block(p, b);
                    self.edit(p, Block::AIR, true);
                }
            }
            // `IceBlock.randomTick`: block light above 11 less its own
            // dampening melts it.
            RandomRule::Ice => {
                self.settle_light_at(p);
                if self.block_light(p) > 11 - super::frosted_ice::LIGHT_DAMPENING {
                    self.melt_ice(p);
                }
            }
            RandomRule::Leaf => self.tick_leaf(p, b),
            RandomRule::Cactus => self.tick_cactus(p, b),
            RandomRule::Bamboo => self.tick_bamboo(p, b),
            // `RedStoneOreBlock.randomTick`: a lit ore goes dark.
            RandomRule::GlowingOre => self.extinguish_ore(p, b),
            RandomRule::Portal => self.tick_portal(p),
            RandomRule::Cane => self.tick_cane(p, b),
            RandomRule::Eyeblossom => {
                // R16b: a random tick's change plays the long switch sound.
                if self.tick_eyeblossom(p, b) {
                    let cue = if b == super::eyeblossom::CLOSED {
                        crate::event_cues::Cue::EyeblossomOpenLong
                    } else {
                        crate::event_cues::Cue::EyeblossomCloseLong
                    };
                    self.cue_sound(p.as_dvec3() + glam::DVec3::splat(0.5), cue);
                }
            }
            RandomRule::Copper => self.tick_copper(p, b),
            RandomRule::Statue => self.tick_copper_golem_statue(p, b),
            RandomRule::DriedGhast => self.dried_ghast_random_tick(p, b),
            RandomRule::ChorusFlower => self.chorus_flower_random_tick(p),
            RandomRule::Mushroom => self.tick_mushroom(p, b),
            RandomRule::Speleothem => self.speleothem_random_tick(p, b),
            RandomRule::Vine => self.tick_vine(p, b),
            RandomRule::NetherFlora => self.tick_nether_flora(p, b),
            RandomRule::Flora => {
                self.utilities_random_tick(p, b);
                self.tick_overworld_flora(p, b);
            }
            RandomRule::SnifferCrop => self.tick_sniffer_crop(p, b),
            RandomRule::Crop => self.tick_crop(p, b),
            RandomRule::Stem => self.tick_stem(p, b),
            // Java: one in ten random ticks, whatever the light.
            RandomRule::Wart => {
                if self.one_in(WART_GROWTH) {
                    self.edit(p, Block::nether_wart(b.wart_age().unwrap() + 1), false);
                }
            }
        }
    }

    /// `updateShape` of cactus, dirt paths, bamboo, growing plants, tall seagrass and attached stems.
    /// Returns whether this block handles the update here.
    pub(super) fn growth_shape_update(&mut self, p: IVec3, b: Block, update: ShapeUpdate) -> bool {
        use super::crops::{stem, stem_block};
        use super::growth_states::{bamboo, cactus_age};
        use super::overworld_blocks::{TALL_SEAGRASS, TALL_SEAGRASS_TOP};
        let ShapeUpdate { toward, neighbor, flags, limit } = update;
        if cactus_age(b).is_some() {
            if !self.cactus_survives(p) {
                self.schedule_redstone(p, 1, 0);
            }
        } else if b == Block::DIRT_PATH {
            if toward == IVec3::Y && !self.path_survives(p) {
                self.schedule_redstone(p, 1, 0);
            }
        } else if b == super::overworld_blocks::BAMBOO_SAPLING || bamboo(b).is_some() {
            if toward == IVec3::Y
                && let Some(next) = self.bamboo_shape_update(p, b)
            {
                self.set_block_limited(p, next, flags & !flags::UPDATE_SUPPRESS_DROPS, limit);
            }
        } else if let Some(plant) = super::growing_plant::Plant::of(b) {
            self.growing_plant_shape_update(p, b, plant, update);
        } else if matches!(b, TALL_SEAGRASS | TALL_SEAGRASS_TOP) {
            // DoublePlantBlock.updateShape checks the partner only on a
            // change from its side. Bone meal writes the lower half first.
            let (side, partner) =
                if b == TALL_SEAGRASS { (IVec3::Y, TALL_SEAGRASS_TOP) } else { (IVec3::NEG_Y, TALL_SEAGRASS) };
            let split = toward == side && neighbor.or_else(|| self.get_block(p + side)).is_some_and(|n| n != partner);
            let uprooted = b == TALL_SEAGRASS
                && toward == IVec3::NEG_Y
                && self.support_block(p - IVec3::Y).is_some_and(|below| !super::plant_soils::stands_on(b, below));
            if split || uprooted {
                // Level.destroyBlock keeps the water and the shape chain's
                // remaining update limit. Only the mined half gets a tool.
                self.spill_block(p, b);
                if self.set_block_limited(p, Block::WATER, flags::UPDATE_ALL, limit) {
                    self.post_destroyed(p, b);
                    self.destroy_effects(p, b);
                }
            }
        } else if let Some((fruit, _, Some(facing))) = stem(b) {
            // AttachedStemBlock checks the state sent from its fruit side.
            // A piston clears the fruit silently, then its moving block
            // sends the update that turns the stem back to age seven.
            if toward == facing.offset()
                && neighbor.or_else(|| self.get_block(p + toward)).is_some_and(|n| n != fruit.block())
            {
                self.set_block_limited(p, stem_block(fruit, 7), flags & !flags::UPDATE_SUPPRESS_DROPS, limit);
            }
        } else {
            return false;
        }
        true
    }

    /// Brightness for growth rules on the gameplay light arrays (block light
    /// and propagated skylight), not the heightmap. `darkened` selects Java's
    /// `getMaxLocalRawBrightness(p)`, which subtracts the time-of-day and
    /// weather `skyDarken`; otherwise `getRawBrightness(p, 0)`, the stored
    /// skylight at any hour. Where skylight is not exact yet (a partly loaded
    /// border) only block light counts.
    ///
    /// v1.0 Track 2 (owner, 2026-11-25: bound it): queued light work is
    /// resolved first only when it could change the light here
    /// ([`World::settle_light_at`]), so a growth check no longer pays for
    /// the light of chunks streaming in far away, and still reads exactly
    /// the settled light.
    pub(super) fn growth_light(&mut self, p: IVec3, darkened: bool) -> u8 {
        self.settle_light_at(p);
        let darken = if darkened { self.sky_darken() } else { 0 };
        self.raw_brightness(p, darken).unwrap_or_else(|| self.block_light(p))
    }

    /// Java `CropBlock.randomTick`: `getRawBrightness(pos, 0) >= 9` in the
    /// crop's cell, so open sky counts at night too. `SaplingBlock.randomTick`
    /// instead samples `getMaxLocalRawBrightness(pos.above())`, which night
    /// and storms darken.
    fn grows_here(&mut self, p: IVec3) -> bool {
        if self.get_block(p).is_some_and(Block::is_sapling) {
            self.growth_light(p + IVec3::Y, true) >= 9
        } else {
            self.growth_light(p, false) >= 9
        }
    }

    /// Whether a grass-like block under `above` survives: Java's
    /// `SpreadingSnowyBlock.canStayAlive` (a full fluid kills it; otherwise
    /// the block above must not dampen light completely).
    fn spreader_stays(&self, above: Option<Block>) -> bool {
        above.is_none_or(|a| a.light_opacity() < 15 && !a.is_fluid())
    }

    /// Java `SpreadingSnowyBlock.randomTick` for grass and mycelium: it dies
    /// to dirt when covered; otherwise, if `getMaxLocalRawBrightness(above)`
    /// is at least 9, four attempts pick a cell in x/z -1..=1 and y -3..=1
    /// and turn dirt there into `spread` when it could stay alive and has no
    /// water above.
    pub(super) fn tick_spreader(&mut self, p: IVec3, spread: Block) {
        if !self.spreader_stays(self.get_block(p + IVec3::Y)) {
            self.edit(p, Block::DIRT, false);
            return;
        }
        if self.growth_light(p + IVec3::Y, true) < 9 {
            return;
        }
        for _ in 0..4 {
            let r = self.roll();
            let q = p + IVec3::new((r % 3) as i32 - 1, (r / 3 % 5) as i32 - 3, (r / 15 % 3) as i32 - 1);
            let above = self.get_block(q + IVec3::Y);
            if self.get_block(q) == Some(Block::DIRT)
                && self.spreader_stays(above)
                && !above.is_some_and(Block::is_water)
            {
                // v1.2 Track 8: snowy under `#snow`
                // (`setValue(SNOWY, isSnowySetting(above))`).
                let snowy = above.is_some_and(super::snowy::snow_above);
                self.edit(q, super::snowy::with_snowy(spread, snowy), false);
            }
        }
    }

    /// Grass spreads like Java's `SpreadingSnowyBlock` (see [`World::tick_spreader`]).
    fn tick_grass(&mut self, p: IVec3) {
        self.tick_spreader(p, Block::GRASS);
    }

    /// Java's `SaplingBlock.advanceTree`: a stage-0 sapling becomes stage 1,
    /// and a stage-1 sapling grows its tree. Returns whether a tree grew.
    pub fn advance_tree(&mut self, p: IVec3) -> bool {
        let Some(sapling) = self.get_block(p) else { return false };
        if let Some(next) = super::overworld_blocks::sapling_stage_one(sapling) {
            self.edit(p, next, false);
            return false;
        }
        self.grow_tree(p)
    }

    /// Grows the sapling at `p` into a tree: Java's `TreeGrower.growTree`
    /// with its configured features (v1.0 second gap round R7c,
    /// [`super::java_growth`]). Returns whether it grew.
    pub fn grow_tree(&mut self, p: IVec3) -> bool {
        self.grow_java_tree(p)
    }

    /// Bone meal on the block at `p`: crops grow 2-5 stages, saplings have a
    /// 45% chance to grow, and grass sprouts grass and flowers around.
    /// Returns whether the bone meal was used.
    /// v1.0 gap Track 2h: bone meal used at `p` by anyone (a player, a
    /// dispenser, a farmer's `UseBonemeal`): [`World::apply_bone_meal`],
    /// then level event 1505 when it grew something: the happy-villager
    /// particles and the bone meal sound (queued for the game).
    pub fn use_bone_meal(&mut self, p: IVec3) -> bool {
        if !self.apply_bone_meal(p) {
            return false;
        }
        self.bone_meal_effect(p);
        true
    }

    /// Level event 1505 for bone meal used at `p`.
    pub(super) fn bone_meal_effect(&mut self, p: IVec3) {
        // The event goes out before the change does, so the particles are
        // the old block's. One that is now a block without any (a tree's log,
        // a double plant) had them in its own cell.
        let bone_meal = self.get_block(p).is_some_and(|b| bone_meal_kind(b).is_some());
        self.particles.push(crate::particles::Request::Growth { cell: p, count: 15, bone_meal });
        if self.bone_meal_sounds.len() < 256 {
            self.bone_meal_sounds.push(p);
        }
    }

    /// v1.0 gap Track 2h: where bone meal was used since the last call
    /// (level event 1505's `BONE_MEAL_USE`).
    pub fn take_bone_meal_sounds(&mut self) -> Vec<IVec3> {
        std::mem::take(&mut self.bone_meal_sounds)
    }

    pub fn apply_bone_meal(&mut self, p: IVec3) -> bool {
        let Some(b) = self.get_block(p) else { return false };
        // R7c: `MushroomBlock` grows its huge mushroom (Java's feature).
        if b == Block::RED_MUSHROOM || b == Block::BROWN_MUSHROOM {
            return self.mushroom_bone_meal(p, b);
        }
        // v1.14 Track 2: grass, moss and what spreads or grows taller.
        if let Some(used) = self.spreading_bone_meal(p, b) {
            return used;
        }
        if let Some(used) = self.sniffer_bone_meal(p, b) {
            return used;
        }
        if let Some(used) = self.stem_bone_meal(p, b) {
            return used;
        }
        if let Some(used) = self.nether_bone_meal(p, b) {
            return used;
        }
        if let Some(used) = self.overworld_bone_meal(p, b) {
            return used;
        }
        if let Some(used) = self.cave_bone_meal(p, b) {
            return used;
        }
        if let Some(used) = self.plant_bone_meal(p, b) {
            return used;
        }
        // v0.16 Track D: `ShelfMushroomBlock.performBonemeal` grows a young
        // shelf mushroom (age 0) to age 1, every time.
        if let Some((facing, age)) = super::gen5_blocks::shelf_of(b) {
            if age == 0 {
                self.edit(p, super::gen5_blocks::shelf_mushroom(facing, 1), true);
                return true;
            }
            return false;
        }
        match b {
            b if b.as_crop().is_some_and(|(crop, age)| age < crop.max_age()) => {
                let (crop, stage) = b.as_crop().unwrap();
                let increase = 2 + (self.roll() % 4) as u8;
                let increase = if crop == super::block::Crop::Beetroot { increase / 3 } else { increase };
                let stage = (stage + increase).min(crop.max_age());
                self.edit(p, Block::crop(crop, stage), true);
                true
            }
            // Java's `SaplingBlock.isValidBonemealTarget` is `TreeGrower.canGrow`:
            // a dark or pale oak sapling outside a 2x2 keeps the bone meal.
            b if b.is_sapling() => {
                if !self.sapling_bone_meal_target(p, b) {
                    return false;
                }
                if self.roll() % 100 < 45 {
                    self.advance_tree(p);
                }
                true
            }
            _ => false,
        }
    }
}

/// Items a slab's loot table gives per drop: two for a double slab.
fn double_slab_count(block: Block) -> u8 {
    if super::slab_stair_states::slab_type(block) == Some(super::slab_stair_states::SlabType::Double) { 2 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::ChunkData;
    use crate::world::terrain::Generator;
    use std::sync::Arc;

    /// Skipping rolls leaves the sequence where rolling would, and the
    /// sections are walked in the order their maps are kept.
    #[test]
    fn skipped_rolls_keep_the_random_sequence() {
        for (i, c) in SECTIONS.into_iter().enumerate() {
            assert_eq!(crate::world::random_ticks::section_of(c.x as usize, c.y as usize, c.z as usize), i);
        }
        let (mut rolled, mut skipped) = (77u64, 77u64);
        for _ in 0..13 {
            splitmix64(&mut rolled);
        }
        crate::world::noise::splitmix64_skip(&mut skipped, 13);
        assert_eq!(rolled, skipped);
    }

    #[test]
    fn the_random_rule_table_keeps_the_order_the_rules_were_tried_in() {
        let mut glowing = Vec::new();
        for id in 0..crate::world::block::STATE_CAPACITY as u16 {
            let b = Block(id);
            assert_eq!(random_rule(b), classify_random_rule(b), "state {id}");
            // Fire and lava were tried first and, when the fire tick was off
            // or spreading was out of range, fell through to the growth
            // rules. None of those may match them, or the table changed that.
            if b.fire_age().is_some() || b.is_lava() {
                assert_eq!(growth_rule(b), RandomRule::None, "state {id}");
            }
            if random_rule(b) == RandomRule::GlowingOre {
                glowing.push(id);
            }
        }
        assert_eq!(glowing, [1435, 1436], "lit redstone ore and its deepslate twin");
        for (b, rule) in [
            (Block::AIR, RandomRule::None),
            (Block::STONE, RandomRule::None),
            (Block::GRASS, RandomRule::Grass),
            (Block::WET_FARMLAND, RandomRule::Farmland),
            (Block::SUGAR_CANE, RandomRule::Cane),
            (super::super::sugar_cane::cane(15), RandomRule::Cane),
            (Block(165), RandomRule::Fire),
            (Block(37), RandomRule::Lava),
            (Block::nether_wart(0), RandomRule::Wart),
            (Block::nether_wart(3), RandomRule::None),
            (Block::ICE, RandomRule::Ice),
            (Block::LEAVES, RandomRule::None),
            (Block::CACTUS, RandomRule::Cactus),
            (super::super::growth_states::cactus(15), RandomRule::Cactus),
            (super::super::growth_states::bamboo_state(1, 2, 0), RandomRule::Bamboo),
            (super::super::growth_states::bamboo_state(1, 2, 1), RandomRule::None),
        ] {
            assert_eq!(random_rule(b), rule, "{b:?}");
        }
        // Ids past the registry are classified directly.
        assert_eq!(random_rule(Block(u16::MAX)), classify_random_rule(Block(u16::MAX)));
    }

    #[test]
    fn ripe_potatoes_can_drop_a_poisonous_one() {
        let mut world = World::new_headless(Arc::new(Generator::new(11)), Default::default(), 2);
        let mut poison = 0;
        for _ in 0..400 {
            world.drops.clear();
            world.spill_block(IVec3::ZERO, Block::crop(crate::world::block::Crop::Potato, 7));
            let potatoes = world.drops.iter().find(|(_, s)| s.item == Item::POTATO).map(|(_, s)| s.count).unwrap();
            assert!((2..=5).contains(&potatoes), "one, plus one and three 4-in-7 tries: {potatoes}");
            if world.drops.iter().any(|(_, s)| s.item == Item::POISONOUS_POTATO) {
                poison += 1;
            }
        }
        assert!((1..30).contains(&poison), "about 2% of 400, got {poison}");
    }

    #[test]
    fn snow_drops_four_snowballs_unless_silk_touched() {
        let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        world.spill_block(IVec3::ZERO, Block::SNOW);
        assert_eq!(world.drops, vec![(IVec3::ZERO, Stack::new(Item::SNOWBALL, 4))]);
        world.drops.clear();
        let silk = crate::enchant::Enchants::NONE.with(crate::enchant::Enchantment::SilkTouch, 1);
        world.spill_mined(IVec3::ZERO, Block::SNOW, silk);
        assert_eq!(world.drops, vec![(IVec3::ZERO, Stack::new(Block::SNOW, 1))]);
    }

    #[test]
    fn gilded_blackstone_fortune_and_silk_follow_java() {
        let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        let silk = crate::enchant::Enchants::NONE.with(crate::enchant::Enchantment::SilkTouch, 1);
        world.spill_mined(IVec3::ZERO, Block::GILDED_BLACKSTONE, silk);
        assert_eq!(world.drops.pop().unwrap().1, Stack::new(Block::GILDED_BLACKSTONE, 1));
        let fortune = crate::enchant::Enchants::NONE.with(crate::enchant::Enchantment::Fortune, 3);
        for _ in 0..100 {
            world.spill_mined(IVec3::ZERO, Block::GILDED_BLACKSTONE, fortune);
        }
        assert!(world.drops.iter().all(|(_, s)| s.item == Item::GOLD_NUGGET && (2..=5).contains(&s.count)));
        world.drops.clear();
        for _ in 0..10000 {
            world.spill_block(IVec3::ZERO, Block::GILDED_BLACKSTONE);
        }
        let nuggets = world.drops.iter().filter(|(_, s)| s.item == Item::GOLD_NUGGET).count();
        assert!((850..1150).contains(&nuggets), "10 percent chance, got {nuggets}");
    }

    #[test]
    fn silk_touch_gravel_never_drops_flint() {
        let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        let silk = crate::enchant::Enchants::NONE.with(crate::enchant::Enchantment::SilkTouch, 1);
        for _ in 0..100 {
            world.spill_mined(IVec3::ZERO, Block::GRAVEL, silk);
        }
        assert_eq!(world.drops, vec![(IVec3::ZERO, Stack::new(Block::GRAVEL, 1)); 100]);
    }

    #[test]
    fn disabled_tile_drops_suppresses_block_loot() {
        let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        world.set_tile_drops(false);
        world.spill_block(IVec3::ZERO, Block::STONE);
        assert!(world.drops.is_empty());
    }

    #[test]
    fn random_ticks_include_distant_agents_without_accelerating_overlaps() {
        fn world(others: &[DVec3]) -> World {
            let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
            for x in [0, 10, 100] {
                let mut data = ChunkData::Uniform(Block::STONE);
                data.set(0, 0, 0, Block::AIR); // Non-uniform, with no random-tick side effects.
                world.insert_chunk(IVec3::new(x, 4, 0), Arc::new(data), false);
            }
            let host = DVec3::new(1.0, 150.0, 1.0);
            world.set_simulation_players(std::iter::once(host).chain(others.iter().copied()));
            world
        }
        // Storage chunk x = 10 starts at block 320, beyond the host's simulation distance.
        let far = DVec3::new(330.0, 150.0, 5.0);
        let mut host_only = world(&[]);
        let mut union = world(&[far]);
        let mut overlapping = world(&[DVec3::new(20.0, 150.0, 3.0), far, far, far + DVec3::X * 4.0]);
        for w in [&mut host_only, &mut union, &mut overlapping] {
            w.tick_random(crate::simulation::TICK_SECONDS, DVec3::new(1.0, 150.0, 1.0));
        }
        assert_ne!(host_only.rng, union.rng, "distant agents must get random ticks");
        assert_eq!(union.rng, overlapping.rng, "overlapping regions must tick once");
    }

    /// Three by three lit flat columns (stone to y 63) with the player-modified
    /// chunks the gameplay light arrays need, optionally under a stone roof
    /// wide enough that its centre is more than six steps from open sky.
    fn growth_world(roofed: bool) -> World {
        let mut world = crate::world::lighting::flat_test_world(
            (-1..=1).flat_map(|x| (-1..=1).map(move |z| glam::IVec2::new(x, z))),
            63,
        );
        if roofed {
            for x in 4..=28 {
                for z in 4..=28 {
                    world.set_block(IVec3::new(x, 67, z), Block::STONE);
                }
            }
        }
        world.update_block_light();
        world
    }

    #[test]
    fn level_one_sources_neither_grow_adjacent_crops_nor_prevent_mushroom_spread() {
        let mut world = growth_world(true);
        let p = IVec3::new(16, 64, 16);
        let crop = p + IVec3::X;
        let target = p - IVec3::X;
        world.set_block(crop - IVec3::Y, Block::WET_FARMLAND);
        world.set_block(crop, Block::wheat(0));
        for source in [Block::BROWN_MUSHROOM, Block::BREWING_STAND] {
            world.set_block(p, source);
            assert!(!world.grows_here(crop));
            assert!(world.mushroom_can_spread_to(target));
            assert_eq!(world.block_light(p), 1);
            assert_eq!(world.block_light(crop), 0);
            assert_eq!(world.block_light(target), 0);
        }
        world.set_block(p, Block::GLOWSTONE);
        assert!(world.grows_here(crop));
        assert!(!world.mushroom_can_spread_to(target));
    }

    #[test]
    fn covered_crops_need_nine_block_light_and_saplings_sample_above() {
        let mut world = growth_world(true);
        let crop = IVec3::new(16, 64, 16);
        world.set_block(crop - IVec3::Y, Block::WET_FARMLAND);
        world.set_block(crop, Block::wheat(0));
        world.update_block_light();
        assert!(world.sky_light(crop).unwrap() < 9, "{:?}", world.sky_light(crop));
        assert!(!world.grows_here(crop));
        let near = crop - IVec3::X * 5;
        let far = crop - IVec3::X * 6;
        for p in [near, far] {
            world.set_block(p - IVec3::Y, Block::STONE);
        }
        world.set_block(far, Block::TORCH);
        assert_eq!(world.block_light(crop), 8);
        for _ in 0..100 {
            world.random_tick(crop);
        }
        assert_eq!(world.get_block(crop), Some(Block::wheat(0)));
        world.set_block(far, Block::AIR);
        world.set_block(near, Block::TORCH);
        assert_eq!(world.block_light(crop), 9);
        assert!(world.grows_here(crop));
        for _ in 0..200 {
            world.random_tick(crop);
        }
        assert_eq!(world.get_block(crop), Some(Block::wheat(7)));
        world.set_block(crop - IVec3::Y, Block::DIRT);
        world.set_block(crop, Block::OAK_SAPLING);
        assert_eq!(world.block_light(crop + IVec3::Y), 8);
        assert!(!world.grows_here(crop), "saplings require nine in the cell above");
        world.set_block(near + IVec3::Y, Block::GLOWSTONE);
        assert!(world.grows_here(crop));
        assert!(world.mesh_uploads.is_empty());
    }

    #[test]
    fn crops_read_stored_skylight_at_night_and_saplings_the_darkened_value() {
        // Java: CropBlock uses getRawBrightness(pos, 0) (no time of day) while
        // SaplingBlock uses getMaxLocalRawBrightness(pos.above()), which
        // subtracts skyDarken (11 at midnight, 5 on a clear dusk).
        let mut world = growth_world(false);
        let crop = IVec3::new(16, 64, 16);
        world.set_block(crop - IVec3::Y, Block::WET_FARMLAND);
        world.set_block(crop, Block::wheat(0));
        world.update_block_light();
        assert_eq!(world.sky_light(crop), Some(15));
        world.set_redstone_daylight(0.75, 11, 0.0);
        assert!(world.grows_here(crop), "wheat grows under a night sky");
        world.set_block(crop - IVec3::Y, Block::DIRT);
        world.set_block(crop, Block::OAK_SAPLING);
        assert!(!world.grows_here(crop), "15 - 11 = 4 darkens the sapling's sample");
        world.set_redstone_daylight(0.52, 6, 0.0);
        assert!(world.grows_here(crop), "15 - 6 = 9 is enough");
        world.set_redstone_daylight(0.55, 7, 0.0);
        assert!(!world.grows_here(crop));
        // A lamp beside it counts at any hour.
        world.set_block(crop + IVec3::new(1, 1, 0), Block::GLOWSTONE);
        assert!(world.grows_here(crop));
    }

    #[test]
    fn berries_and_bamboo_test_the_cell_above_with_stored_skylight() {
        let mut world = growth_world(true);
        let bush = IVec3::new(16, 64, 16);
        world.set_block(bush - IVec3::Y, Block::DIRT);
        world.update_block_light();
        assert!(!world.lit_enough(bush + IVec3::Y), "dark under the wide roof");
        let mut open = growth_world(false);
        open.update_block_light();
        assert!(open.lit_enough(bush + IVec3::Y));
        open.set_redstone_daylight(0.75, 11, 0.0);
        assert!(open.lit_enough(bush + IVec3::Y), "stored skylight, no night darkening");
    }

    #[test]
    fn grass_spreads_only_with_brightness_nine_above_and_dies_when_covered() {
        // Java SpreadingSnowyBlock.randomTick: getMaxLocalRawBrightness(above) >= 9
        // (skyDarken applies) before four spread attempts at dirt; a
        // light-opaque block above turns it to dirt.
        let spread = |darken: u8, roofed: bool| {
            let mut world = growth_world(roofed);
            let grass = IVec3::new(16, 63, 16);
            world.set_block(grass, Block::GRASS);
            for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
                world.set_block(grass + d, Block::DIRT);
            }
            world.update_block_light();
            world.set_redstone_daylight(0.5, darken, 0.0);
            for _ in 0..600 {
                world.random_tick(grass);
            }
            let n = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z]
                .into_iter()
                .filter(|&d| world.get_block(grass + d) == Some(Block::GRASS))
                .count();
            (n, world.get_block(grass))
        };
        assert_eq!(spread(0, false), (4, Some(Block::GRASS)), "day spreads");
        assert_eq!(spread(11, false), (0, Some(Block::GRASS)), "15 - 11 < 9: night does not");
        assert_eq!(spread(0, true), (0, Some(Block::GRASS)), "dark under a roof, but not covered");
        let mut world = growth_world(false);
        let grass = IVec3::new(16, 63, 16);
        world.set_block(grass, Block::GRASS);
        world.set_block(grass + IVec3::Y, Block::STONE);
        world.random_tick(grass);
        assert_eq!(world.get_block(grass), Some(Block::DIRT));
    }

    /// A flat grass field, and a 2x2 of `sapling` growing on it.
    fn sapling_square(sapling: Block) -> (World, IVec3) {
        let mut world = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
        for y in world.generator.dimension.chunk_rows() {
            for (x, z) in [(0, 0), (-1, 0), (0, -1), (-1, -1)] {
                world.insert_chunk(IVec3::new(x, y, z), Arc::new(ChunkData::Uniform(Block::AIR)), false);
            }
        }
        let corner = IVec3::new(8, 100, 8);
        for dz in -8..=9 {
            for dx in -8..=9 {
                world.set_block(IVec3::new(8 + dx, 99, 8 + dz), Block::GRASS);
            }
        }
        for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            world.set_block(corner + IVec3::new(dx, 0, dz), sapling);
        }
        (world, corner)
    }

    #[test]
    fn two_by_two_saplings_grow_giant_and_dark_oak_trees() {
        for (sapling, log, tall) in [
            (Block::SPRUCE_SAPLING, Block::SPRUCE_LOG, 13),
            (Block::JUNGLE_SAPLING, Block::JUNGLE_LOG, 18),
            (super::super::overworld_blocks::DARK_OAK_SAPLING, Block::DARK_OAK_LOG, 6),
        ] {
            let (mut world, corner) = sapling_square(sapling);
            assert!(world.grow_tree(corner + IVec3::X), "{sapling:?}");
            for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                assert_eq!(
                    world.get_block(corner + IVec3::new(dx, tall - 1, dz)),
                    Some(log),
                    "2x2 trunk of {sapling:?}"
                );
                assert_ne!(
                    world.get_block(corner + IVec3::new(dx, -1, dz)),
                    Some(Block::GRASS),
                    "grass under the trunk turns to dirt or podzol"
                );
            }
        }
        // Three saplings are not enough for the giant tree: a lone one grows its small tree.
        let (mut world, corner) = sapling_square(Block::SPRUCE_SAPLING);
        world.set_block(corner + IVec3::new(1, 0, 1), Block::AIR);
        assert!(world.grow_tree(corner));
        assert_ne!(world.get_block(corner + IVec3::new(1, 3, 0)), Some(Block::SPRUCE_LOG), "no second trunk column");
    }

    #[test]
    fn giant_spruce_saplings_leave_podzol() {
        let (mut world, corner) = sapling_square(Block::SPRUCE_SAPLING);
        assert!(world.grow_tree(corner));
        let podzol = (-5..=6)
            .flat_map(|dz| (-5..=6).map(move |dx| IVec3::new(8 + dx, 99, 8 + dz)))
            .filter(|&p| world.get_block(p) == Some(super::super::overworld_blocks::PODZOL))
            .count();
        assert!(podzol > 15, "podzol {podzol}");
    }

    #[test]
    fn metal_ores_drop_raw_materials_and_gems() {
        let mut world = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
        let silk = crate::enchant::Enchants::NONE.with(crate::enchant::Enchantment::SilkTouch, 1);
        world.spill_block(IVec3::ZERO, Block::IRON_ORE);
        world.spill_block(IVec3::ZERO, Block::GOLD_ORE);
        world.spill_block(IVec3::ZERO, Block::EMERALD_ORE);
        assert_eq!(
            world.drops,
            vec![
                (IVec3::ZERO, Stack::new(Item::RAW_IRON, 1)),
                (IVec3::ZERO, Stack::new(Item::RAW_GOLD, 1)),
                (IVec3::ZERO, Stack::new(Item::EMERALD, 1)),
            ]
        );
        world.drops.clear();
        world.spill_mined(IVec3::ZERO, Block::IRON_ORE, silk);
        world.spill_mined(IVec3::ZERO, Block::COPPER_ORE, silk);
        assert_eq!(
            world.drops,
            vec![(IVec3::ZERO, Stack::new(Block::IRON_ORE, 1)), (IVec3::ZERO, Stack::new(Block::COPPER_ORE, 1)),]
        );
        world.drops.clear();
        for _ in 0..30 {
            world.spill_block(IVec3::ZERO, Block::COPPER_ORE);
            world.spill_block(IVec3::ZERO, Block::REDSTONE_ORE);
        }
        assert!(world.drops.iter().any(|(_, s)| s.item == Item::RAW_COPPER && (2..=5).contains(&s.count)));
        assert!(world.drops.iter().any(|(_, s)| s.item == Item::REDSTONE && (4..=5).contains(&s.count)));
        assert!(world.drops.iter().all(|(_, s)| {
            (s.item == Item::RAW_COPPER && (2..=5).contains(&s.count))
                || (s.item == Item::REDSTONE && (4..=5).contains(&s.count))
        }));
    }
}
