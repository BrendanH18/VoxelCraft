//! v1.7 Track 2: data pack loot tables where the game rolls one of its
//! own: a broken block (`Block.getDrops`), a dead mob
//! (`LivingEntity.dropFromLootTable`), a fishing catch
//! (`FishingHook.retrieve`) and the gameplay tables (bartering, gifts,
//! shearing, sneezes and the like).
//!
//! The game keeps its own code for the built-in tables, which reproduces
//! Java's JSON roll for roll. A pack's table of the same id (above the
//! vanilla pack) replaces it: the game then rolls the pack's table through
//! `loot_data` with the parameters Java's context set for that table
//! gives (`LootContextParamSets.BLOCK`, `ENTITY`, `FISHING`, `GIFT`, …).
//! A pack file of a built-in id that fails to load leaves the table empty,
//! as Java's registry falls back to `LootTable.EMPTY`.
//!
//! With the vanilla pack alone nothing here is held and every caller takes
//! its built-in path.

use std::collections::BTreeSet;

use glam::{DVec3, IVec3};

use crate::inventory::Stack;
use crate::loot_data::{self, BlockView, Ctx, Env, Random, Registries, table::Table};
use crate::world::World;

/// The folders of Java 26.3's built-in loot tables: a `minecraft:` table
/// there from a pack below the vanilla pack doesn't replace the built-in
/// one.
const BUILTIN_FOLDERS: [&str; 15] = [
    "till/",
    "charged_creeper/",
    "barrels/",
    "blocks/",
    "entities/",
    "gameplay/",
    "chests/",
    "shearing/",
    "harvest/",
    "brush/",
    "carve/",
    "equipment/",
    "spawners/",
    "dispensers/",
    "archaeology/",
];

/// Whether a namespaced id is one of Java's built-in tables.
fn builtin_id(id: &str) -> bool {
    id.strip_prefix("minecraft:")
        .is_some_and(|p| BUILTIN_FOLDERS.iter().any(|f| p.starts_with(f)) || p.starts_with("pots/"))
}

/// The packs' loot data for the game's own rolls.
#[derive(Debug, Default)]
pub struct PackLoot {
    /// Every pack loot table, predicate and item modifier, by namespaced
    /// id, for the tables and their references.
    pub registries: Registries,
    /// Built-in ids a pack's broken file replaced: no drops.
    removed: BTreeSet<String>,
    /// The `minecraft:` folders (`blocks`, `entities`, …) the overrides
    /// are in, so a caller with none to look up skips its context.
    folders: BTreeSet<String>,
    text_scope: loot_data::lore::Scope,
}

/// What a pack does to one of the game's tables.
#[derive(Clone, Copy, Debug)]
pub enum Override<'a> {
    /// The pack's table replaces the built-in one.
    Table(&'a Table),
    /// A pack's file of that id failed to load: nothing drops.
    Removed,
}

/// The pack loot tables that count, by id (a pack below the vanilla pack
/// doesn't replace a built-in table).
fn pack_tables(packs: &super::DataPacks) -> Vec<(String, Vec<u8>)> {
    packs
        .layered("loot_table")
        .into_iter()
        .filter(|(id, _, above)| *above || !builtin_id(id))
        .map(|(id, bytes, _)| (id, bytes))
        .collect()
}

/// v1.10 Track 7: Java 26.4's loot data validation of the packs' tables,
/// predicates and item modifiers (`loot_data::validate`): each table in
/// the context its `type` names.
pub fn validation(packs: &super::DataPacks, registries: &Registries) -> Vec<loot_data::validate::Problem> {
    let types: std::collections::BTreeMap<String, String> = pack_tables(packs)
        .into_iter()
        .filter_map(|(id, bytes)| {
            let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
            Some((loot_data::full_id(&id), v.get("type")?.as_str()?.to_string()))
        })
        .collect();
    loot_data::validate::loot_data(registries, &types)
}

/// v1.10 Track 7: [`validation`] for packs not yet loaded (the Select
/// Data Packs screen's check).
pub fn validate_packs(packs: &super::DataPacks) -> Vec<loot_data::validate::Problem> {
    let registries = Registries::from_sources(
        &packs.files("predicate"),
        &packs.files("item_modifier"),
        &pack_tables(packs),
        &packs.files("slot_source"),
    );
    validation(packs, &registries)
}

impl PackLoot {
    pub fn build(packs: &super::DataPacks) -> Self {
        let tables = pack_tables(packs);
        let registries = Registries::from_sources(
            &packs.files("predicate"),
            &packs.files("item_modifier"),
            &tables,
            &packs.files("slot_source"),
        );
        // v1.10 Track 7: `Found validation problems in loot data`.
        let problems = validation(packs, &registries);
        if !problems.is_empty() {
            log::warn!("Found validation problems in loot data:\n{}", loot_data::validate::report(&problems));
        }
        let removed: BTreeSet<String> = tables
            .iter()
            .map(|(id, _)| loot_data::full_id(id))
            .filter(|id| builtin_id(id) && !registries.loot_tables.contains_key(id))
            .collect();
        let folders = registries
            .loot_tables
            .keys()
            .chain(removed.iter())
            .filter_map(|id| id.strip_prefix("minecraft:")?.split_once('/').map(|(f, _)| f.to_string()))
            .collect();
        let text_scope = loot_data::lore::game_text_scope(&registries);
        Self { registries, removed, folders, text_scope }
    }

    pub fn is_empty(&self) -> bool {
        self.registries.loot_tables.is_empty() && self.removed.is_empty()
    }

    /// A pack's override of a table, by namespaced id.
    pub fn get(&self, id: &str) -> Option<Override<'_>> {
        if let Some(t) = self.registries.loot_tables.get(id) {
            return Some(Override::Table(t));
        }
        self.removed.contains(id).then_some(Override::Removed)
    }
}

/// A pack's override of the game's table `id` (namespaced), or `None` when
/// the built-in table stands.
pub fn lookup(id: &str) -> Option<Override<'static>> {
    let active = super::active::active()?;
    active.game_loot.get(id)
}

/// The packs' registries, for references from a pack's table.
pub fn registries() -> Option<&'static Registries> {
    super::active::active().map(|a| &a.game_loot.registries)
}

/// Whether any pack replaces a table under `minecraft:<folder>/`, so a
/// caller can skip building its context otherwise.
pub fn any_under(folder: &str) -> bool {
    super::active::active().is_some_and(|a| a.game_loot.folders.contains(folder))
}

pub fn text_scope() -> loot_data::lore::Scope {
    super::active::active().map(|a| a.game_loot.text_scope).unwrap_or_default()
}

/// Rolls `over` with the context `set` gives: the pack table's items (split
/// to stack size), or none for a removed table.
pub fn roll<'a>(
    over: Override<'_>,
    env: &'a dyn Env,
    rng: &'a mut dyn Random,
    set: impl FnOnce(&mut Ctx<'a>),
) -> Vec<Stack> {
    let Override::Table(table) = over else { return Vec::new() };
    let mut ctx = Ctx::new(env, rng);
    ctx.registries = registries();
    set(&mut ctx);
    table.roll(&mut ctx)
}

/// v1.8 Track 1: [`roll`] with the random Java's `getRandomItems(params)`
/// takes (`LootContext.Builder.create(randomSequence)`): the table's
/// `random_sequence` from the level's sequences when the caller has them,
/// else `fallback` (the level's random).
pub fn roll_in<'a>(
    over: Override<'_>,
    env: &'a dyn Env,
    sequences: Option<(&'a mut crate::world::loot::RandomSequences, u64)>,
    fallback: &'a mut dyn Random,
    set: impl FnOnce(&mut Ctx<'a>),
) -> Vec<Stack> {
    let key = match over {
        Override::Table(t) => t.random_sequence.as_deref(),
        Override::Removed => None,
    };
    let rng: &'a mut dyn Random = match (key, sequences) {
        (Some(key), Some((sequences, seed))) => sequences.get(seed, key),
        _ => fallback,
    };
    roll(over, env, rng, set)
}

/// The `minecraft:` folder of a table id (`gameplay`, `shearing`, …).
pub fn folder(id: &str) -> &str {
    id.strip_prefix("minecraft:").and_then(|p| p.split_once('/')).map_or("", |(f, _)| f)
}

/// The game's entity RNG as a loot context's random.
pub struct RngRandom<'r>(pub &'r mut crate::entity::Rng);
impl Random for RngRandom<'_> {
    fn bounded(&mut self, n: u32) -> u32 {
        self.0.next_int(n)
    }
    fn boolean(&mut self) -> bool {
        self.0.next_u64() & 1 != 0
    }
    fn float(&mut self) -> f32 {
        self.0.next_f32()
    }
}

/// A world's splitmix state as a loot context's random.
pub struct SplitMix(pub u64);
impl Random for SplitMix {
    fn bounded(&mut self, n: u32) -> u32 {
        if n == 0 { 0 } else { (crate::world::noise::splitmix64(&mut self.0) % u64::from(n)) as u32 }
    }
    fn boolean(&mut self) -> bool {
        crate::world::noise::splitmix64(&mut self.0) & 1 != 0
    }
    fn float(&mut self) -> f32 {
        (crate::world::noise::splitmix64(&mut self.0) >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// A block state as loot conditions see it (`match_block`,
/// `block_state_property`).
pub fn block_view(b: crate::world::block::Block) -> BlockView {
    BlockView {
        id: loot_data::full_id(crate::commands::blocks::java_id(b)),
        properties: crate::commands::blocks::properties(b).into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
    }
}

/// A level of the game as a loot context's world: its blocks, fluids,
/// biomes, light and weather.
pub struct WorldEnv<'w>(pub &'w World);

impl Env for WorldEnv<'_> {
    fn loot_text(&self) -> Option<&loot_data::lore::GameText> {
        self.0.loot_text.as_deref()
    }
    fn block(&self, p: IVec3) -> Option<BlockView> {
        self.0.get_block(p).map(block_view)
    }

    fn fluid(&self, p: IVec3) -> Option<BlockView> {
        let b = self.0.get_block(p)?;
        let id = if b.is_water() || b.is_waterlogged() {
            "minecraft:water"
        } else if b.is_lava() {
            "minecraft:lava"
        } else {
            return None;
        };
        Some(BlockView { id: id.into(), properties: Vec::new() })
    }

    fn biome(&self, p: IVec3) -> Option<String> {
        // v1.8 Track 6: with `/fillbiome`'s cells in every dimension.
        Some(loot_data::full_id(self.0.biome_name_at(p)))
    }

    fn dimension(&self) -> String {
        crate::commands::parse::dimension_id(self.0.generator.dimension).to_string()
    }

    fn light(&self, p: IVec3) -> i32 {
        self.0.raw_brightness(p, 0).map_or(0, i32::from)
    }

    fn can_see_sky(&self, p: IVec3) -> bool {
        self.0.sky_light(p).is_some_and(|l| l >= 15)
    }

    fn raining(&self) -> bool {
        self.0.raining
    }

    /// v1.8 Track 1: the block entity's data (`saveWithFullMetadata`), for
    /// `copy_custom_data` and `nbt` predicates: what `/data` reads where
    /// the block entity still stands, and its `CustomName` (a plain text
    /// component, saved as its string) from the components the world keeps,
    /// also for a block just broken, whose drops roll after it is gone.
    fn block_entity_nbt(&self, p: IVec3) -> Option<crate::nbt::Compound> {
        use crate::nbt::{Compound, Tag};
        let mut data = crate::commands::block_nbt::block_data(self.0, p);
        if let Some(name) = self.0.custom_name_kept(p) {
            let d = data.get_or_insert_with(|| {
                let mut c = Compound::new();
                c.put("x", Tag::Int(p.x));
                c.put("y", Tag::Int(p.y));
                c.put("z", Tag::Int(p.z));
                c
            });
            if d.get("CustomName").is_none() {
                d.put("CustomName", Tag::string(name));
            }
        }
        data
    }
}

/// How a block left the world, for its table's context
/// (`LootContextParamSets.BLOCK`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Break {
    /// `TOOL`: what broke it (`None` for an empty hand or no breaker).
    pub tool: Option<Stack>,
    /// `EXPLOSION_RADIUS`, for a block an explosion broke.
    pub explosion_radius: Option<f32>,
    /// `THIS_ENTITY`: the player who broke it, where known.
    pub breaker: Option<DVec3>,
    /// Stable identity even when two players stand at the same position.
    pub player: Option<crate::entity::PlayerId>,
}

impl World {
    /// v1.7 Track 2: a pack's `minecraft:blocks/<id>` table for `block`,
    /// rolled as `Block.getDrops` rolls it, or `None` when the built-in
    /// drops stand. The table's own random sequence is used where it
    /// names one (`LootTable.randomSequence`), else the world's random.
    pub fn pack_block_drops(&mut self, p: IVec3, block: crate::world::block::Block, how: Break) -> Option<Vec<Stack>> {
        if !any_under("blocks") {
            return None;
        }
        let id = format!("minecraft:blocks/{}", crate::commands::blocks::java_id(block));
        let over = lookup(&id)?;
        let sequence = match over {
            Override::Table(t) => t.random_sequence.clone(),
            Override::Removed => None,
        };
        let seed = self.generator.seed;
        let mut seq = sequence.as_deref().map(|key| *self.loot_sequences.get(seed, key));
        let mut fallback = SplitMix(self.rng_state());
        // v1.8 Track 1: what `copy_components` reads from the block entity.
        let donor = self.block_entity_item(p, block);
        let breaker = how.breaker.map(|pos| loot_data::EntityView {
            handle: how.player.map_or(0, crate::entity::player_handle),
            kind: "minecraft:player".into(),
            pos,
            dimension: crate::commands::parse::dimension_id(self.generator.dimension).to_string(),
            equipment: {
                let mut e: [Option<Stack>; 8] = Default::default();
                e[0] = how.tool;
                e
            },
            ..Default::default()
        });
        let drops = {
            let env = WorldEnv(self);
            let random: &mut dyn Random = match seq.as_mut() {
                Some(s) => s,
                None => &mut fallback,
            };
            roll(over, &env, random, |ctx| {
                ctx.origin = Some(p.as_dvec3() + 0.5);
                ctx.tool = Some(how.tool);
                ctx.block_state = Some(block_view(block));
                ctx.block_entity = Some(p);
                ctx.block_entity_item = donor;
                ctx.explosion_radius = how.explosion_radius;
                ctx.this = breaker.as_ref();
            })
        };
        if let (Some(key), Some(s)) = (sequence.as_deref(), seq) {
            *self.loot_sequences.get(seed, key) = s;
        } else {
            self.set_rng_state(fallback.0);
        }
        Some(drops)
    }
}

impl World {
    /// v1.8 Track 1: `Block.dropFromBlockInteractLootTable`: a pack's table
    /// `id` (`harvest/…`, `carve/pumpkin`, `till/rooted_dirt`) for the
    /// block `state` at `p`, rolled with `BLOCK_INTERACT`'s parameters (the
    /// state, the block's centre, its block entity, the tool when there is
    /// one and the entity interacting) and the table's random sequence, or
    /// `None` when the built-in drops stand.
    pub fn pack_block_interact(
        &mut self,
        id: &str,
        p: IVec3,
        state: crate::world::block::Block,
        tool: Option<Stack>,
        by: Option<&loot_data::EntityView>,
    ) -> Option<Vec<Stack>> {
        if !any_under(folder(id)) {
            return None;
        }
        let over = lookup(id)?;
        let donor = self.block_entity_item(p, state);
        let entity = crate::commands::block_nbt::block_data(self, p).is_some() || donor.is_some();
        let seed = self.generator.seed;
        let mut sequences = std::mem::take(&mut self.loot_sequences);
        let mut fallback = SplitMix(self.rng_state());
        let drops = {
            let env = WorldEnv(self);
            roll_in(over, &env, Some((&mut sequences, seed)), &mut fallback, |ctx| {
                ctx.block_state = Some(block_view(state));
                ctx.origin = Some(p.as_dvec3() + 0.5);
                ctx.block_entity = entity.then_some(p);
                ctx.block_entity_item = donor;
                ctx.interacting_entity = by;
                // `withOptionalParameter(TOOL, tool)`: absent for a bare hand.
                ctx.tool = tool.map(Some);
            })
        };
        self.loot_sequences = sequences;
        self.set_rng_state(fallback.0);
        Some(drops)
    }
}

/// The table a mob's death rolls (`EntityType.getDefaultLootTable`):
/// `minecraft:entities/<id>` (a sheep's colour is a condition inside
/// 26.3's `entities/sheep`).
pub fn mob_table(kind: crate::entity::MobKind) -> String {
    format!("minecraft:entities/{}", crate::entity::draw_distance::java_name(kind))
}
