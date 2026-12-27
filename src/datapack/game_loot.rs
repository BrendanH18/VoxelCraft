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
use std::sync::Arc;

use glam::{DVec3, IVec3};

use super::active;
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
    pub registries: Arc<Registries>,
    /// The `minecraft:` folders (`blocks`, `entities`, …) the overrides
    /// are in, so a caller with none to look up skips its context.
    folders: BTreeSet<String>,
    text_scope: loot_data::lore::Scope,
}

/// What a pack does to one of the game's tables.
#[derive(Clone, Debug)]
pub enum Override {
    /// Keep the table and its references from the same install.
    Table { table: Arc<Table>, registries: Arc<Registries> },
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

/// The enchantment holder sets used by 26.4.1's built-in loot functions
/// and equipment predicates.
const LOOT_ENCHANTMENT_TAGS: [&str; 2] = ["minecraft:on_random_loot", "minecraft:smelts_loot"];

/// A pack definition binds a holder even if the engine cannot apply its
/// effects. Both world opening and tag resolution need the same answer.
pub(super) fn has_enchantment(packs: &super::DataPacks, id: &str) -> bool {
    loot_data::enchantments::by_id(id).is_some() || packs.file("enchantment", id).is_some()
}

/// On world open Java's TagLoader uses a writable enchantment registry.
/// A required element creates a holder that must bind at freeze, even
/// when every table using the tag was replaced. A missing nested tag
/// creates no such holder. Reload uses the already frozen registry.
pub(super) fn check_enchantment_holders(packs: &super::DataPacks, problems: &mut Vec<String>) {
    if packs.is_vanilla() || packs.vanilla_index().is_none() {
        return;
    }
    let tags = packs.tags("tags/enchantment");
    let mut pending = Vec::from(LOOT_ENCHANTMENT_TAGS);
    let mut seen = BTreeSet::new();
    while let Some(tag) = pending.pop() {
        if !seen.insert(tag) {
            continue;
        }
        let Some(entries) = tags.get(tag) else { continue };
        for entry in entries {
            if let Some(child) = entry.id.strip_prefix('#') {
                pending.push(child);
            } else if entry.required && !has_enchantment(packs, &entry.id) {
                problems.push(format!("Unbound enchantment {} in #{tag}", entry.id));
                break;
            }
        }
    }
}

/// v1.10 Track 7: Java 26.4's loot data validation of the packs' tables,
/// predicates and item modifiers (`loot_data::validate`): each table in
/// the context its `type` names.
pub fn validation(packs: &super::DataPacks, registries: &Registries) -> Vec<loot_data::validate::Problem> {
    let tables = pack_tables(packs);
    let types: std::collections::BTreeMap<String, String> = tables
        .iter()
        .filter_map(|(id, bytes)| {
            let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
            Some((loot_data::full_id(id), v.get("type")?.as_str()?.to_string()))
        })
        .collect();
    let mut issues = loot_data::validate::loot_data(registries, &types);
    // Java 26.4.1 also decodes the vanilla tables on reload. Their enchantment
    // options and equipment predicates must bind even in a tag-only pack.
    if packs.vanilla_index().is_some() {
        let replaced = |id: &str| tables.iter().any(|(key, _)| key == id);
        for name in LOOT_ENCHANTMENT_TAGS {
            if loot_data::enchantments::tag(Some(registries), name).is_none()
                && let Some(id) = loot_data::builtin::enchantment_tag_user(name, replaced)
            {
                issues.push(loot_data::validate::Problem {
                    path: loot_data::validate::Validator::root("loot_table", &id),
                    error: true,
                    text: format!("Unknown enchantment tag: #{name}"),
                });
            }
        }
    }
    issues
}

impl PackLoot {
    pub fn build(packs: &super::DataPacks) -> Self {
        let tables = pack_tables(packs);
        let registries = Registries::with_tables(packs, &tables);
        // v1.10 Track 7: `Found validation problems in loot data`.
        let problems = validation(packs, &registries);
        if !problems.is_empty() {
            log::warn!("Found validation problems in loot data:\n{}", loot_data::validate::report(&problems));
        }
        Self::from_checked(Arc::new(registries))
    }

    pub(super) fn from_checked(registries: Arc<Registries>) -> Self {
        let folders = registries
            .loot_tables
            .keys()
            .chain(registries.removed_tables.iter().filter(|id| builtin_id(id)))
            .filter_map(|id| id.strip_prefix("minecraft:")?.split_once('/').map(|(f, _)| f.to_string()))
            .collect();
        let text_scope = loot_data::lore::game_text_scope(&registries);
        Self { registries, folders, text_scope }
    }

    pub fn is_empty(&self) -> bool {
        self.registries.loot_tables.is_empty() && self.registries.removed_tables.is_empty()
    }

    /// A pack's override of a table, by namespaced id.
    pub fn get(&self, id: &str) -> Option<Override> {
        if let Some(t) = self.registries.loot_tables.get(id) {
            return Some(Override::Table { table: t.clone(), registries: self.registries.clone() });
        }
        (self.registries.removed_tables.contains(id) && builtin_id(id)).then_some(Override::Removed)
    }
}

/// A pack's override of the game's table `id` (namespaced), or `None` when
/// the built-in table stands.
pub fn lookup(id: &str) -> Option<Override> {
    active::read(active::LOOT, |a| a.game_loot.get(id))
}

/// The packs' registries, for references from a pack's table.
pub fn registries() -> Option<Arc<Registries>> {
    active::active().map(|a| a.game_loot.registries.clone())
}

/// Whether any pack replaces a table under `minecraft:<folder>/`, so a
/// caller can skip building its context otherwise.
pub fn any_under(folder: &str) -> bool {
    active::read(active::LOOT, |a| Some(a.game_loot.folders.contains(folder))).unwrap_or(false)
}

/// Whether a pack may have a table for `block`: any of the game's blocks'
/// tables, or for a mod's block that its definition says `loot`.
pub fn any_for(block: crate::world::block::Block) -> bool {
    if crate::mods::content::owns_state(block.0) {
        return crate::mods::content::loot_table(block).is_some();
    }
    any_under("blocks") || block == crate::world::redstone_blocks::MOVING
}

pub fn text_scope() -> loot_data::lore::Scope {
    active::read(active::LOOT, |a| Some(a.game_loot.text_scope)).unwrap_or_default()
}

/// Rolls `over` with the context `set` gives: the pack table's items (split
/// to stack size), or none for a removed table.
pub fn roll<'a>(
    over: &'a Override,
    env: &'a dyn Env,
    rng: &'a mut dyn Random,
    set: impl FnOnce(&mut Ctx<'a>),
) -> Vec<Stack> {
    let Override::Table { table, registries } = over else { return Vec::new() };
    let mut ctx = Ctx::new(env, rng);
    ctx.registries = Some(registries);
    set(&mut ctx);
    table.roll(&mut ctx)
}

/// v1.8 Track 1: [`roll`] with the random Java's `getRandomItems(params)`
/// takes (`LootContext.Builder.create(randomSequence)`): the table's
/// `random_sequence` from the level's sequences when the caller has them,
/// else `fallback` (the level's random).
pub fn roll_in<'a>(
    over: &'a Override,
    env: &'a dyn Env,
    sequences: Option<(&'a mut crate::world::loot::RandomSequences, u64)>,
    fallback: &'a mut dyn Random,
    set: impl FnOnce(&mut Ctx<'a>),
) -> Vec<Stack> {
    let key = match over {
        Override::Table { table, .. } => table.random_sequence.as_deref(),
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
        properties: crate::commands::blocks::properties(b)
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

/// v1.13 Track 14: [`block_view`] of the block at `p`, with the properties it
/// has from the blocks beside it.
pub fn block_view_at(world: &World, p: IVec3) -> Option<BlockView> {
    world.get_block(p).map(|b| view_among(world, p, b))
}

/// [`block_view_at`] for a block that is, or was, `b`.
fn view_among(world: &World, p: IVec3, b: crate::world::block::Block) -> BlockView {
    let beside = |d: IVec3| world.get_block(p + d).unwrap_or(crate::world::block::Block::AIR);
    let properties = crate::commands::blocks::properties_at(b, &beside);
    BlockView {
        id: loot_data::full_id(crate::commands::blocks::java_id(b)),
        properties: properties.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
    }
}

/// A level of the game as a loot context's world: its blocks, fluids,
/// biomes, light and weather.
pub struct WorldEnv<'w>(pub &'w World);

impl Env for WorldEnv<'_> {
    fn block_slot(&self, p: IVec3, i: i32) -> Option<Option<Stack>> {
        loot_data::slot::block_slot(self.0, p, i)
    }

    fn loot_text(&self) -> Option<&loot_data::lore::GameText> {
        self.0.loot_text.as_deref()
    }
    fn block(&self, p: IVec3) -> Option<BlockView> {
        block_view_at(self.0, p)
    }

    fn fluid(&self, p: IVec3) -> Option<BlockView> {
        let b = self.0.get_block(p)?;
        let id = if b.holds_water() {
            "minecraft:water"
        } else if b.is_lava() {
            "minecraft:lava"
        } else {
            return Some(BlockView { id: "minecraft:empty".into(), properties: Vec::new() });
        };
        // LiquidBlock stores how far the surface has dropped. The fluid's
        // level counts eighths present. Falling fluid has eight but isn't a source.
        let source = crate::world::waterlog::holds_source(b) || b == crate::world::block::Block::LAVA;
        let amount = 8 - b.fluid_level().unwrap_or(0);
        Some(BlockView {
            id: id.into(),
            properties: vec![("source".into(), source.to_string()), ("level".into(), amount.to_string())],
        })
    }

    fn biome(&self, p: IVec3) -> Option<String> {
        // v1.8 Track 6: with `/fillbiome`'s cells in every dimension.
        Some(loot_data::full_id(self.0.biome_name_at(p)))
    }

    fn dimension(&self) -> String {
        crate::commands::parse::dimension_id(self.0.generator.dimension).to_string()
    }

    fn level(&self) -> Option<crate::world::terrain::Dimension> {
        Some(self.0.generator.dimension)
    }

    fn clock(&self, clock: &str) -> Option<i64> {
        (clock == "minecraft:overworld")
            .then(|| self.0.loot_day_time.unwrap_or_else(|| self.0.gameplay_day_tick().into()))
    }

    fn weather(&self) -> crate::atmosphere::Weather {
        crate::atmosphere::Weather { rain: self.0.rain_level, thunder: self.0.thunder_level }
    }

    fn thundering(&self) -> bool {
        f64::from(self.0.thunder_level) > crate::simulation::weather::THUNDERING_ABOVE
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
        if !any_for(block) {
            return None;
        }
        // v1.13 Track 1: a mod's block has its table in the mod's own data.
        let id = crate::mods::content::loot_table(block).unwrap_or_else(|| crate::commands::blocks::loot_table(block));
        let over = lookup(&id)?;
        let sequence = match &over {
            Override::Table { table, .. } => table.random_sequence.as_deref(),
            Override::Removed => None,
        };
        let seed = self.generator.seed;
        let mut seq = sequence.map(|key| *self.loot_sequences.get(seed, key));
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
            roll(&over, &env, random, |ctx| {
                ctx.origin = Some(p.as_dvec3() + 0.5);
                ctx.tool = Some(how.tool);
                ctx.block_state = Some(view_among(env.0, p, block));
                ctx.block_entity = Some(p);
                ctx.block_entity_item = donor;
                ctx.explosion_radius = how.explosion_radius;
                ctx.this = breaker.as_ref();
            })
        };
        if let (Some(key), Some(s)) = (sequence, seq) {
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
            roll_in(&over, &env, Some((&mut sequences, seed)), &mut fallback, |ctx| {
                ctx.block_state = Some(view_among(env.0, p, state));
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
