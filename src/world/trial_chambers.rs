//! Generation 3 trial chambers (v0.16 Track C): Java 26.3's
//! `worldgen/structure/trial_chambers` and its structure set, built by the
//! jigsaw engine from original templates (`jigsaw/trial_chambers.txt`).
//!
//! Placement is Java's `random_spread` (spacing 34, separation 12, salt
//! 94251327); the start sits at a uniform height in -40..=-20, its piece
//! floor one below like Java's ground-level delta; pieces stay within 116
//! blocks of the start and 20 jigsaw steps (`size`). The biome check reads
//! the 3D biome at the generation stub, so deep-dark starts are refused.
//! Pool aliases are resolved once per structure: ranged and slow ranged
//! spawners share a skeleton, stray or bogged group, melee picks zombie,
//! husk or spider, small melee slime, cave spider, silverfish or baby
//! zombie. Processors: the copper bulb degradation rules (and every bulb
//! placed lit), loot containers as barrels or dispensers by table.
//! Generation 4 (v0.15 Track G) builds chambers from Java's full pool
//! lists with an original template for every Java location ([`catalogue`]),
//! resolving the spawner pools through the same aliases, so each spawner
//! takes the configuration of the contents piece Java's alias picks.
use std::sync::{Arc, OnceLock};

use glam::{IVec2, IVec3};

use super::block::Block;
use super::chunk::{CHUNK_SIZE_I, CHUNK_VOLUME};
use super::fortress::Feature;
use super::gen_cache::GenCache;
use super::jigsaw::{self, Base, Marker, Palette, Placed};
use super::noise::hash3;
use super::structure::Bounds;
use super::terrain::{Biome, Dimension, Generation, Generator};
use super::world_type::StructureSet;

pub const SPACING: i32 = 34;
pub const SEPARATION: i32 = 12;
pub const SALT: u64 = 94_251_327;
/// `max_distance_from_center`.
pub const MAX_DISTANCE: i32 = 116;
/// `size`: the jigsaw depth.
pub const MAX_DEPTH: u8 = 20;
const START_POOL: &str = "trial_chambers/chamber/end";
const REACH: i32 = MAX_DISTANCE + 32;
const CACHE_LIMIT: usize = 256;

/// Loot tables the templates name (chests, barrels and dispensers).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Table {
    Corridor,
    Entrance,
    Intersection,
    IntersectionBarrel,
    Supply,
    DispenserChamber,
    DispenserCorridor,
    DispenserWater,
}

impl Table {
    pub const ALL: [Table; 8] = [
        Table::Corridor,
        Table::Entrance,
        Table::Intersection,
        Table::IntersectionBarrel,
        Table::Supply,
        Table::DispenserChamber,
        Table::DispenserCorridor,
        Table::DispenserWater,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Table::Corridor => "trial_chambers/corridor",
            Table::Entrance => "trial_chambers/entrance",
            Table::Intersection => "trial_chambers/intersection",
            Table::IntersectionBarrel => "trial_chambers/intersection_barrel",
            Table::Supply => "trial_chambers/supply",
            Table::DispenserChamber => "dispensers/trial_chambers/chamber",
            Table::DispenserCorridor => "dispensers/trial_chambers/corridor",
            Table::DispenserWater => "dispensers/trial_chambers/water",
        }
    }

    pub fn from_name(name: &str) -> Option<Table> {
        Table::ALL.into_iter().find(|t| t.name() == name)
    }

    fn container(self) -> Container {
        match self {
            Table::IntersectionBarrel => Container::Barrel,
            Table::DispenserChamber | Table::DispenserCorridor | Table::DispenserWater => Container::Dispenser,
            _ => Container::Chest,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Container {
    Chest,
    Barrel,
    Dispenser,
}

/// Java's biome tag `has_structure/trial_chambers`: every overworld biome
/// but the deep dark.
pub fn allowed(b: Biome) -> bool {
    !matches!(b, Biome::DeepDark | Biome::TheVoid)
}

/// The structure's pool alias choices (`pool_aliases`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Aliases {
    /// 0 skeleton, 1 stray, 2 bogged (`random_group`, shared by ranged
    /// and slow ranged).
    pub ranged: u8,
    /// 0 zombie, 1 husk, 2 spider.
    pub melee: u8,
    /// 0 slime, 1 cave spider, 2 silverfish, 3 baby zombie.
    pub small_melee: u8,
}

impl Aliases {
    /// Java's `PoolAliasLookup` for this choice: the spawner contents pools
    /// a generation 4 chamber's connectors name.
    pub fn pool<'p>(&self, pool: &'p str) -> &'p str {
        match pool {
            "trial_chambers/spawner/contents/ranged" => [
                "trial_chambers/spawner/ranged/skeleton",
                "trial_chambers/spawner/ranged/stray",
                "trial_chambers/spawner/ranged/poison_skeleton",
            ][self.ranged as usize],
            "trial_chambers/spawner/contents/slow_ranged" => [
                "trial_chambers/spawner/slow_ranged/skeleton",
                "trial_chambers/spawner/slow_ranged/stray",
                "trial_chambers/spawner/slow_ranged/poison_skeleton",
            ][self.ranged as usize],
            "trial_chambers/spawner/contents/melee" => [
                "trial_chambers/spawner/melee/zombie",
                "trial_chambers/spawner/melee/husk",
                "trial_chambers/spawner/melee/spider",
            ][self.melee as usize],
            "trial_chambers/spawner/contents/small_melee" => [
                "trial_chambers/spawner/small_melee/slime",
                "trial_chambers/spawner/small_melee/cave_spider",
                "trial_chambers/spawner/small_melee/silverfish",
                "trial_chambers/spawner/small_melee/baby_zombie",
            ][self.small_melee as usize],
            other => other,
        }
    }

    /// The spawner configuration for a template's `trial:<alias>` name at
    /// `at` (`trial_chambers/spawner/all` picks one of its three
    /// connectors per position).
    pub fn config(&self, alias: &str, at: IVec3, seed: u64) -> Option<&'static str> {
        let alias = match alias {
            "all" => ["ranged", "melee", "small_melee"][(hash3(at.x, at.y, at.z, seed ^ 0xA11) % 3) as usize],
            a => a,
        };
        Some(match alias {
            "breeze" => "trial_chamber/breeze",
            "ranged" => {
                ["trial_chamber/ranged/skeleton", "trial_chamber/ranged/stray", "trial_chamber/ranged/poison_skeleton"]
                    [self.ranged as usize]
            }
            "slow_ranged" => [
                "trial_chamber/slow_ranged/skeleton",
                "trial_chamber/slow_ranged/stray",
                "trial_chamber/slow_ranged/poison_skeleton",
            ][self.ranged as usize],
            "melee" => ["trial_chamber/melee/zombie", "trial_chamber/melee/husk", "trial_chamber/melee/spider"]
                [self.melee as usize],
            "small_melee" => [
                "trial_chamber/small_melee/slime",
                "trial_chamber/small_melee/cave_spider",
                "trial_chamber/small_melee/silverfish",
                "trial_chamber/small_melee/baby_zombie",
            ][self.small_melee as usize],
            _ => return None,
        })
    }
}

struct ChamberPalette;

impl ChamberPalette {
    /// The loot table of the template cell a container lands at.
    fn table_at(at: IVec3, piece: &Placed) -> Option<(Table, Option<super::block::Facing>)> {
        let lib = jigsaw::trial_chambers();
        let t = &lib.templates[piece.template as usize];
        let local = jigsaw::rotate(at - piece.origin, (4 - (piece.rotation & 3)) & 3);
        t.cells.iter().find(|c| c.pos == local).and_then(|c| match c.spec.base {
            Base::Loot(i) => Table::from_name(&lib.loot[i as usize])
                .map(|table| (table, c.spec.facing.map(|f| jigsaw::rotate_facing(f, piece.rotation)))),
            _ => None,
        })
    }
}

impl Palette for ChamberPalette {
    fn role(&self, _role: &str) -> Option<Block> {
        None
    }

    fn process(&self, block: Block, at: IVec3, piece: &Placed) -> Option<Block> {
        if block == Block::SPAWNER {
            return Some(super::trial::TRIAL_SPAWNER);
        }
        if block.base() == Block::CHEST
            && let Some((table, facing)) = Self::table_at(at, piece)
        {
            use super::redstone_blocks as r;
            return Some(match table.container() {
                Container::Chest => block,
                Container::Barrel => Block::BARREL,
                // Ceiling dispensers face down; wall ones face their spec.
                Container::Dispenser => match facing {
                    Some(f) => {
                        r::dispenser(super::block::Facing::ALL.iter().position(|&g| g == f).unwrap() as u8, false)
                    }
                    None => r::dispenser(5, false),
                },
            });
        }
        // `trial_chambers_copper_bulb_degradation`: waxed bulbs, placed lit,
        // weather by Java's rule order and position-seeded random.
        if let Some(c) = super::copper::state(block)
            && c.family == super::copper::Family::Bulb
            && c.waxed
        {
            use super::copper::{Copper, Stage, encode};
            let mut random = jigsaw::processor_random(at);
            let stage = if random.next_float() < 0.1 {
                Stage::Oxidized
            } else if random.next_float() < 0.333_333_34 {
                Stage::Weathered
            } else if random.next_float() < 0.5 {
                Stage::Exposed
            } else {
                c.stage
            };
            return Some(encode(Copper { stage, local: 1, ..c }));
        }
        Some(block)
    }

    fn clear_above(&self) -> i32 {
        0
    }
}

/// Generation 4's palette: Java's processor list per piece (the copper bulb
/// degradation), every bulb lit, spawners as trial spawners and dispensers
/// turned with their piece.
struct V4Palette {
    /// v1.4 Track 4 (generation 10): decorated pots take Java's facings.
    pots: bool,
}

/// v1.4 Track 4: the decorated pots whose templates set a sherd side
/// (`trial_chambers/decor/{flow,guster,scrape}_pot` on the back,
/// `intersection/intersection_2` on the front, holding three string).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SherdPot {
    Flow,
    Guster,
    Scrape,
    Intersection,
}

impl SherdPot {
    fn of(template: &str) -> Option<SherdPot> {
        Some(match template.strip_prefix("trial_chambers/")? {
            "decor/flow_pot" => Self::Flow,
            "decor/guster_pot" => Self::Guster,
            "decor/scrape_pot" => Self::Scrape,
            "intersection/intersection_2" => Self::Intersection,
            _ => return None,
        })
    }

    /// The block entity's `sherds`: one sherd and three bricks.
    pub fn decorations(self) -> crate::inventory::components::PotDecorations {
        use crate::inventory::components::PotDecorations;
        let (side, name) = match self {
            Self::Flow => (PotDecorations::BACK, "flow pottery sherd"),
            Self::Guster => (PotDecorations::BACK, "guster pottery sherd"),
            Self::Scrape => (PotDecorations::BACK, "scrape pottery sherd"),
            Self::Intersection => (PotDecorations::FRONT, "flow pottery sherd"),
        };
        let mut out = PotDecorations::all_brick();
        out.sides[side] = crate::item::Item::from_name(name).map(|i| crate::inventory::Stack::new(i, 1));
        out
    }

    /// The block entity's `item`, where the template sets one (the others
    /// roll `pots/trial_chambers/corridor`).
    pub fn holds(self) -> Option<crate::inventory::Stack> {
        (self == Self::Intersection).then(|| crate::inventory::Stack::new(crate::item::Item::STRING, 3))
    }
}

/// The template `facing` of a Java pot in the template `name`.
fn pot_facing(name: &str) -> super::block::Facing {
    use super::block::Facing;
    match SherdPot::of(name) {
        Some(SherdPot::Intersection) => Facing::South,
        Some(_) => Facing::West,
        None => Facing::North,
    }
}

fn v4_processors() -> &'static [Option<&'static jigsaw::rules::Compiled>] {
    static LISTS: std::sync::OnceLock<Vec<Option<&'static jigsaw::rules::Compiled>>> = std::sync::OnceLock::new();
    LISTS.get_or_init(|| catalogue::library().processor_lists.iter().map(|n| jigsaw::rules::list(n)).collect())
}

impl Palette for V4Palette {
    fn role(&self, _role: &str) -> Option<Block> {
        None
    }

    fn process_at(&self, block: Block, at: IVec3, piece: &Placed, existing: Block) -> Option<Block> {
        if block == Block::SPAWNER {
            return Some(super::trial::TRIAL_SPAWNER);
        }
        if let Some(super::redstone_blocks::Component::Dispenser { facing, .. }) =
            super::redstone_blocks::component(block)
            && facing < 4
        {
            let f = super::block::Facing::ALL[facing as usize];
            let turned = jigsaw::rotate_facing(f, piece.rotation);
            let i = super::block::Facing::ALL.iter().position(|&g| g == turned).unwrap() as u8;
            return Some(super::redstone_blocks::dispenser(i, false));
        }
        let t = &catalogue::library().templates[piece.template as usize];
        if self.pots
            && let Some((_, cracked, wet)) = super::utilities::decorated_pot_of(block)
        {
            let facing = jigsaw::rotate_facing(pot_facing(&t.name), piece.rotation);
            return Some(super::utilities::decorated_pot(facing, cracked, wet));
        }
        let out = match t.processors.and_then(|i| v4_processors()[i as usize]) {
            Some(list) => list.apply(block, at, existing)?,
            None => block,
        };
        if let Some(c) = super::copper::state(out)
            && c.family == super::copper::Family::Bulb
        {
            return Some(super::copper::encode(super::copper::Copper { local: 1, ..c }));
        }
        Some(out)
    }

    fn clear_above(&self) -> i32 {
        0
    }
}

/// One trial chamber layout.
#[derive(Debug)]
pub struct Chamber {
    /// The generation stub (the start piece's centre at its floor).
    pub at: IVec3,
    pub pieces: Vec<Placed>,
    pub aliases: Aliases,
    pub seed: u64,
    /// Generation 4: placed from the [`catalogue`] library.
    pub v4: bool,
    /// Every piece's bounds together, so a point outside the chamber is
    /// rejected without a look at each piece (spawning asks for every
    /// attempt below y = 64; v0.18 Track 10).
    pub(super) extent: Option<Bounds>,
    /// Its spawners, vaults and loot containers, worked out on first use:
    /// every chunk near the chamber asks, and finding them reads every
    /// cell of every piece.
    marked: OnceLock<Vec<(IVec3, Feature)>>,
}

impl Chamber {
    fn markers(&self) -> Vec<(IVec3, Feature)> {
        let mut out = Vec::new();
        let lib = self.library();
        for m in jigsaw::markers(lib, &self.pieces, &|_, _| 0) {
            match m {
                Marker::Loot(p, name, seed) => {
                    let name = name.strip_prefix("chests/").unwrap_or(name);
                    if let Some(table) = Table::from_name(name) {
                        out.push((p, Feature::TrialLoot(seed, table)));
                    } else if self.v4
                        && let Some(table) = lib.loot.iter().find(|l| l.as_str() == name)
                    {
                        // Decorated pots' `pots/trial_chambers/corridor`.
                        out.push((p, Feature::StructureLoot(seed, table.as_str())));
                    }
                }
                // Generation 4 spawners name Java's configuration.
                Marker::Spawner(p, name) if self.v4 => {
                    let config = name.strip_suffix("/normal").unwrap_or(name);
                    if let Some(id) = super::trial::spawner::config_id(config) {
                        out.push((p, Feature::TrialSpawner(id)));
                    }
                }
                Marker::Spawner(p, name) => {
                    let alias = name.strip_prefix("trial:").unwrap_or(name);
                    if let Some(id) =
                        self.aliases.config(alias, p, self.seed).and_then(super::trial::spawner::config_id)
                    {
                        out.push((p, Feature::TrialSpawner(id)));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The template library the chamber was placed from.
    pub fn library(&self) -> &'static jigsaw::Library {
        if self.v4 { catalogue::library() } else { jigsaw::trial_chambers() }
    }

    /// Whether `p` lies in one of the pieces (Java's `spawn_overrides`
    /// with `bounding_box: piece`, which empty every category inside).
    pub fn holds(&self, p: IVec3) -> bool {
        self.extent.is_some_and(|e| e.contains(p)) && self.pieces.iter().any(|piece| piece.bounds.contains(p))
    }

    pub fn bounds(&self) -> Bounds {
        self.pieces.iter().map(|p| p.bounds).reduce(|a, b| a.union(&b)).unwrap()
    }
}

pub struct TrialChambers {
    seed: u64,
    cache: GenCache<IVec2, Option<Arc<Chamber>>>,
}

impl TrialChambers {
    pub fn new(seed: u64) -> Self {
        Self { seed, cache: GenCache::new(CACHE_LIMIT) }
    }

    pub fn start_chunk(&self, region: IVec2) -> IVec2 {
        super::trail_ruins::spread(self.seed, region, SPACING, SEPARATION, SALT)
    }

    pub fn get(&self, g: &Generator, region: IVec2) -> Option<Arc<Chamber>> {
        if g.generation < Generation::V3
            || g.dimension != Dimension::Overworld
            || !g.allows(StructureSet::TrialChambers)
        {
            return None;
        }
        self.cache.get(region, || self.chamber(g, region))
    }

    /// The chunk the chambers of placement region `region` start in, if they
    /// generate there, without laying them out.
    pub(super) fn start_in(&self, g: &Generator, region: IVec2) -> Option<IVec2> {
        if g.generation < Generation::V3
            || g.dimension != Dimension::Overworld
            || !g.allows(StructureSet::TrialChambers)
        {
            return None;
        }
        let start = self.start_chunk(region);
        let (seed, start_y) = self.layout_seed(start * 16);
        let lib = if g.generation >= Generation::V4 { catalogue::library() } else { jigsaw::trial_chambers() };
        let start_box = jigsaw::start_box(lib, START_POOL, start * 16, seed)?;
        let centre = (start_box.min + start_box.max) / 2;
        allowed(g.biome_at(centre.with_y(start_y))).then_some(start)
    }

    /// The seed of the layout started at column `at`, and `start_height`:
    /// uniform -40..=-20 (absolute).
    fn layout_seed(&self, at: IVec2) -> (u64, i32) {
        let seed = hash3(at.x, 0, at.y, self.seed ^ SALT);
        (seed, -40 + (seed % 21) as i32)
    }

    fn chamber(&self, g: &Generator, region: IVec2) -> Option<Arc<Chamber>> {
        let at = self.start_chunk(region) * 16;
        let (seed, start_y) = self.layout_seed(at);
        let settings = jigsaw::Settings { start_pool: START_POOL, max_depth: MAX_DEPTH, max_distance: MAX_DISTANCE };
        let a = seed.rotate_left(17);
        let aliases = Aliases { ranged: (a % 3) as u8, melee: (a / 3 % 3) as u8, small_melee: (a / 9 % 4) as u8 };
        let v4 = g.generation >= Generation::V4;
        let pieces = if v4 {
            // The start on the start column, its floor one below the start
            // height, as `jigsaw::assemble` places generation 3's.
            let place = |_: &jigsaw::Template, _: u8| IVec3::new(at.x, start_y - 1, at.y);
            jigsaw::assemble_with_aliases(catalogue::library(), &settings, &place, &|_, _| start_y - 1, seed, &|p| {
                aliases.pool(p)
            })
        } else {
            jigsaw::assemble(jigsaw::trial_chambers(), &settings, at, &|_, _| start_y - 1, seed)
        };
        pieces.first().copied().and_then(|p| {
            let mut at = (p.bounds.min + p.bounds.max) / 2;
            at.y = p.origin.y + 1;
            allowed(g.biome_at(at)).then(|| {
                let extent = pieces.iter().map(|p| p.bounds).reduce(|a, b| a.union(&b));
                Arc::new(Chamber { at, pieces, aliases, seed, v4, extent, marked: OnceLock::new() })
            })
        })
    }

    /// Chambers whose reach covers the columns `min..=max`.
    fn around(&self, g: &Generator, min: IVec2, max: IVec2) -> Vec<Arc<Chamber>> {
        let lo = (min - IVec2::splat(REACH)).div_euclid(IVec2::splat(16 * SPACING));
        let hi = (max + IVec2::splat(REACH)).div_euclid(IVec2::splat(16 * SPACING));
        let mut out = Vec::new();
        for z in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                if let Some(c) = self.get(g, IVec2::new(x, z)) {
                    out.push(c);
                }
            }
        }
        out
    }

    /// R8c: the chambers whose pieces Java's `encapsulate` reaches from the
    /// chunk column at `base` (generation 7), with their template library.
    pub(in crate::world) fn terrain_pieces(
        &self,
        g: &Generator,
        base: IVec3,
        mut f: impl FnMut(&jigsaw::Library, &[Placed]),
    ) {
        if g.generation < Generation::V7 || g.dimension != Dimension::Overworld {
            return;
        }
        let min = IVec2::new(base.x, base.z) - IVec2::splat(13);
        for c in self.around(g, min, min + IVec2::splat(CHUNK_SIZE_I + 25)) {
            f(c.library(), &c.pieces);
        }
    }

    pub fn paint(&self, g: &Generator, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
        if g.generation < Generation::V3 || g.dimension != Dimension::Overworld || base.y > 0 {
            return;
        }
        let min = IVec2::new(base.x, base.z);
        let ground = |_: i32, _: i32| 0;
        for c in self.around(g, min, min + IVec2::splat(CHUNK_SIZE_I - 1)) {
            let palette: &dyn Palette = if !c.v4 {
                &ChamberPalette
            } else if g.generation >= Generation::V10 {
                &V4Palette { pots: true }
            } else {
                &V4Palette { pots: false }
            };
            jigsaw::paint(
                c.library(),
                &c.pieces,
                palette,
                &jigsaw::Ground { surface: &ground, solid: &ground },
                blocks,
                base,
            );
        }
    }

    /// Spawners, vaults and loot containers in the chunk at `cpos`.
    pub fn features(&self, g: &Generator, cpos: IVec3) -> Vec<(IVec3, Feature)> {
        let mut out = Vec::new();
        if g.generation < Generation::V3 || g.dimension != Dimension::Overworld {
            return out;
        }
        let base = cpos * CHUNK_SIZE_I;
        let inside =
            |p: IVec3| (p - base).cmpge(IVec3::ZERO).all() && (p - base).cmplt(IVec3::splat(CHUNK_SIZE_I)).all();
        let min = IVec2::new(base.x, base.z);
        for c in self.around(g, min, min + IVec2::splat(CHUNK_SIZE_I - 1)) {
            out.extend(c.marked.get_or_init(|| c.markers()).iter().filter(|(p, _)| inside(*p)).copied());
            let lib = c.library();
            for piece in &c.pieces {
                if !jigsaw_meets(&piece.bounds, base) {
                    continue;
                }
                let t = &lib.templates[piece.template as usize];
                let sherds = SherdPot::of(&t.name).filter(|_| g.generation >= Generation::V10);
                let single = t
                    .cells
                    .iter()
                    .map(|cell| (cell.pos, cell.spec))
                    .chain(t.fills.iter().filter(|(a, b, _)| a == b).map(|(a, _, spec)| (*a, *spec)));
                for (pos, spec) in single {
                    if let (Some(pot), Base::Block(b) | Base::LootIn(_, b)) = (sherds, spec.base)
                        && super::utilities::decorated_pot_of(b).is_some()
                        && inside(piece.world(pos))
                    {
                        out.push((piece.world(pos), Feature::SherdPot(pot)));
                    }
                    if let Base::Block(b) = spec.base
                        && super::trial::vault(b).is_some()
                    {
                        let p = piece.world(pos);
                        if inside(p) {
                            out.push((p, Feature::TrialVault));
                        }
                    }
                }
            }
        }
        out
    }

    /// Whether `p` lies inside a generated chamber piece.
    pub fn holds(&self, g: &Generator, p: IVec3) -> bool {
        if g.generation < Generation::V3 || g.dimension != Dimension::Overworld || p.y > 64 {
            return false;
        }
        let c = IVec2::new(p.x, p.z);
        self.around(g, c, c).iter().any(|ch| ch.holds(p))
    }

    pub fn nearest(&self, g: &Generator, origin: IVec2, max_blocks: i32) -> Option<IVec3> {
        if g.generation < Generation::V3 || g.dimension != Dimension::Overworld {
            return None;
        }
        super::structure::nearest_in_regions(SPACING, origin, max_blocks, |r| self.get(g, r).map(|s| s.at))
    }
}

fn jigsaw_meets(b: &Bounds, base: IVec3) -> bool {
    let top = base + IVec3::splat(CHUNK_SIZE_I - 1);
    b.min.cmple(top).all() && b.max.cmpge(base).all()
}

pub mod catalogue;

#[cfg(test)]
mod tests;
