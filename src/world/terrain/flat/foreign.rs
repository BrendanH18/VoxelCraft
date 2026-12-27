//! The kinds of feature a Superflat world of a Nether or End biome runs
//! besides: fungi, vines, glowstone, blobs, debris and pillars, End stone
//! islands, chorus plants and the End's obsidian platform. Java runs a
//! biome's features in a flat world whatever dimension the biome is from.
//!
//! The Nether's and the End's own code grows them, on what the flat
//! world's features see.

use glam::{IVec2, IVec3};
use serde_json::Value;

use super::features::{FlatLevel, JAVA_CHUNK};
use crate::world::block::Block;
use crate::world::chunk::{WORLD_MAX_Y, WORLD_MIN_Y};
use crate::world::end_blocks as eb;
use crate::world::java_feature::{self as jf, JavaRandom, Level as _};
use crate::world::nether_biome_blocks::NetherWood;
use crate::world::nether_features as nf;
use crate::world::structure::Rng;

/// `FlatLevelSource.getGenDepth`.
const GEN_DEPTH: i32 = 384;

impl nf::Level for FlatLevel<'_> {
    fn block(&self, p: IVec3) -> Block {
        self.at(p)
    }

    fn place(&mut self, p: IVec3, b: Block) {
        self.set(p, b);
    }

    fn bottom(&self) -> i32 {
        WORLD_MIN_Y
    }

    fn build_height(&self) -> i32 {
        WORLD_MAX_Y
    }

    fn gen_depth(&self) -> i32 {
        GEN_DEPTH
    }

    /// Java's list of what a stem grows through, which both fungi share.
    fn fungus_replaces(&self, b: Block, stem: bool) -> bool {
        let named = |fungus: &Value| jf::in_set(&fungus["replaceable_blocks"]["blocks"], b);
        b.is_replaceable() || stem && jf::configured_named("crimson_fungus").is_some_and(named)
    }
}

/// `Feature.place` of these kinds: whether `cfg` is one, and if so whether
/// it placed anything.
pub(super) fn place(level: &mut FlatLevel, cfg: &Value, rng: &mut Rng, p: IVec3) -> Option<bool> {
    let state = |k: &str| jf::state(&cfg[k]);
    Some(match jf::bare(cfg["type"].as_str().unwrap_or("")) {
        "huge_fungus" => {
            let wood = NetherWood::ALL.into_iter().find(|w| Some(w.nylium()) == state("valid_base_block"))?;
            nf::huge_fungus(level, rng, p, wood, false)
        }
        "random_neighbor_spread" => {
            let attempts = jf::int(&cfg["attempts"], rng);
            let of = |k: &str, rng: &mut Rng| jf::int(&cfg[k], rng);
            let offset = |rng: &mut Rng| IVec3::new(of("xz_offset", rng), of("y_offset", rng), of("xz_offset", rng));
            let accepted = |b| jf::in_set(&cfg["accepted_neighbors"], b);
            nf::neighbour_spread(level, rng, p, state("block")?, accepted, attempts, offset);
            true
        }
        // Both blobs replace netherrack, as the Nether's do.
        "netherrack_replace_blobs" => {
            let radius = |k: &str| cfg["radius"][k].as_i64().unwrap_or(0) as i32;
            nf::blobs(level, rng, p, state("state")?, (radius("min_inclusive"), radius("max_inclusive")))
        }
        // Ancient debris alone, which never shows on a cave's wall.
        "scattered_ore" => {
            let size = cfg["size"].as_i64().unwrap_or(0) as i32;
            crate::world::nether_order::scattered_debris(level, rng, p, size) > 0
        }
        "end_island" => {
            for q in crate::world::end_portal::island_with(p, &mut |n| rng.next_int(n)) {
                level.set(q, Block::END_STONE);
            }
            true
        }
        "chorus_plant" => {
            if level.at(p) != Block::AIR {
                return Some(false);
            }
            // Java 26.4.1 ChorusPlantFeature checks #supports_chorus_plant.
            // As in the End, its built-in value is just End stone.
            let below = level.at(p - IVec3::Y);
            let supported = if level.generation().live_support_tags() {
                eb::supports_chorus(below)
            } else {
                below == Block::END_STONE
            };
            if !supported {
                return Some(false);
            }
            let empty = |q: IVec3| level.at(q) == Block::AIR;
            for (q, b) in eb::generate_plant(p, eb::MAX_SPREAD, &empty, &mut |n| rng.next_int(n as i32) as u32) {
                level.set(q, b);
            }
            true
        }
        // `EndPlatformFeature.createEndPlatform`.
        "end_platform" => {
            for dz in -2..=2 {
                for dx in -2..=2 {
                    for dy in -1..3 {
                        let b = if dy == -1 { Block::OBSIDIAN } else { Block::AIR };
                        level.set(p + IVec3::new(dx, dy, dz), b);
                    }
                }
            }
            true
        }
        _ => return None,
    })
}

/// `CountOnEveryLayerPlacement.modify`: `count` tries on every floor of the
/// Java chunk at `p`, from the highest down to the last where one of them
/// found ground.
pub(super) fn on_every_layer(level: &mut FlatLevel, count: &Value, rng: &mut Rng, p: IVec3, out: &mut Vec<IVec3>) {
    for layer in 0.. {
        let before = out.len();
        for _ in 0..jf::int(count, rng) {
            let (x, z) = (p.x + rng.next_int(JAVA_CHUNK), p.z + rng.next_int(JAVA_CHUNK));
            let top = level.heightmap("MOTION_BLOCKING", x, z);
            let y = nf::ground_on_layer(|y| level.at(IVec3::new(x, y, z)), top, WORLD_MIN_Y, layer);
            out.extend(y.map(|y| IVec3::new(x, y, z)));
        }
        if out.len() == before {
            return;
        }
    }
}

/// `FixedPlacement.modify`: those of `positions` in the Java chunk of `p`.
pub(super) fn fixed(positions: &Value, p: IVec3, out: &mut Vec<IVec3>) {
    let chunk = |q: IVec3| IVec2::new(q.x, q.z).div_euclid(IVec2::splat(JAVA_CHUNK));
    for at in positions.as_array().into_iter().flatten() {
        let q = IVec3::from_array(std::array::from_fn(|i| at[i].as_i64().unwrap_or(0) as i32));
        if chunk(q) == chunk(p) {
            out.push(q);
        }
    }
}

/// The Java chunks round `chunk` whose features run before its own, in order,
/// where some have to see what the others left: a chorus plant keeps clear
/// of the plants round it, a blob of a basalt delta looks further down where
/// there is one already, and a huge fungus doesn't grow on another's hat.
/// Of two chunks side by side one has to come first. Java goes by the order
/// it loads them in, the game by whether their coordinates are even, so that
/// every order makes the same land.
pub(super) fn grown_before(chunk: IVec2) -> Vec<IVec2> {
    let rank = |c: IVec2| c.x.rem_euclid(2) + 2 * c.y.rem_euclid(2);
    let round = (-1..=1).flat_map(|z| (-1..=1).map(move |x| chunk + IVec2::new(x, z)));
    let mut before: Vec<IVec2> = round.filter(|&c| rank(c) < rank(chunk)).collect();
    before.sort_by_key(|&c| rank(c));
    before
}
