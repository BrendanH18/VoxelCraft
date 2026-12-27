use std::sync::Arc;

use glam::IVec2;
use serde_json::json;

use super::*;
use crate::world::chunk::ChunkData;
use crate::world::custom_dimension::Registry;
use crate::world::terrain::{Biome, Generator};

fn level(kind: impl Into<serde_json::Value>, settings: &str, biome: &str) -> Dimension {
    let kind = kind.into();
    let text = json!({"maps:pasture":{
        "type":kind, "generator":{"type":"noise", "settings":settings,
            "biome_source":{"type":"fixed","biome":biome}}
    }})
    .to_string();
    Registry::from_text(&text).unwrap().custom()[0]
}

/// The uppermost block and the ground deliberately have different
/// labels. A surface-only lookup would never find a generation herd.
struct Habitat(Dimension);

impl BlockSource for Habitat {
    fn block(&self, p: IVec3) -> Option<Block> {
        let b = if self.0.has_ceiling() {
            match p.y {
                100..=127 => Block::BEDROCK,
                0..=31 if p.x != -1 => Block::LAVA,
                _ => Block::AIR,
            }
        } else {
            match p.y {
                70 => Block::LEAVES,
                63 => Block::GRASS,
                ..=62 => Block::STONE,
                _ => Block::AIR,
            }
        };
        Some(b)
    }
}

impl MobWorld for Habitat {
    fn loaded(&self, _: IVec3) -> bool {
        true
    }
    fn surface(&self, _: i32, _: i32) -> Option<i32> {
        Some(if self.0.has_ceiling() { 127 } else { 70 })
    }
    fn exposed(&self, p: IVec3) -> bool {
        !self.0.has_ceiling() && p.y > 63
    }
    fn generation_columns(&self, visit: &mut dyn FnMut(IVec2)) {
        for z in 0..12 {
            for x in 0..12 {
                visit(IVec2::new(x, z));
            }
        }
    }
    fn generation_dimension(&self) -> Dimension {
        self.0
    }
    fn biome(&self, _: i32, _: i32) -> Biome {
        Biome::TheVoid
    }
    fn biome_id(&self, p: IVec3) -> &'static str {
        if p.y != self.0.max_y() - 1 {
            "the_void"
        } else if self.0.shape() == Dimension::Nether {
            "nether_wastes"
        } else {
            "plains"
        }
    }
}

#[test]
fn generation_13_uses_each_builtin_herds_heightmap_and_counts_water_in_leaves() {
    use crate::world::{World, terrain::Generation};
    for generation in [Generation::V12, Generation::V13] {
        let g = Generator::with_generation(7, Dimension::Overworld, generation);
        let mut w = World::new_headless(Arc::new(g), Default::default(), 2);
        w.load_test_column(IVec2::ZERO, 63);
        let p = IVec3::new(2, 70, 9);
        let height = |world: &World, kind| generation_cell(world, Dimension::Overworld, kind, p.x, p.z).unwrap().y;
        assert!(w.set_block(p, Block::LEAVES));
        assert_eq!(height(&w, MobKind::Cow), 64);
        for kind in [MobKind::Parrot, MobKind::Ocelot] {
            assert_eq!(height(&w, kind), if generation == Generation::V12 { 64 } else { 71 });
        }
        assert!(w.set_block(p, Block::LEAVES.with_water(true)));
        assert_eq!(height(&w, MobKind::Cow), if generation == Generation::V12 { 64 } else { 71 });
    }
}

#[test]
fn generation_heightmaps_and_roof_scan_follow_the_custom_level_type() {
    let open = level("overworld", "overworld", "plains");
    let ground = Habitat(open);
    assert_eq!(generation_cell(&ground, open, MobKind::Cow, 2, 9).unwrap().y, 64);
    assert_eq!(generation_cell(&ground, open, MobKind::Parrot, 2, 9).unwrap().y, 71);
    let roof = level("the_nether", "nether", "nether_wastes");
    let cave = Habitat(roof);
    assert_eq!(generation_cell(&cave, roof, MobKind::Strider, 2, 9).unwrap().y, 31);
    // No floor above the dimension minimum. The scan must stop at y=0.
    assert_eq!(generation_cell(&cave, roof, MobKind::Strider, -1, 9).unwrap().y, 0);
    // A Nether shape without a ceiling has no roof scan. An End shape
    // disables initial herds even when its type has a ceiling.
    // The built-in End type also requests a dragon fight, which needs
    // End terrain. Change the ceiling on a valid Nether-sized type.
    let open_nether = level(
        json!({
            "min_y":0, "height":256, "logical_height":128, "coordinate_scale":8,
            "has_ceiling":false, "has_skylight":false, "has_ender_dragon_fight":false,
            "skybox":"none", "ambient_light":0.1, "infiniburn":"#minecraft:infiniburn_nether",
            "monster_spawn_block_light_limit":15, "monster_spawn_light_level":7
        }),
        "nether",
        "nether_wastes",
    );
    assert!(!open_nether.has_ceiling());
    assert_eq!(open_nether.shape(), Dimension::Nether);
    assert_eq!(generation_cell(&cave, open_nether, MobKind::Strider, 2, 9).unwrap().y, 128);
    assert!(!generation_enabled(level("the_nether", "end", "the_end")));
}

#[test]
fn custom_herds_read_the_source_at_build_height_and_populate_once() {
    let land = level("overworld", "overworld", "plains");
    let lava = level("the_nether", "nether", "nether_wastes");
    for dimension in [land, lava] {
        let w = Habitat(dimension);
        let ctx = Ctx { dimension, ..Ctx::overworld(Vec::new(), 1.) };
        let mut e = Entities::new(2);
        e.update(0.05, &w, &ctx);
        assert_eq!(e.generation_populated.len(), 144);
        assert!(!e.mobs.is_empty(), "{dimension:?}");
        assert!(
            e.mobs.iter().filter(|m| m.riding.is_none()).all(|m| (m.kind == MobKind::Strider) == (dimension == lava))
        );
        e.mobs.clear();
        e.update(0.05, &w, &ctx);
        assert!(e.mobs.is_empty());

        let mut disabled = Entities::new(2);
        disabled.generation_spawning = false;
        disabled.update(0.05, &w, &ctx);
        assert_eq!(disabled.generation_populated.len(), 144);
        assert!(disabled.mobs.is_empty());
        let saved = disabled.nether_mobs_to_string();
        let mut loaded = Entities::new(2);
        loaded.load_nether_mobs(&saved);
        assert_eq!(loaded.generation_populated, disabled.generation_populated);
        loaded.update(0.05, &w, &ctx);
        assert!(loaded.mobs.is_empty(), "turning on spawn_mobs after reload");
    }
}

#[test]
fn custom_herd_positions_follow_the_26_4_1_decoration_draws() {
    // Server WorldgenRandom(LegacyRandomSource) with seed 0. A uniform
    // group of striders uses a count draw. A herd of four pigs skips it.
    for (dimension, chunk, kind, first, next, yaw) in [
        (
            level("the_nether", "nether", "nether_wastes"),
            IVec2::new(-1, -4),
            MobKind::Strider,
            [-10., 31., -58.],
            [-9., 31., -58.],
            80.67681,
        ),
        (
            level("overworld", "overworld", "plains"),
            IVec2::new(5, -2),
            MobKind::Pig,
            [86., 64., -27.],
            [87., 64., -24.],
            44.65393,
        ),
    ] {
        let mut e = Entities::new(42);
        e.spawn_mobs_for_chunk_generation(&Habitat(dimension), chunk);
        let mut herd = e.mobs.iter().filter(|m| m.riding.is_none());
        let mob = herd.next().expect("first group member");
        assert_eq!(mob.kind, kind);
        assert_eq!(mob.pos, DVec3::from_array(first));
        assert!((crate::knockback::java_yaw_degrees(mob.yaw) - yaw).abs() < 0.0001);
        assert_eq!(herd.next().unwrap().pos, DVec3::from_array(next));
    }
}

#[test]
fn generation_retries_a_rule_failure_but_walks_after_a_border_failure() {
    use std::cell::RefCell;

    struct Floor {
        level: Dimension,
        inside: bool,
        attempts: RefCell<Vec<IVec2>>,
    }
    impl BlockSource for Floor {
        fn block(&self, p: IVec3) -> Option<Block> {
            // Stone passes ON_GROUND but fails the pig's grass check.
            Some(if p.y <= 63 { Block::STONE } else { Block::AIR })
        }
    }
    impl MobWorld for Floor {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, x: i32, z: i32) -> Option<i32> {
            self.attempts.borrow_mut().push(IVec2::new(x, z));
            Some(63)
        }
        fn exposed(&self, _: IVec3) -> bool {
            true
        }
        fn biome_id(&self, _: IVec3) -> &'static str {
            "plains"
        }
        fn generation_dimension(&self) -> Dimension {
            self.level
        }
        fn spawn_inside_border(&self, _: IVec3) -> bool {
            self.inside
        }
    }
    let mut w = Floor { level: level("overworld", "overworld", "plains"), inside: true, attempts: RefCell::default() };
    let first = IVec2::new(86, -27);
    for inside in [true, false] {
        w.inside = inside;
        let mut e = Entities::new(42);
        e.spawn_mobs_for_chunk_generation(&w, IVec2::new(5, -2));
        assert!(e.mobs.is_empty());
        let attempts = w.attempts.take();
        assert_eq!(attempts[0], first);
        assert_eq!(attempts[..4] == [first; 4], inside);
    }
}

#[test]
fn custom_herd_columns_without_skylight_still_wait_for_all_neighbours() {
    let dim = level("the_nether", "nether", "basalt_deltas");
    let g = Arc::new(Generator::for_dimension(12345, dim));
    let mut w = World::new_headless(g, Default::default(), 2);
    let air = Arc::new(ChunkData::Uniform(Block::AIR));
    let last = IVec3::new(1, 0, 1);
    for x in -1..=1 {
        for z in -1..=1 {
            for y in dim.chunk_rows() {
                let c = IVec3::new(x, y, z);
                if c != last {
                    w.insert_chunk(c, air.clone(), true);
                }
            }
        }
    }
    assert_eq!(w.generation_dimension(), dim);
    w.generation_columns(&mut |_| panic!("incomplete neighbour"));
    w.insert_chunk(last, air, true);
    let mut seen = Vec::new();
    w.generation_columns(&mut |p| seen.push(p));
    assert_eq!(seen, [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::ONE]);
}

#[test]
fn natural_spawn_lists_read_the_custom_biome_and_its_edits() {
    use category::MobCategory::Creature;
    for dim in [level("the_nether", "nether", "nether_wastes"), level("the_end", "end", "the_end")] {
        let g = Arc::new(Generator::for_dimension(12345, dim));
        let mut w = World::new_headless(g, Default::default(), 2);
        let p = IVec3::new(6, 35, 12);
        let kinds = |w: &World| {
            spawn_list(w, Creature, dim, p, &[], None).iter().filter_map(|e| e.mob.kind()).collect::<Vec<_>>()
        };
        if dim.shape() == Dimension::Nether {
            assert_eq!(kinds(&w), [MobKind::Strider]);
        } else {
            assert!(kinds(&w).is_empty());
        }
        assert_eq!(w.fill_biome(p, p, "plains", |_| true), 1);
        assert!(kinds(&w).contains(&MobKind::Cow));
        assert_eq!(w.nether_biome_at(p), None);
    }
}
