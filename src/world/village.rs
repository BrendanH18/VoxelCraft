//! Surface villages: terrain-projected, connector-driven pieces in five biome
//! palettes. Placement matches Java 1.21 random_spread; piece artwork is an
//! original compact pool rather than a copy of Minecraft's NBT templates.
//!
//! Generation 3 worlds build villages with the jigsaw assembler
//! ([`super::jigsaw`]) from the templates in `jigsaw/village.txt`; older
//! generations keep the hand-grown layout below, unchanged. Generation 4
//! (v0.15 Track G) uses Java 26.3's village pools and connector graph with
//! an original template for every Java location ([`catalogue`]): profession
//! buildings with their fixed job sites, meeting points with bells, streets,
//! farms, pens with animals, lamps, decorations, the residents Java's spawn
//! pieces place, and the abandoned variant (Java's zombie town centres, 4
//! in 204 by weight).

pub mod catalogue;

use super::block::{Block, Facing};
use super::chunk::{CHUNK_SIZE_I, CHUNK_VOLUME};
use super::fortress::Feature;
use super::jigsaw::{self, Placed};
use super::structure::{Bounds, Oriented, Paint, Rng};
use super::structure_search::Target;
use super::terrain::Generation;
use super::terrain::{Biome, Dimension, Generator, SEA_LEVEL};
use super::world_type::StructureSet;
use crate::enchant::JavaRandom;
use glam::{IVec2, IVec3};
use rustc_hash::FxHashMap;
use std::sync::{Arc, Mutex};

pub const SPACING: i32 = 34;
pub const SEPARATION: i32 = 8;
pub const SALT: u64 = 10_387_312;
const REGION: i32 = SPACING * 16;
const REACH: i32 = 80;
const EXTENT: i32 = REACH + 12;
const CACHE_LIMIT: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Style {
    Plains,
    Desert,
    Savanna,
    Taiga,
    Snowy,
}
impl Style {
    pub fn of(b: Biome) -> Option<Self> {
        Some(match b {
            Biome::Plains | Biome::Meadow => Self::Plains,
            Biome::Desert => Self::Desert,
            Biome::Savanna => Self::Savanna,
            Biome::Taiga => Self::Taiga,
            Biome::SnowyPlains => Self::Snowy,
            _ => return None,
        })
    }
    /// R8b (GEN-05b): the village style whose biomes hold the centre of the
    /// start piece's box (`JigsawPlacement.addPieces`' stub: its middle
    /// column, `(min + max) / 2`, at its `WORLD_SURFACE_WG` first free
    /// height; `isValidBiome` reads that quart's noise biome).
    fn at_start(g: &Generator, b: Bounds) -> Option<Self> {
        let (x, z) = ((b.min.x + b.max.x) / 2, (b.min.z + b.max.z) / 2);
        let y = surface(g, x, z) + 1;
        Self::of(g.structure_biome(IVec3::new(x, y.div_euclid(4) * 4, z)))
    }
    fn materials(self) -> (Block, Block, Block) {
        match self {
            Self::Desert => (Block::SANDSTONE, Block::SANDSTONE, Block::SANDSTONE),
            Self::Savanna => (Block::ACACIA_LOG, Block::ACACIA_PLANKS, Block::TERRACOTTA),
            Self::Taiga | Self::Snowy => (Block::SPRUCE_LOG, Block::SPRUCE_PLANKS, Block::COBBLESTONE),
            Self::Plains => (Block::LOG, Block::PLANKS, Block::COBBLESTONE),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Meeting,
    Street,
    House,
    Farm,
}
#[derive(Clone, Debug)]
pub struct Piece {
    pub kind: Kind,
    pub bounds: Bounds,
    pub facing: Facing,
    pub job: Block,
    seed: u64,
}
impl Oriented for Piece {
    fn facing(&self) -> Facing {
        self.facing
    }
    fn bounds(&self) -> &Bounds {
        &self.bounds
    }
}
pub struct Village {
    pub center: IVec3,
    pub style: Style,
    /// Generation 4: placed from the [`catalogue`] library.
    pub v4: bool,
    /// Generation 4's block entities and residents, worked out once.
    v4_cache: Vec<(IVec3, Feature)>,
    /// Generations 1 and 2: the hand-grown layout.
    pub pieces: Vec<Piece>,
    /// Generation 3: templates placed by the jigsaw assembler.
    pub placed: Vec<Placed>,
    pub bounds: Bounds,
}
struct Builder<'a> {
    generator: &'a Generator,
    center: IVec3,
    rng: Rng,
    pieces: Vec<Piece>,
}
// Available Java profession sites. Farm pieces add composters separately.
const JOBS: [Block; 12] = [
    Block::COMPOSTER,
    Block::BARREL,
    Block::SMOKER,
    Block::BLAST_FURNACE,
    Block::CARTOGRAPHY_TABLE,
    Block::FLETCHING_TABLE,
    Block::GRINDSTONE,
    Block::LECTERN,
    Block::LOOM,
    Block::STONECUTTER,
    Block::SMITHING_TABLE,
    Block::BREWING_STAND,
];
impl Builder<'_> {
    fn add(&mut self, kind: Kind, door: IVec3, facing: Facing) -> Option<usize> {
        if (door.x - self.center.x).abs() > REACH || (door.z - self.center.z).abs() > REACH {
            return None;
        }
        let (size, off) = match kind {
            Kind::Street => (IVec3::new(3, 5, 11), -1),
            Kind::House => (IVec3::new(7, 7, 7), -3),
            Kind::Farm => (IVec3::new(9, 3, 9), -4),
            Kind::Meeting => unreachable!(),
        };
        let mut bounds = Bounds::oriented(door, IVec3::new(off, 0, 0), size, facing);
        if self.pieces.iter().any(|p| horizontal_intersects(&p.bounds, &bounds)) {
            return None;
        }
        let middle = (bounds.min + bounds.max) / 2;
        let col = self.generator.column(middle.x, middle.z);
        if col.height <= SEA_LEVEL || col.biome.is_watery() || col.biome.is_swamp() {
            return None;
        }
        // Rigid buildings sit at their entrance level, terrain is filled below.
        // Reject cliffs rather than constructing inaccessible floating houses.
        let entry = self.generator.column(door.x, door.z).height;
        if kind != Kind::Street && (entry - door.y + 1).abs() > 1 {
            return None;
        }
        let y = entry + 1;
        let mut low = y;
        let mut high = y;
        for x in [bounds.min.x, bounds.max.x] {
            for z in [bounds.min.z, bounds.max.z] {
                let h = self.generator.column(x, z).height + 1;
                low = low.min(h);
                high = high.max(h);
            }
        }
        if high - low > if kind == Kind::Street { 6 } else { 3 } {
            return None;
        }
        bounds.min.y = if kind == Kind::Street { low } else { y };
        bounds.max.y = if kind == Kind::Street { high + 4 } else { y + size.y - 1 };
        let job = JOBS[self.rng.below(JOBS.len() as u32) as usize];
        self.pieces.push(Piece { kind, bounds, facing, job, seed: self.rng.next_u64() });
        Some(self.pieces.len() - 1)
    }
    fn grow(mut self, style: Style) -> Village {
        let mut pending = Vec::new();
        for f in Facing::ALL {
            let d = f.offset();
            pending.push((self.center + d * 5, f, 1));
        }
        while let Some((door, facing, depth)) = pending.pop() {
            let Some(i) = self.add(Kind::Street, door, facing) else { continue };
            let branch = (depth < 6 && self.rng.below(3) == 0).then(|| self.rng.below(2) == 0);
            for off in [2, 8] {
                for side in [true, false] {
                    if off == 8 && branch == Some(side) {
                        continue;
                    }
                    let (mut at, f) = self.pieces[i].side(side, 0, off);
                    // Terrain-projected road sets the connector's ground level.
                    at.y = self.generator.column(at.x - f.offset().x, at.z - f.offset().z).height + 1;
                    let kind = if self.rng.below(5) == 0 { Kind::Farm } else { Kind::House };
                    self.add(kind, at, f);
                }
            }
            if depth < 6 {
                let (mut at, f) = self.pieces[i].ahead(1, 0);
                at.y = self.generator.column(at.x, at.z).height + 1;
                if self.rng.below(4) != 0 {
                    pending.push((at, f, depth + 1));
                }
                if let Some(side) = branch {
                    let (mut at, f) = self.pieces[i].side(side, 0, 8);
                    at.y = self.generator.column(at.x, at.z).height + 1;
                    pending.push((at, f, depth + 1));
                }
            }
        }
        let bounds = self.pieces.iter().fold(self.pieces[0].bounds, |a, p| a.union(&p.bounds));
        Village {
            center: self.center,
            style,
            v4: false,
            v4_cache: Vec::new(),
            pieces: self.pieces,
            placed: Vec::new(),
            bounds,
        }
    }
}
fn horizontal_intersects(a: &Bounds, b: &Bounds) -> bool {
    a.min.x <= b.max.x && a.max.x >= b.min.x && a.min.z <= b.max.z && a.max.z >= b.min.z
}
/// Java's village jigsaw settings: size 6, 80 blocks from the centre.
const SETTINGS: jigsaw::Settings =
    jigsaw::Settings { start_pool: "village/town_centers", max_depth: 6, max_distance: 80 };

/// Names looked up once (`Block::from_name` scans every state).
struct Named {
    oak_stairs: Block,
    spruce_stairs: Block,
    acacia_stairs: Block,
    sandstone_stairs: Block,
    spruce_fence: Block,
    acacia_fence: Block,
    smooth_sandstone: Block,
    cut_sandstone: Block,
}

fn named() -> &'static Named {
    static NAMED: std::sync::OnceLock<Named> = std::sync::OnceLock::new();
    NAMED.get_or_init(|| {
        let b = |n: &str| Block::from_name(n).unwrap_or_else(|| panic!("no block {n}"));
        Named {
            oak_stairs: b("oak stairs"),
            spruce_stairs: b("spruce stairs"),
            acacia_stairs: b("acacia stairs"),
            sandstone_stairs: b("sandstone stairs"),
            spruce_fence: b("spruce fence"),
            acacia_fence: b("acacia fence"),
            smooth_sandstone: b("smooth sandstone"),
            cut_sandstone: b("cut sandstone"),
        }
    })
}

impl Style {
    /// The block a template `$role` stands for in this style.
    fn role(self, role: &str) -> Option<Block> {
        let n = named();
        let (log, planks, stone) = self.materials();
        Some(match (role, self) {
            ("path", _) => Block::DIRT_PATH,
            ("foundation", Self::Savanna) => Block::TERRACOTTA,
            ("foundation", _) => stone,
            ("planks", Self::Desert) => n.smooth_sandstone,
            ("planks", _) => planks,
            ("log", Self::Desert) => n.cut_sandstone,
            ("log", _) => log,
            ("fence", Self::Taiga | Self::Snowy) => n.spruce_fence,
            ("fence", Self::Savanna) => n.acacia_fence,
            ("fence", _) => Block::OAK_FENCE,
            ("light", _) => super::mount_states::LANTERN,
            ("roof_stairs", Self::Plains) => n.oak_stairs,
            ("roof_stairs", Self::Desert) => n.sandstone_stairs,
            ("roof_stairs", Self::Savanna) => n.acacia_stairs,
            ("roof_stairs", Self::Taiga | Self::Snowy) => n.spruce_stairs,
            ("ridge", Self::Snowy) => Block::SNOW,
            ("ridge", Self::Desert) => Block::SANDSTONE,
            ("ridge", _) => planks,
            ("cap", Self::Snowy) => super::overworld_blocks::SNOW_LAYER,
            ("cap", _) => return None,
            ("ground", Self::Desert) => Block::SAND,
            ("ground", Self::Snowy) => Block::SNOWY_GRASS,
            ("ground", _) => Block::GRASS,
            _ => return None,
        })
    }
}

impl jigsaw::Palette for Style {
    fn clear_above(&self) -> i32 {
        0
    }
    fn role(&self, role: &str) -> Option<Block> {
        Style::role(*self, role)
    }
    fn job(&self, piece: &Placed) -> Block {
        JOBS[(piece.seed % JOBS.len() as u64) as usize]
    }
    fn crop(&self, hash: u64) -> Block {
        let age = (hash % 8) as u8;
        match (hash >> 8) % 4 {
            0 => Block::wheat(age),
            1 => Block::crop(super::block::Crop::Carrot, age),
            2 => Block::crop(super::block::Crop::Potato, age),
            _ => Block::crop(super::block::Crop::Beetroot, age % 4),
        }
    }
    /// Streets cross water on planks, like Java's street processors.
    fn on_water(&self, block: Block) -> Block {
        if block == Block::DIRT_PATH { self.materials().1 } else { block }
    }
}

impl Style {
    /// Java's start pool for this style's village structure.
    pub fn start_pool(self) -> &'static str {
        match self {
            Style::Plains => "village/plains/town_centers",
            Style::Desert => "village/desert/town_centers",
            Style::Savanna => "village/savanna/town_centers",
            Style::Taiga => "village/taiga/town_centers",
            Style::Snowy => "village/snowy/town_centers",
        }
    }
}

/// Generation 4's palette: each piece's Java processor list, and feature
/// elements (trees, piles) that only fill air and plants, as Java's
/// features do.
struct V4Palette(Style);

/// The compiled processor list of each of the catalogue's list indices.
fn v4_processors() -> &'static [Option<&'static jigsaw::rules::Compiled>] {
    static LISTS: std::sync::OnceLock<Vec<Option<&'static jigsaw::rules::Compiled>>> = std::sync::OnceLock::new();
    LISTS.get_or_init(|| catalogue::library().processor_lists.iter().map(|n| jigsaw::rules::list(n)).collect())
}

impl jigsaw::Palette for V4Palette {
    fn clear_above(&self) -> i32 {
        0
    }
    fn role(&self, role: &str) -> Option<Block> {
        match role {
            "foundation" => self.0.role("foundation"),
            _ => None,
        }
    }
    fn process_at(&self, block: Block, at: IVec3, piece: &Placed, existing: Block) -> Option<Block> {
        let t = &catalogue::library().templates[piece.template as usize];
        if t.overhang > 0 && existing != Block::AIR && !existing.is_replaceable() {
            return None;
        }
        match t.processors.and_then(|i| v4_processors()[i as usize]) {
            Some(list) => list.apply(block, at, existing),
            None => Some(block),
        }
    }
}

/// R8 (GEN-05b): generation 7's palette: generation 4's, with each Java
/// template's door wood (one per style in the 26.3 jar: oak in plains,
/// jungle in the desert, acacia in the savanna, spruce in the taiga and
/// snowy villages) and bed colours (`village/java_beds.txt`). Where a Java
/// template mixes two colours, each bed takes one of them by its foot's
/// position, as the original templates place their beds where Java's
/// don't stand.
struct V7Palette(Style);

/// R8c: whether the glass pane at cell `q` of catalogue template `template`
/// stands straight: joined north and south only, or east and west only, to
/// what `IronBarsBlock.attachsTo` joins in the template (panes, glass and
/// full blocks, the palette's materials among them), as Java's template
/// saves its panes' connections.
fn straight_pane(template: u16, q: IVec3) -> bool {
    type Joins = std::sync::Arc<rustc_hash::FxHashSet<IVec3>>;
    static JOINS: std::sync::OnceLock<std::sync::Mutex<FxHashMap<u16, Joins>>> = std::sync::OnceLock::new();
    let joins = {
        let mut cache = JOINS.get_or_init(Default::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        std::sync::Arc::clone(cache.entry(template).or_insert_with(|| {
            let t = &catalogue::library().templates[template as usize];
            let joins = |spec: &jigsaw::Spec| match spec.base {
                jigsaw::Base::Block(b) => {
                    b.is_glass_pane() || b == Block::GLASS || b.stained_glass_color().is_some() || b.is_opaque()
                }
                jigsaw::Base::Role(_) => true,
                _ => false,
            };
            let mut cells: FxHashMap<IVec3, bool> = FxHashMap::default();
            for (a, b, spec) in &t.fills {
                for x in a.x..=b.x {
                    for y in a.y..=b.y {
                        for z in a.z..=b.z {
                            cells.insert(IVec3::new(x, y, z), joins(spec));
                        }
                    }
                }
            }
            for c in &t.cells {
                cells.insert(c.pos, joins(&c.spec));
            }
            std::sync::Arc::new(cells.into_iter().filter(|&(_, j)| j).map(|(p, _)| p).collect())
        }))
    };
    let [n, s, e, w] = [-IVec3::Z, IVec3::Z, IVec3::X, -IVec3::X].map(|d| joins.contains(&(q + d)));
    (n && s && !e && !w) || (e && w && !n && !s)
}

/// R8c: the placed feature a generation 4+ piece places as a patch, if it
/// is one of the village feature elements Java places that way.
fn patch_name(piece: &Placed) -> Option<&'static str> {
    let name = catalogue::library().templates[piece.template as usize].name.strip_prefix("feature:")?;
    Generator::is_village_patch(name).then_some(name)
}

/// Each Java village template's bed colours.
fn java_beds() -> &'static FxHashMap<&'static str, Vec<crate::color::DyeColor>> {
    static BEDS: std::sync::OnceLock<FxHashMap<&'static str, Vec<crate::color::DyeColor>>> = std::sync::OnceLock::new();
    BEDS.get_or_init(|| {
        include_str!("village/java_beds.txt")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .map(|l| {
                let mut words = l.split(' ');
                let name = words.next().unwrap();
                let colours = words
                    .map(|w| {
                        let w = w.replace('_', " ");
                        *crate::color::DyeColor::ALL
                            .iter()
                            .find(|c| c.adjective() == w)
                            .unwrap_or_else(|| panic!("bed colour {w}"))
                    })
                    .collect();
                (name, colours)
            })
            .collect()
    })
}

impl jigsaw::Palette for V7Palette {
    fn clear_above(&self) -> i32 {
        V4Palette(self.0).clear_above()
    }
    fn role(&self, role: &str) -> Option<Block> {
        V4Palette(self.0).role(role)
    }
    fn process_at(&self, block: Block, at: IVec3, piece: &Placed, existing: Block) -> Option<Block> {
        // R8c: a plant patch element is placed as Java's feature after the
        // pieces ([`Village::paint`]), not as its catalogue cell.
        if patch_name(piece).is_some() {
            return None;
        }
        // R8c: the abandoned villages' `blockstate_match` turns only straight
        // panes brown, as Java's template saves each pane's connections.
        let t = &catalogue::library().templates[piece.template as usize];
        if block.is_glass_pane()
            && let Some(list) = t.processors.and_then(|i| v4_processors()[i as usize])
        {
            if t.overhang > 0 && existing != Block::AIR && !existing.is_replaceable() {
                return None;
            }
            let local = jigsaw::rotate(at - piece.origin, (4 - piece.rotation % 4) % 4);
            return list.apply_pane(block, at, existing, straight_pane(piece.template, local));
        }
        V4Palette(self.0).process_at(block, at, piece, existing)
    }
    fn door(&self, facing: Facing, upper: bool) -> Block {
        let wood = match self.0 {
            Style::Plains => return Block::door(facing, false, upper),
            Style::Desert => 3,
            Style::Savanna => 4,
            Style::Taiga | Style::Snowy => 1,
        };
        super::forms::wood_id(wood, if upper { 22 } else { 14 + facing as u16 })
    }
    fn bed(&self, piece: &Placed, foot: IVec3, head: bool) -> Block {
        let name = catalogue::library().templates[piece.template as usize].name.as_str();
        let colour = match java_beds().get(name).map(Vec::as_slice) {
            Some([one]) => *one,
            Some(several @ [_, _, ..]) => {
                several[(super::noise::hash3(foot.x, foot.y, foot.z, 0xBED) % several.len() as u64) as usize]
            }
            _ => crate::color::DyeColor::Red,
        };
        Block::colored_bed(colour, head)
    }
}

/// A resident of Java's village spawn pieces (`villagers`, `animals`,
/// `cats`, `iron_golem`, `camel` pools), as the template names it:
/// `id[:profession:type][:baby][:variant][:persistent]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resident {
    Villager {
        nitwit: bool,
        baby: bool,
    },
    ZombieVillager {
        nitwit: bool,
    },
    /// A cat of `cat_spawner::VARIANTS` index.
    Cat(u8),
    IronGolem,
    Cow,
    Pig,
    Sheep,
    /// A horse of Java's `Variant`: coat in the low byte, markings above.
    Horse(u16),
    Camel,
    /// An `armor_stand` marker as generations 4 to 6 list it (never spawned).
    ArmorStand,
    /// R8 (GEN-05b): a generation 7 armor stand: its index among its
    /// template's `armor_stand` markers and the piece's turn (Java's taiga
    /// armorer house holds two, an iron helmet's and an iron chestplate's).
    PosedArmorStand {
        stand: u8,
        rotation: u8,
    },
}

impl Resident {
    pub fn parse(name: &str) -> Option<Resident> {
        let parts: Vec<&str> = name.split(':').collect();
        Some(match parts[0] {
            "villager" => Resident::Villager { nitwit: parts.get(1) == Some(&"nitwit"), baby: parts.contains(&"baby") },
            "zombie_villager" => Resident::ZombieVillager { nitwit: parts.get(1) == Some(&"nitwit") },
            "cat" => Resident::Cat(
                crate::entity::cat_spawner::VARIANTS.iter().position(|v| Some(v) == parts.get(1)).unwrap_or(0) as u8,
            ),
            "iron_golem" => Resident::IronGolem,
            "cow" => Resident::Cow,
            "pig" => Resident::Pig,
            "sheep" => Resident::Sheep,
            "horse" => Resident::Horse(parts.get(1).and_then(|v| v.parse().ok()).unwrap_or(0)),
            "camel" => Resident::Camel,
            "armor_stand" => Resident::ArmorStand,
            _ => return None,
        })
    }
}

/// The top block of a column, water included.
fn surface(g: &Generator, x: i32, z: i32) -> i32 {
    g.column(x, z).height.max(g.sea_surface())
}

impl Village {
    /// [`Style::at_start`] of the village as it stands.
    #[cfg(test)]
    fn start_style(&self, g: &Generator) -> Option<Style> {
        Style::at_start(g, self.placed.first()?.bounds)
    }

    /// What generation 4 and later assemble from. Generation 11 has Java
    /// 26.4's connector names; the templates (and so painting through
    /// `library`) are the same.
    fn templates(g: &Generator) -> &'static jigsaw::Library {
        if g.generation >= Generation::V11 { catalogue::library_v11() } else { catalogue::library() }
    }

    fn generate(g: &Generator, center: IVec3, style: Style, seed: u64) -> Self {
        if g.generation >= Generation::V4 {
            let lib = Self::templates(g);
            let settings = jigsaw::Settings { start_pool: style.start_pool(), max_depth: 6, max_distance: 80 };
            let at = IVec2::new(center.x, center.z);
            let placed = if g.generation >= Generation::V7 {
                jigsaw::assemble_adapted(lib, &settings, at, &|x, z| surface(g, x, z), seed)
            } else {
                jigsaw::assemble_enveloped(lib, &settings, at, &|x, z| surface(g, x, z), seed, &|ps, p| {
                    g.beard_fit(lib, ps, p)
                })
            };
            let bounds = placed
                .iter()
                .map(|p| p.bounds)
                .reduce(|a, b| a.union(&b))
                .unwrap_or(Bounds { min: center, max: center });
            let mut v = Village { center, style, v4: true, v4_cache: Vec::new(), pieces: Vec::new(), placed, bounds };
            v.v4_cache = v.v4_features(g.generation >= Generation::V7).collect();
            return v;
        }
        if g.generation >= Generation::V3 {
            let lib = jigsaw::villages();
            let placed = jigsaw::assemble_enveloped(
                lib,
                &SETTINGS,
                IVec2::new(center.x, center.z),
                &|x, z| surface(g, x, z),
                seed,
                &|ps, p| g.beard_fit(lib, ps, p),
            );
            let bounds = placed
                .iter()
                .map(|p| p.bounds)
                .reduce(|a, b| a.union(&b))
                .unwrap_or(Bounds { min: center, max: center });
            return Village { center, style, v4: false, v4_cache: Vec::new(), pieces: Vec::new(), placed, bounds };
        }
        let bounds = Bounds { min: center - IVec3::new(4, 0, 4), max: center + IVec3::new(4, 6, 4) };
        let meeting = Piece { kind: Kind::Meeting, bounds, facing: Facing::South, job: Block::BELL, seed };
        Builder { generator: g, center, rng: Rng(seed), pieces: vec![meeting] }.grow(style)
    }
    /// The template library the village was placed from.
    pub fn library(&self) -> &'static jigsaw::Library {
        if self.v4 { catalogue::library() } else { jigsaw::villages() }
    }

    /// Whether this is an abandoned (zombie) village: Java's zombie town
    /// centres, which lead only to zombie pools.
    pub fn abandoned(&self) -> bool {
        self.v4
            && self
                .placed
                .first()
                .is_some_and(|p| self.library().templates[p.template as usize].name.contains("/zombie/"))
    }

    /// Every bed (its head) of a generated house. Generation 4 villages
    /// house no one by bed: Java's residents come from spawn pieces.
    pub fn homes(&self) -> Vec<IVec3> {
        if self.v4 {
            return self
                .v4_cache
                .iter()
                .filter_map(|&(at, f)| matches!(f, Feature::VillageBed).then_some(at))
                .collect();
        }
        if !self.placed.is_empty() {
            return self.features().filter_map(|(at, f)| matches!(f, Feature::VillageHome(_)).then_some(at)).collect();
        }
        self.pieces.iter().filter(|p| p.kind == Kind::House).map(|p| p.world(1, 0, 4)).collect()
    }

    /// Generation 4's block entities and residents: loot containers with
    /// their Java tables, job sites (for their block entities), bed heads
    /// and the residents of Java's spawn pieces.
    fn v4_features(&self, posed: bool) -> impl Iterator<Item = (IVec3, Feature)> + '_ {
        let lib = catalogue::library();
        let surface = |_: i32, _: i32| 0;
        let markers = jigsaw::markers(lib, &self.placed, &surface).into_iter().filter_map(move |m| match m {
            jigsaw::Marker::Loot(at, table, seed) => {
                // The library's own copy of the name lives for the program.
                let table: &'static str = lib.loot.iter().find(|l| l.as_str() == table)?.as_str();
                Some((at, Feature::StructureLoot(seed, table.strip_prefix("chests/").unwrap_or(table))))
            }
            jigsaw::Marker::Mob(at, name) if !posed || name != "armor_stand" => {
                Resident::parse(name).map(|r| (at, Feature::VillageResident(r)))
            }
            jigsaw::Marker::Mob(..) | jigsaw::Marker::Spawner(..) => None,
        });
        // Generation 7's armor stands carry their index in the piece and
        // its turn.
        let stands = self.placed.iter().filter(move |_| posed).flat_map(move |p| {
            let t = &lib.templates[p.template as usize];
            t.mobs.iter().filter(|(_, name)| name == "armor_stand").enumerate().map(move |(i, (c, _))| {
                let stand = Resident::PosedArmorStand { stand: i as u8, rotation: p.rotation };
                (p.world(*c), Feature::VillageResident(stand))
            })
        });
        let markers = markers.chain(stands);
        let blocks = self.placed.iter().flat_map(move |p| {
            lib.templates[p.template as usize].cells.iter().filter_map(move |c| match c.spec.base {
                jigsaw::Base::Block(b) if JOBS.contains(&b.base()) || b.base() == Block::BELL => {
                    Some((p.world(c.pos), Feature::VillageWorkstation(b.base())))
                }
                jigsaw::Base::BedHead => Some((p.world(c.pos), Feature::VillageBed)),
                _ => None,
            })
        });
        markers.chain(blocks)
    }

    /// Block entities and homes of a generation 3 village: chests, job
    /// sites and beds, wherever they are.
    fn features(&self) -> Box<dyn Iterator<Item = (IVec3, Feature)> + '_> {
        if self.v4 {
            return Box::new(self.v4_cache.iter().copied());
        }
        let lib = jigsaw::villages();
        Box::new(self.placed.iter().flat_map(move |p| {
            let t = &lib.templates[p.template as usize];
            let cells = t.cells.iter().filter_map(move |c| match c.spec.base {
                jigsaw::Base::Chest => {
                    let at = p.world(c.pos);
                    Some((at, Feature::VillageChest(super::noise::hash3(at.x, at.y, at.z, p.seed), self.style)))
                }
                jigsaw::Base::Job => {
                    Some((p.world(c.pos), Feature::VillageWorkstation(jigsaw::Palette::job(&self.style, p))))
                }
                _ => None,
            });
            let homes = t.homes.iter().map(move |&(bed, spawn)| (p.world(bed), Feature::VillageHome(p.world(spawn))));
            cells.chain(homes)
        }))
    }

    /// R8c (generation 7): the plant patches of the village's feature
    /// elements (`FeaturePoolElement.place` with Java's placed features:
    /// `flower_plain`, `patch_berry_bush`, `patch_taiga_grass`,
    /// `patch_cactus`) that reach the chunk at `base`, in piece order, on
    /// the pieces painted before them.
    fn place_patches(&self, g: &Generator, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
        let covered = |q: IVec3| self.placed.iter().any(|p| patch_name(p).is_none() && p.bounds.contains(q));
        for p in &self.placed {
            let Some(name) = patch_name(p) else { continue };
            let o = p.bounds.min;
            // Seven blocks across, three up or down, and a cactus' four.
            let reach = |v: i32, lo: i32, below: i32, above: i32| v + above >= lo && v - below < lo + CHUNK_SIZE_I;
            if !reach(o.x, base.x, 7, 7) || !reach(o.z, base.z, 7, 7) || !reach(o.y, base.y, 3, 7) {
                continue;
            }
            g.place_village_patch(name, o, p.seed ^ 0x9A7C_F10E, blocks, base, &covered);
        }
    }

    fn paint(&self, g: &Generator, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
        if self.v4 {
            let surface = |x: i32, z: i32| g.terrain_column(x, z).height.max(g.sea_surface());
            let solid = |x: i32, z: i32| g.terrain_column(x, z).height;
            let ground = jigsaw::Ground { surface: &surface, solid: &solid };
            let (v4, v7) = (V4Palette(self.style), V7Palette(self.style));
            let palette: &dyn jigsaw::Palette =
                if g.generation >= Generation::V7 { &jigsaw::NoFoundation(&v7) } else { &v4 };
            jigsaw::paint(catalogue::library(), &self.placed, palette, &ground, blocks, base);
            if g.generation >= Generation::V7 {
                self.place_patches(g, blocks, base);
            }
            return;
        }
        if !self.placed.is_empty() {
            let surface = |x: i32, z: i32| g.terrain_column(x, z).height.max(g.sea_surface());
            let solid = |x: i32, z: i32| g.terrain_column(x, z).height;
            let ground = jigsaw::Ground { surface: &surface, solid: &solid };
            jigsaw::paint(jigsaw::villages(), &self.placed, &self.style, &ground, blocks, base);
            return;
        }
        let chunk = Bounds { min: base, max: base + IVec3::splat(CHUNK_SIZE_I - 1) };
        let (log, planks, stone) = self.style.materials();
        for piece in &self.pieces {
            if !horizontal_intersects(&piece.bounds, &chunk) {
                continue;
            }
            if piece.kind == Kind::Street {
                for z in piece.bounds.min.z.max(chunk.min.z)..=piece.bounds.max.z.min(chunk.max.z) {
                    for x in piece.bounds.min.x.max(chunk.min.x)..=piece.bounds.max.x.min(chunk.max.x) {
                        let y = g.column(x, z).height;
                        for wy in y..=y + 3 {
                            if !(base.y..base.y + CHUNK_SIZE_I).contains(&wy) {
                                continue;
                            }
                            let i = super::chunk::index(
                                (x - base.x) as usize,
                                (wy - base.y) as usize,
                                (z - base.z) as usize,
                            );
                            blocks[i] = if wy == y { Block::DIRT_PATH } else { Block::AIR };
                        }
                    }
                }
                continue;
            }
            let ground =
                |x: i32, z: i32, from: i32, to: i32| from > g.column(x, z).height && to > g.column(x, z).height;
            let mut p = Paint { blocks, base, top: chunk.max, piece, open: &ground, pillar: stone, floor: 1 };
            match piece.kind {
                Kind::Meeting => {
                    p.fill(0, 0, 0, 8, 30, 8, Block::AIR);
                    p.fill(0, -1, 0, 8, -1, 8, Block::DIRT_PATH);
                    // A covered well and bell at the gathering point.
                    p.fill(2, -1, 2, 6, -1, 6, stone);
                    p.fill(3, -1, 3, 5, -1, 5, Block::WATER);
                    for x in [2, 6] {
                        for z in [2, 6] {
                            p.fill(x, 0, z, x, 3, z, Block::OAK_FENCE);
                        }
                    }
                    p.fill(2, 4, 2, 6, 4, 6, planks);
                    p.set(1, 0, 4, Block::BELL);
                    for x in 0..=8 {
                        for z in 0..=8 {
                            p.column_down(x, -2, z);
                        }
                    }
                }
                Kind::Farm => {
                    p.fill(0, 0, 0, 8, 30, 8, Block::AIR);
                    p.fill(0, -1, 0, 8, -1, 8, log);
                    p.fill(1, -1, 1, 7, -1, 7, Block::WET_FARMLAND);
                    p.fill(4, -1, 1, 4, -1, 7, Block::WATER);
                    for x in 1..=7 {
                        for z in 1..=7 {
                            if x != 4 {
                                let age = (super::noise::hash3(x, 0, z, piece.seed) % 8) as u8;
                                let crop = match (piece.seed + x as u64) % 3 {
                                    0 => Block::wheat(age),
                                    1 => Block::crop(super::block::Crop::Carrot, age),
                                    _ => Block::crop(super::block::Crop::Potato, age),
                                };
                                p.set(x, 0, z, crop);
                            }
                        }
                    }
                    p.set(0, 0, 4, Block::COMPOSTER);
                    p.set(8, 0, 7, Block::HAY_BALE);
                    for x in 0..=8 {
                        for z in 0..=8 {
                            p.column_down(x, -2, z);
                        }
                    }
                }
                Kind::House => {
                    p.fill(0, 0, 0, 6, 30, 6, Block::AIR);
                    p.fill(0, -1, 0, 6, -1, 6, stone);
                    p.fill(0, 0, 0, 6, 3, 6, planks);
                    p.fill(1, 0, 1, 5, 3, 5, Block::AIR);
                    for x in [0, 6] {
                        for z in [0, 6] {
                            p.fill(x, 0, z, x, 3, z, log);
                        }
                    }
                    p.fill(0, 1, 2, 0, 2, 3, Block::GLASS_PANE);
                    p.fill(6, 1, 2, 6, 2, 3, Block::GLASS_PANE);
                    p.fill(2, 1, 6, 3, 2, 6, Block::GLASS_PANE);
                    p.set(3, 0, 0, Block::AIR);
                    p.set(3, 1, 0, Block::AIR);
                    let door = Block::door(piece.facing.opposite(), false, false);
                    p.set(3, 0, 0, door);
                    p.set(3, 1, 0, Block::door(piece.facing.opposite(), false, true));
                    if self.style == Style::Desert {
                        p.fill(0, 4, 0, 6, 4, 6, stone);
                    } else {
                        for x in 0..=6 {
                            let h = 4 + x.min(6 - x) / 2;
                            p.fill(x, h, 0, x, h, 6, if self.style == Style::Snowy { Block::SNOW } else { planks });
                            if x > 0 && x < 6 {
                                p.fill(x, 4, 0, x, h, 0, planks);
                                p.fill(x, 4, 6, x, h, 6, planks);
                            }
                        }
                    }
                    // Beds follow the piece's +z axis (head beyond foot).
                    p.set(1, 0, 3, Block::BED_FOOT);
                    p.set(1, 0, 4, Block::BED_HEAD);
                    p.set(5, 0, 4, p.facing(piece.job, Facing::West));
                    p.set(5, 0, 2, p.facing(Block::CHEST, Facing::North));
                    p.set(2, 0, 5, Block::TORCH);
                    // Lamp beside the doorway without intersecting the street.
                    p.fill(6, 0, 0, 6, 2, 0, Block::OAK_FENCE);
                    p.set(6, 3, 0, Block::GLOWSTONE);
                    for x in 0..=6 {
                        for z in 0..=6 {
                            p.column_down(x, -2, z);
                        }
                    }
                }
                Kind::Street => unreachable!(),
            }
        }
    }
}
pub struct Villages {
    seed: u64,
    cache: Mutex<FxHashMap<IVec2, Option<Arc<Village>>>>,
}
impl Villages {
    pub fn new(seed: u64) -> Self {
        Self { seed, cache: Mutex::new(FxHashMap::default()) }
    }
    /// Java WorldgenRandom.setLargeFeatureWithSalt + linear spread (16-block chunks).
    pub fn candidate(&self, region: IVec2) -> IVec2 {
        let seed = self
            .seed
            .wrapping_add((region.x as i64).wrapping_mul(341_873_128_712) as u64)
            .wrapping_add((region.y as i64).wrapping_mul(132_897_987_541) as u64)
            .wrapping_add(SALT);
        let mut r = JavaRandom::new(seed as i64);
        (region * SPACING + IVec2::new(r.next_bounded(SPACING - SEPARATION), r.next_bounded(SPACING - SEPARATION))) * 16
    }
    fn start(&self, g: &Generator, region: IVec2) -> Option<(IVec3, Style)> {
        if g.shape != Dimension::Overworld || !g.allows(StructureSet::Villages) {
            return None;
        }
        let at = self.candidate(region);
        let c = g.column(at.x, at.y);
        // Where the sea has biomes of its own, land under it is none of
        // theirs; Java asks for no height, so that they stand on the water of
        // a world of one biome too.
        if !g.dry_start(c.height) {
            return None;
        }
        let origin = IVec3::new(at.x, surface(g, at.x, at.y) + 1, at.y);
        if g.generation >= Generation::V7 && g.explicit_biomes().is_some() {
            // The five start pools can project onto different quarts.
            // Try the equal-weight entries in StructureSet order until
            // a centre passes, even if the chunk corner has no village.
            use Style::*;
            let mut styles = vec![Plains, Desert, Savanna, Snowy, Taiga];
            let mut order = super::java_pieces::large_feature_random(g.seed, at / 16);
            let (lib, seed) = (Village::templates(g), self.layout_seed(region));
            while !styles.is_empty() {
                let style = styles.remove(order.next_bounded(styles.len() as i32) as usize);
                if let Some(b) = jigsaw::start_box(lib, style.start_pool(), at, seed)
                    && Style::at_start(g, b) == Some(style)
                {
                    return Some((origin, style));
                }
            }
            return None;
        }
        let biome = if g.explicit_biomes().is_some() { g.structure_biome(origin) } else { c.biome };
        Some((origin, Style::of(biome)?))
    }
    fn layout_seed(&self, region: IVec2) -> u64 {
        super::noise::hash3(region.x, 0, region.y, self.seed ^ SALT)
    }
    /// Where the village of placement region `region` starts and which kind
    /// it is, without building it. Before generation 7 the ground may still
    /// turn it away as it is built.
    fn styled(&self, g: &Generator, region: IVec2) -> Option<(IVec3, Style)> {
        let (at, first) = self.start(g, region)?;
        if g.generation < Generation::V7 || g.explicit_biomes().is_some() {
            return Some((at, first));
        }
        // R8b (GEN-05b): `Structure.isValidBiome` at the start piece's
        // centre. Java tries each village structure of the set
        // (`tryGenerateStructure`); the one whose biomes hold its start
        // piece's centre is built, so a village whose centre lies in another
        // village biome takes that style.
        let (lib, seed) = (Village::templates(g), self.layout_seed(region));
        let there = |style: Style| {
            let b = jigsaw::start_box(lib, style.start_pool(), IVec2::new(at.x, at.z), seed)?;
            Style::at_start(g, b)
        };
        let second = there(first)?;
        (second == first || there(second) == Some(second)).then_some((at, second))
    }
    pub fn get(&self, g: &Generator, region: IVec2) -> Option<Arc<Village>> {
        if let Some(v) = self.cache.lock().unwrap().get(&region) {
            return v.clone();
        }
        let v = self
            .styled(g, region)
            .map(|(at, style)| Arc::new(Village::generate(g, at, style, self.layout_seed(region))))
            .filter(|v| g.generation < Generation::V3 || !v.placed.is_empty());
        let mut cache = self.cache.lock().unwrap();
        if cache.len() >= CACHE_LIMIT
            && let Some(key) = cache.keys().next().copied()
        {
            cache.remove(&key);
        }
        cache.entry(region).or_insert(v).clone()
    }
    pub(in crate::world) fn terrain_pieces(
        &self,
        g: &Generator,
        base: IVec3,
        mut f: impl FnMut(&jigsaw::Library, &[Placed]),
    ) {
        self.visit_margin(g, base, 13, |v| f(v.library(), &v.placed));
    }
    fn visit(&self, g: &Generator, base: IVec3, f: impl FnMut(&Village)) {
        self.visit_margin(g, base, 0, f);
    }
    fn visit_margin(&self, g: &Generator, base: IVec3, margin: i32, mut f: impl FnMut(&Village)) {
        let extent = EXTENT + margin;
        if g.shape != Dimension::Overworld || !g.allows(StructureSet::Villages) {
            return;
        }
        for z in (base.z - extent).div_euclid(REGION)..=(base.z + CHUNK_SIZE_I - 1 + extent).div_euclid(REGION) {
            for x in (base.x - extent).div_euclid(REGION)..=(base.x + CHUNK_SIZE_I - 1 + extent).div_euclid(REGION) {
                let region = IVec2::new(x, z);
                let at = self.candidate(region);
                if at.x + extent < base.x
                    || at.x - extent >= base.x + CHUNK_SIZE_I
                    || at.y + extent < base.z
                    || at.y - extent >= base.z + CHUNK_SIZE_I
                {
                    continue;
                }
                if let Some(v) = self.get(g, region) {
                    f(&v);
                }
            }
        }
    }
    pub fn paint(&self, g: &Generator, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
        self.visit(g, base, |v| v.paint(g, blocks, base));
    }
    /// The chest inherits the loot table of its own house's job, even when
    /// the job block belongs to an adjacent chunk.
    pub fn cartographer_chest(&self, g: &Generator, chest: IVec3) -> bool {
        let mut found = false;
        self.visit(g, chest, |v| {
            if v.v4 {
                return;
            }
            for piece in &v.placed {
                if jigsaw::Palette::job(&v.style, piece) == Block::CARTOGRAPHY_TABLE
                    && jigsaw::villages().templates[piece.template as usize]
                        .cells
                        .iter()
                        .any(|c| matches!(c.spec.base, jigsaw::Base::Chest) && piece.world(c.pos) == chest)
                {
                    found = true;
                }
            }
            for piece in &v.pieces {
                if piece.kind == Kind::House && piece.job == Block::CARTOGRAPHY_TABLE && piece.world(5, 0, 2) == chest {
                    found = true;
                }
            }
        });
        found
    }
    pub fn features(&self, g: &Generator, cpos: IVec3) -> Vec<(IVec3, Feature)> {
        let base = cpos * CHUNK_SIZE_I;
        let bounds = Bounds { min: base, max: base + IVec3::splat(CHUNK_SIZE_I - 1) };
        let mut out = Vec::new();
        self.visit(g, base, |v| {
            out.extend(v.features().filter(|(at, _)| bounds.contains(*at)));
            for p in &v.pieces {
                if p.kind == Kind::House {
                    let home = p.world(1, 0, 4);
                    if bounds.contains(home) {
                        out.push((home, Feature::VillageHome(p.world(3, 0, 3))));
                    }
                    let chest = p.world(5, 0, 2);
                    if bounds.contains(chest) {
                        out.push((chest, Feature::VillageChest(p.seed, v.style)));
                    }
                    let job = p.world(5, 0, 4);
                    if bounds.contains(job) {
                        out.push((job, Feature::VillageWorkstation(p.job)));
                    }
                }
            }
        });
        out
    }
    /// Outpost exclusion is against potential village placement chunks,
    /// even when that village's biome would reject the actual build.
    pub(super) fn near(&self, at: IVec2, radius_chunks: i32) -> bool {
        let chunk = at.div_euclid(IVec2::splat(16));
        let lo = ((chunk - IVec2::splat(radius_chunks)) * 16).div_euclid(IVec2::splat(REGION));
        let hi = ((chunk + IVec2::splat(radius_chunks)) * 16).div_euclid(IVec2::splat(REGION));
        (lo.y..=hi.y).any(|z| {
            (lo.x..=hi.x).any(|x| {
                let village = self.candidate(IVec2::new(x, z)).div_euclid(IVec2::splat(16));
                (village - chunk).abs().max_element() <= radius_chunks
            })
        })
    }

    /// The chunk the village of placement region `region` starts in, if one
    /// (of `style`) generates there.
    pub(super) fn start_in(&self, g: &Generator, region: IVec2, style: Option<Style>) -> Option<IVec2> {
        let (at, _) = self.styled(g, region).filter(|s| style.is_none_or(|want| want == s.1))?;
        // Only generations 3 to 6 fit the start piece to the ground.
        let fitted = (Generation::V3..Generation::V7).contains(&g.generation);
        (!fitted || self.get(g, region).is_some()).then(|| IVec2::new(at.x, at.z).div_euclid(IVec2::splat(16)))
    }

    /// Where a map to a village of `style` leads.
    pub fn locate_style(&self, g: &Generator, from: IVec3, style: Style, max_rings: i32) -> Option<IVec3> {
        super::structure_search::find(g, &[Target::Village(Some(style))], from, max_rings, &|_| false)
    }
    pub fn nearest(&self, g: &Generator, from: IVec3) -> Option<IVec3> {
        if g.shape != Dimension::Overworld {
            return None;
        }
        let region = IVec2::new(from.x.div_euclid(REGION), from.z.div_euclid(REGION));
        let mut best = None;
        let mut distance = i64::MAX;
        for ring in 0i32..=24 {
            for z in -ring..=ring {
                for x in -ring..=ring {
                    if x.abs() != ring && z.abs() != ring {
                        continue;
                    }
                    if let Some((at, _)) = self.start(g, region + IVec2::new(x, z))
                        && (g.generation < Generation::V3 || self.get(g, region + IVec2::new(x, z)).is_some())
                    {
                        let dx = at.x as i64 - from.x as i64;
                        let dz = at.z as i64 - from.z as i64;
                        let d = dx * dx + dz * dz;
                        if d < distance {
                            best = Some(at);
                            distance = d;
                        }
                    }
                }
            }
            // Every candidate beyond this ring is at least this far away.
            if ring > 0 && i64::from((ring - 1) * REGION).pow(2) > distance {
                break;
            }
        }
        best
    }
}

pub fn loot(seed: u64, style: Style) -> super::chest::Chest {
    super::loot::table(
        seed,
        match style {
            Style::Plains => "village/village_plains_house",
            Style::Desert => "village/village_desert_house",
            Style::Savanna => "village/village_savanna_house",
            Style::Taiga => "village/village_taiga_house",
            Style::Snowy => "village/village_snowy_house",
        },
    )
}

#[cfg(test)]
mod pane_tests {
    //! v1.0 second gap round R8c (GEN-05b): the abandoned villages' brown
    //! panes, generation 7.
    use super::*;

    /// R8c: generation 7 villages with a plant patch element near the
    /// origin (for captures; run with `--ignored --nocapture`).
    #[test]
    #[ignore]
    fn patch_capture_spots() {
        for seed in [12345u64, 42, 7] {
            let g = Generator::with_generation(seed, Dimension::Overworld, Generation::V7);
            let Some(at) = g.villages.nearest(&g, IVec3::ZERO) else { continue };
            let region = IVec2::new(at.x, at.z).div_euclid(IVec2::splat(16 * SPACING));
            let Some(v) = g.villages.get(&g, region) else { continue };
            for p in &v.placed {
                if let Some(name) = patch_name(p) {
                    eprintln!("seed {seed} village {at} {:?}: {name} at {}", v.style, p.bounds.min);
                }
            }
        }
    }

    /// `zombie_plains`' rules: a pane that escapes the cobweb (half of
    /// them, by `Mth.getSeed`) turns brown only when it stands straight; a
    /// corner or lone pane stays clear. Generation 4 to 6's `apply` keeps
    /// turning every one brown.
    #[test]
    fn only_straight_panes_turn_brown() {
        let list = jigsaw::rules::list("zombie_plains").expect("the list");
        let pane = Block::from_name("glass pane").expect("glass pane");
        let brown = list
            .apply(pane, IVec3::ZERO, Block::AIR)
            .into_iter()
            .chain((1..64).filter_map(|x| list.apply(pane, IVec3::new(x, 70, 0), Block::AIR)))
            .find(|&b| b != pane && b.stained_pane_color().is_some())
            .expect("a brown pane");
        let (mut straight, mut bent, mut cobwebs) = (0, 0, 0);
        for x in 0..64 {
            let at = IVec3::new(x, 70, 3);
            let s = list.apply_pane(pane, at, Block::AIR, true).unwrap();
            let b = list.apply_pane(pane, at, Block::AIR, false).unwrap();
            if s == Block::COBWEB {
                assert_eq!(b, Block::COBWEB, "the cobweb draws first");
                cobwebs += 1;
                continue;
            }
            assert_eq!(s, brown);
            assert_eq!(b, pane);
            straight += 1;
            bent += 1;
        }
        assert!(cobwebs > 10 && straight > 10 && bent > 10);
        // In the catalogue, some of an abandoned house's panes stand
        // straight between two joins and some don't.
        let lib = catalogue::library();
        let (mut yes, mut no) = (0, 0);
        for (i, t) in lib.templates.iter().enumerate() {
            if !t.name.contains("zombie") {
                continue;
            }
            for c in &t.cells {
                if matches!(c.spec.base, jigsaw::Base::Block(b) if b.is_glass_pane()) {
                    if straight_pane(i as u16, c.pos) { yes += 1 } else { no += 1 }
                }
            }
        }
        assert!(yes > 0, "{yes} straight, {no} not");
    }
}

#[cfg(test)]
mod tests {
    /// Fixed 45×45 placement-cell census per seed, paired with the unchanged
    /// assembler, not a locate-biased sample. Run remotely with --ignored.
    #[test]
    #[ignore]
    fn terrain_envelope_availability() {
        for seed in [42, 12345, 2024] {
            let g = Generator::with_generation(seed, Dimension::Overworld, Generation::V3);
            let (mut before, mut after, mut old_pieces, mut new_pieces, mut lost, mut small) = (0, 0, 0, 0, 0, 0);
            for z in -22..=22 {
                for x in -22..=22 {
                    let r = IVec2::new(x, z);
                    let Some((at, _)) = g.villages.start(&g, r) else { continue };
                    let old = jigsaw::assemble(
                        jigsaw::villages(),
                        &SETTINGS,
                        IVec2::new(at.x, at.z),
                        &|x, z| surface(&g, x, z),
                        super::super::noise::hash3(x, 0, z, seed ^ SALT),
                    );
                    before += 1;
                    old_pieces += old.len();
                    if let Some(v) = g.villages.get(&g, r) {
                        after += 1;
                        new_pieces += v.placed.len();
                        let houses = |ps: &[Placed]| {
                            ps.iter()
                                .filter(|p| !jigsaw::villages().templates[p.template as usize].homes.is_empty())
                                .count()
                        };
                        if houses(&old) >= 2 && houses(&v.placed) < 2 {
                            lost += 1;
                        }
                        if houses(&v.placed) < 2 {
                            small += 1;
                        }
                    } else {
                        lost += 1;
                    }
                }
            }
            println!(
                "seed {seed}: 2025 cells; villages {before} -> {after}, pieces {old_pieces} -> {new_pieces}, mean {:.3} -> {:.3}; lost/shrunk {lost}, after below two houses {small}",
                old_pieces as f64 / before as f64,
                new_pieces as f64 / after as f64
            );
            assert!(lost * 3 <= before, "more than a third lost or shrunk: {lost}/{before}");
        }
    }

    use super::super::chunk::index;
    use super::*;

    fn generator(generation: Generation) -> Generator {
        Generator::with_generation(42, Dimension::Overworld, generation)
    }

    /// Chests, job sites and beds of a village, whichever generation built it.
    fn all_features(v: &Village) -> Vec<(IVec3, Feature)> {
        let mut out: Vec<_> = v.features().collect();
        for p in v.pieces.iter().filter(|p| p.kind == Kind::House) {
            out.push((p.world(1, 0, 4), Feature::VillageHome(p.world(3, 0, 3))));
            out.push((p.world(5, 0, 2), Feature::VillageChest(p.seed, v.style)));
            out.push((p.world(5, 0, 4), Feature::VillageWorkstation(p.job)));
        }
        out
    }

    #[test]
    fn placement_uses_java_spacing_separation_and_signed_regions() {
        let v = Villages::new(42);
        for z in -4..=4 {
            for x in -4..=4 {
                let at = v.candidate(IVec2::new(x, z)) / 16 - IVec2::new(x, z) * 34;
                assert!(at.cmpge(IVec2::ZERO).all() && at.cmplt(IVec2::splat(26)).all());
            }
        }
        assert_eq!(v.candidate(IVec2::ZERO), IVec2::new(144, 176));
    }

    #[test]
    fn all_five_biomes_have_connected_non_overlapping_villages() {
        for generation in [Generation::V2, Generation::V3] {
            let g = generator(generation);
            let mut found = [false; 5];
            for z in -12..=12 {
                for x in -12..=12 {
                    let Some(v) = g.villages.get(&g, IVec2::new(x, z)) else { continue };
                    let first = !found[v.style as usize];
                    found[v.style as usize] = true;
                    if generation >= Generation::V3 {
                        assert!(v.pieces.is_empty());
                        // Java checks whole boxes, so pieces may share columns at
                        // different heights but never a block.
                        for (i, a) in v.placed.iter().enumerate() {
                            for b in &v.placed[i + 1..] {
                                assert!(!a.bounds.intersects(&b.bounds));
                            }
                        }
                        assert!(v.placed.iter().all(|p| (p.bounds.min.x - v.center.x).abs() <= EXTENT
                            && (p.bounds.max.z - v.center.z).abs() <= EXTENT));
                    } else {
                        assert!(v.placed.is_empty());
                        for (i, a) in v.pieces.iter().enumerate() {
                            for b in &v.pieces[i + 1..] {
                                assert!(!horizontal_intersects(&a.bounds, &b.bounds));
                            }
                        }
                        assert!(v.pieces.iter().all(|p| (p.bounds.min.x - v.center.x).abs() <= EXTENT
                            && (p.bounds.min.z - v.center.z).abs() <= EXTENT));
                    }
                    if first {
                        let pieces = v.pieces.len() + v.placed.len();
                        println!(
                            "{generation:?} village {:?}: {} {} {}, {pieces} pieces, {} beds",
                            v.style,
                            v.center.x,
                            v.center.y,
                            v.center.z,
                            v.homes().len()
                        );
                    }
                }
            }
            assert!(found.into_iter().all(|v| v), "{generation:?}");
            assert_eq!(
                g.villages.nearest(&Generator::with_generation(42, Dimension::Nether, generation), IVec3::ZERO),
                None
            );
            let at = g.villages.nearest(&g, IVec3::ZERO).unwrap();
            assert!(Style::of(g.column(at.x, at.z).biome).is_some());
        }
    }

    #[test]
    fn generation_3_villages_have_homes_jobs_and_chests_on_average() {
        let g = generator(Generation::V3);
        let (mut villages, mut beds, mut chests, mut jobs) = (0, 0, 0, 0);
        for z in -8..=8 {
            for x in -8..=8 {
                let Some(v) = g.villages.get(&g, IVec2::new(x, z)) else { continue };
                villages += 1;
                for (_, f) in v.features() {
                    match f {
                        Feature::VillageHome(_) => beds += 1,
                        Feature::VillageChest(..) => chests += 1,
                        Feature::VillageWorkstation(_) => jobs += 1,
                        _ => {}
                    }
                }
            }
        }
        println!("{villages} villages: {beds} beds, {chests} chests, {jobs} job sites");
        assert!(villages >= 10);
        assert!(beds >= villages * 3, "{beds} beds in {villages} villages");
        assert!(chests >= villages && jobs >= villages);
    }

    fn ground(g: &Generator, base: IVec3) -> Box<[Block; CHUNK_VOLUME]> {
        let mut b = super::super::chunk::ChunkData::new_dense(Block::AIR);
        for z in 0..32 {
            for x in 0..32 {
                let h = g.column(base.x + x, base.z + z).height;
                for y in 0..32 {
                    if base.y + y <= h {
                        b[index(x as usize, y as usize, z as usize)] = Block::STONE;
                    }
                }
            }
        }
        b
    }

    #[test]
    fn village_painting_agrees_in_overlapping_chunks_and_preserves_features() {
        for generation in [Generation::V2, Generation::V3] {
            let g = generator(generation);
            let at = g.villages.nearest(&g, IVec3::ZERO).unwrap();
            let region = IVec2::new(at.x.div_euclid(REGION), at.z.div_euclid(REGION));
            let v = g.villages.get(&g, region).unwrap();
            for offset in [IVec3::new(-12, -8, -12), IVec3::new(5, -3, -20), IVec3::new(-30, -2, 7)] {
                let base = v.center + offset;
                let next = base + IVec3::new(1, 1, 1);
                let mut a = ground(&g, base);
                let mut b = ground(&g, next);
                v.paint(&g, &mut a, base);
                v.paint(&g, &mut b, next);
                for y in 1..32 {
                    for z in 1..32 {
                        for x in 1..32 {
                            assert_eq!(a[index(x, y, z)], b[index(x - 1, y - 1, z - 1)], "{generation:?} {x} {y} {z}");
                        }
                    }
                }
            }
            let features = all_features(&v);
            assert!(features.iter().any(|f| matches!(f.1, Feature::VillageHome(_))));
            for (at, f) in features {
                let want = match f {
                    Feature::VillageHome(_) => Block::BED_HEAD,
                    Feature::VillageChest(..) => Block::CHEST,
                    Feature::VillageWorkstation(job) => job,
                    _ => continue,
                };
                let c = super::super::chunk::chunk_of(at);
                let data = g.generate(c);
                let l = super::super::chunk::local_of(at);
                assert_eq!(
                    data.get(l.x as usize, l.y as usize, l.z as usize).base(),
                    want,
                    "{generation:?} {f:?} at {at}"
                );
            }
            let before = (v.pieces.len(), v.placed.clone());
            g.villages.cache.lock().unwrap().clear();
            let again = g.villages.get(&g, region).unwrap();
            assert_eq!((again.pieces.len(), again.placed.clone()), before);
        }
    }

    /// Preserve the original review's overlap geometry even though the
    /// placement envelope now rejects those steep starts, and also check
    /// ordinary generation at the surviving nearest villages.
    #[test]
    fn generation_3_streets_never_replace_house_contents() {
        for (seed, review) in [
            (12345, Some(IVec3::new(5230, 111, -1829))),
            (2024, Some(IVec3::new(3651, 70, 818))),
            (12345, None),
            (2024, None),
        ] {
            let g = Generator::with_generation(seed, Dimension::Overworld, Generation::V3);
            let at = review.unwrap_or_else(|| g.villages.nearest(&g, IVec3::ZERO).unwrap());
            let region = IVec2::new(at.x.div_euclid(REGION), at.z.div_euclid(REGION));
            let v = if review.is_some() {
                let (center, style) = g.villages.start(&g, region).expect("review start biome");
                let placed = jigsaw::assemble(
                    jigsaw::villages(),
                    &SETTINGS,
                    IVec2::new(center.x, center.z),
                    &|x, z| surface(&g, x, z),
                    super::super::noise::hash3(region.x, 0, region.y, seed ^ SALT),
                );
                let bounds = placed.iter().map(|p| p.bounds).reduce(|a, b| a.union(&b)).unwrap();
                Arc::new(Village { center, style, v4: false, v4_cache: Vec::new(), pieces: Vec::new(), placed, bounds })
            } else {
                g.villages.get(&g, region).unwrap()
            };
            let features: Vec<_> = v.features().collect();
            assert!(!features.is_empty());
            if let Some(spot) = review {
                assert!(features.iter().any(|(at, _)| *at == spot), "seed {seed}: review feature {spot}");
            }
            for (at, f) in features {
                let want = match f {
                    Feature::VillageHome(_) => Block::BED_HEAD,
                    Feature::VillageChest(..) => Block::CHEST,
                    Feature::VillageWorkstation(job) => job,
                    _ => continue,
                };
                let pos = super::super::chunk::chunk_of(at);
                let data = if review.is_some() {
                    let mut blocks = super::super::chunk::ChunkData::new_dense(Block::AIR);
                    v.paint(&g, &mut blocks, pos * CHUNK_SIZE_I);
                    super::super::chunk::ChunkData::from_dense(blocks)
                } else {
                    g.generate(pos)
                };
                let l = super::super::chunk::local_of(at);
                assert_eq!(
                    data.get(l.x as usize, l.y as usize, l.z as usize).base(),
                    want,
                    "seed {seed}: {f:?} at {at}"
                );
            }
        }
    }

    #[test]
    fn generation_3_streets_bridge_water_on_planks() {
        let lib = jigsaw::villages();
        let street = lib.templates.iter().position(|t| t.name == "village/street_short").unwrap() as u16;
        let t = &lib.templates[street as usize];
        let base = IVec3::new(0, 32, 0);
        let origin = IVec3::new(4, 0, 4);
        let placed = Placed {
            template: street,
            origin,
            rotation: 0,
            bounds: Bounds { min: origin, max: origin + t.size - IVec3::ONE },
            depth: 0,
            ground_y: origin.y,
            junctions: None,
            seed: 1,
        };
        let surface = |_: i32, z: i32| if z < 7 { 40 } else { 45 };
        let solid = |_: i32, z: i32| if z < 7 { 36 } else { 45 };
        let mut blocks = super::super::chunk::ChunkData::new_dense(Block::AIR);
        jigsaw::paint(
            lib,
            &[placed],
            &Style::Taiga,
            &jigsaw::Ground { surface: &surface, solid: &solid },
            &mut blocks,
            base,
        );
        let at = |x: i32, y: i32, z: i32| blocks[index(x as usize, (y - base.y) as usize, z as usize)];
        assert_eq!(at(5, 40, 5), Block::SPRUCE_PLANKS, "over water");
        assert_eq!(at(5, 45, 8), Block::DIRT_PATH, "on land");
    }

    #[test]
    fn village_loot_is_seeded_and_follows_java_counts() {
        for style in [Style::Plains, Style::Desert, Style::Savanna, Style::Taiga, Style::Snowy] {
            for seed in 0..100 {
                let a = loot(seed, style);
                assert_eq!(a, loot(seed, style));
                assert!(a.slots.iter().flatten().all(|s| s.count > 0 && s.count <= 7));
            }
        }
    }

    #[test]
    fn every_style_resolves_every_role() {
        let lib = jigsaw::villages();
        for style in [Style::Plains, Style::Desert, Style::Savanna, Style::Taiga, Style::Snowy] {
            for role in &lib.roles {
                if role != "cap" {
                    assert!(style.role(role).is_some(), "{style:?} has no {role}");
                }
            }
            assert!(style.role("roof_stairs").unwrap().stairs_base().is_some());
        }
    }
}

#[cfg(test)]
mod registration_tests {
    use super::*;
    #[test]
    fn generated_containers_work_and_saved_empty_chests_never_refill() {
        for generation in [Generation::V2, Generation::V3] {
            let g = Arc::new(Generator::with_generation(42, Dimension::Overworld, generation));
            let at = g.villages.nearest(&g, IVec3::ZERO).unwrap();
            let v = g.villages.get(&g, IVec2::new(at.x.div_euclid(REGION), at.z.div_euclid(REGION))).unwrap();
            let mut world = super::super::World::new_headless(Arc::clone(&g), Default::default(), 1);
            let mut chests = 0;
            for (at, f) in g
                .villages
                .features(&g, IVec3::ZERO)
                .into_iter()
                .chain(v.homes().iter().flat_map(|&h| g.villages.features(&g, super::super::chunk::chunk_of(h))))
            {
                let c = super::super::chunk::chunk_of(at);
                world.register_structure_features(c, &g.generate(c));
                match f {
                    Feature::VillageChest(..) => {
                        chests += 1;
                        assert!(world.chest(at).is_some(), "{generation:?} chest at {at}");
                        world.chest_mut(at).unwrap().slots.fill(None);
                        let saved = world.chests_to_string();
                        let mut other = super::super::World::new_headless(Arc::clone(&g), Default::default(), 1);
                        other.load_chests(&saved);
                        other.register_structure_features(c, &g.generate(c));
                        assert!(other.chest(at).unwrap().slots.iter().all(Option::is_none));
                    }
                    Feature::VillageWorkstation(job) => {
                        if super::super::furnace::is_furnace(job) {
                            assert_eq!(world.furnace(at).unwrap().kind, super::super::furnace::FurnaceKind::of(job));
                        }
                        if job == Block::BARREL {
                            assert!(world.chest(at).is_some());
                        }
                    }
                    _ => {}
                }
            }
            assert!(chests > 0, "{generation:?}: no chests checked");
        }
    }

    /// v0.15 Track G: generation 4's chests take Java's tables (the house
    /// and profession tables), fill when their chunk registers, and stay
    /// empty once looted, across a save and reload.
    #[test]
    fn generation_4_chests_fill_from_javas_tables_and_never_refill() {
        let g = Arc::new(Generator::with_generation(42, Dimension::Overworld, Generation::V4));
        let mut tables = std::collections::BTreeSet::new();
        let mut checked = 0;
        for z in -6..=6 {
            for x in -6..=6 {
                let Some(v) = g.villages.get(&g, IVec2::new(x, z)) else { continue };
                let mut world = super::super::World::new_headless(Arc::clone(&g), Default::default(), 1);
                for &(at, f) in &v.v4_cache {
                    let Feature::StructureLoot(_, table) = f else { continue };
                    let c = super::super::chunk::chunk_of(at);
                    world.register_structure_features(c, &g.generate(c));
                    let chest = world.chest(at).unwrap_or_else(|| panic!("no chest for {table} at {at}"));
                    assert!(chest.slots.iter().any(Option::is_some), "{table} at {at} is empty");
                    tables.insert(table);
                    world.chest_mut(at).unwrap().slots.fill(None);
                    let saved = world.chests_to_string();
                    let mut other = super::super::World::new_headless(Arc::clone(&g), Default::default(), 1);
                    other.load_chests(&saved);
                    other.register_structure_features(c, &g.generate(c));
                    assert!(other.chest(at).unwrap().slots.iter().all(Option::is_none), "{table} refilled");
                    checked += 1;
                }
                if checked >= 12 {
                    break;
                }
            }
        }
        println!("{checked} generation 4 chests from {tables:?}");
        assert!(checked > 0);
        assert!(tables.iter().all(|t| t.starts_with("village/village_")));
    }

    /// R8b (GEN-05b): every generation 7 village's start piece centre lies
    /// in a biome of its own style (`isValidBiome` at the jigsaw stub).
    #[test]
    fn generation_7_villages_stand_in_their_biome_at_the_start_piece() {
        let g7 = Generator::with_generation(42, Dimension::Overworld, Generation::V7);
        let (mut found, mut refused) = (0, 0);
        for z in -8..=8 {
            for x in -8..=8 {
                let region = IVec2::new(x, z);
                match (g7.villages.start(&g7, region), g7.villages.get(&g7, region)) {
                    (_, Some(v)) => {
                        assert_eq!(v.start_style(&g7), Some(v.style), "village in region {region}");
                        found += 1;
                    }
                    (Some(_), None) => refused += 1,
                    (None, None) => {}
                }
            }
        }
        println!("{found} generation 7 villages; {refused} candidates refused at their start piece");
        assert!(found > 5);
    }

    /// A search asks hundreds of candidates which kind they are. It answers
    /// without building one, and says what building it does.
    #[test]
    fn a_search_builds_no_village() {
        let regions = || (-7..=7).flat_map(|z| (-7..=7).map(move |x| IVec2::new(x, z)));
        let everywhere = |g: &Generator, style| regions().map(|r| g.villages.start_in(g, r, style)).collect::<Vec<_>>();
        let styles = [Style::Plains, Style::Desert, Style::Savanna, Style::Taiga, Style::Snowy];
        for generation in [Generation::V2, Generation::V7, Generation::V12] {
            let g = Generator::with_generation(42, Dimension::Overworld, generation);
            let any = everywhere(&g, None);
            let each = styles.map(|style| everywhere(&g, Some(style)));
            assert!(g.villages.cache.lock().unwrap().is_empty(), "{generation:?}");
            assert!(any.iter().flatten().count() > 5, "{generation:?}");
            for (i, region) in regions().enumerate() {
                let start =
                    |v: Arc<Village>| (IVec2::new(v.center.x, v.center.z).div_euclid(IVec2::splat(16)), v.style);
                let built = g.villages.get(&g, region).map(start);
                assert_eq!(any[i], built.map(|b| b.0), "{generation:?} {region}");
                for (style, found) in styles.iter().zip(&each) {
                    assert_eq!(
                        found[i],
                        built.filter(|b| b.1 == *style).map(|b| b.0),
                        "{generation:?} {region} {style:?}"
                    );
                }
            }
        }
    }

    /// Generations 3 to 6 drop pieces that don't fit the ground, the first
    /// among them, so there only the building tells whether there is one.
    #[test]
    fn a_search_in_an_older_world_builds_only_its_own_kind() {
        let g = Generator::with_generation(42, Dimension::Overworld, Generation::V4);
        for z in -7..=7 {
            for x in -7..=7 {
                let region = IVec2::new(x, z);
                let found = g.villages.start_in(&g, region, Some(Style::Desert));
                let built = g.villages.cache.lock().unwrap().len();
                let village = g.villages.get(&g, region);
                assert_eq!(found.is_some(), village.as_ref().is_some_and(|v| v.style == Style::Desert), "{region}");
                g.villages.cache.lock().unwrap().clear();
                assert!(built == 0 || g.villages.start(&g, region).is_some_and(|s| s.1 == Style::Desert), "{region}");
            }
        }
    }
}
