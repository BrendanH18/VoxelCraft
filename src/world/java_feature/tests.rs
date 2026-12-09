use glam::IVec3;
use rustc_hash::FxHashMap;
use serde_json::Value;

use super::*;

/// A test world: `floor` (grass over dirt over stone, or stone) up to
/// `ground`, then air, or water up to `water`; an optional cave of air
/// between two heights under the ground.
struct Flat {
    ground: i32,
    water: i32,
    cave: Option<(i32, i32)>,
    top: Block,
    set: FxHashMap<IVec3, Block>,
}

impl Flat {
    fn land() -> Self {
        Self { ground: 64, water: i32::MIN, cave: None, top: Block::GRASS, set: FxHashMap::default() }
    }

    fn cave(lo: i32, hi: i32) -> Self {
        Self { ground: 100, water: i32::MIN, cave: Some((lo, hi)), top: Block::STONE, set: FxHashMap::default() }
    }

    fn sea(floor: i32, top: Block) -> Self {
        Self { ground: floor, water: 62, cave: None, top, set: FxHashMap::default() }
    }

    fn natural(&self, p: IVec3) -> Block {
        if let Some((lo, hi)) = self.cave
            && (lo..=hi).contains(&p.y)
        {
            return Block::AIR;
        }
        if p.y > self.ground {
            return if p.y <= self.water { Block::WATER } else { Block::AIR };
        }
        if p.y == self.ground {
            return self.top;
        }
        if p.y > self.ground - 3 && self.top == Block::GRASS { Block::DIRT } else { Block::STONE }
    }

    fn count(&self, pred: impl Fn(Block) -> bool) -> usize {
        self.set.values().filter(|&&b| pred(b)).count()
    }
}

impl Level for Flat {
    fn get(&mut self, p: IVec3) -> Block {
        self.set.get(&p).copied().unwrap_or_else(|| self.natural(p))
    }
    fn set(&mut self, p: IVec3, b: Block) {
        self.set.insert(p, b);
    }
    fn ground_top(&mut self, _x: i32, _z: i32) -> i32 {
        self.ground.max(self.water) + 1
    }
}

fn cfg(name: &str) -> &'static Value {
    configured_named(name).unwrap_or_else(|| panic!("{name}"))
}

/// Every tree in the fixture grows from Java's placers on open ground: a
/// trunk of its log under leaves, inside Java's height limits.
#[test]
fn every_java_tree_grows_from_its_placers() {
    let names: Vec<String> =
        data().configured.iter().filter(|(_, v)| v["type"] == "tree").map(|(n, _)| n.clone()).collect();
    assert!(names.len() > 30, "{} trees", names.len());
    for name in names {
        let mut grew = 0;
        for seed in 0..12u64 {
            let mut level = Flat::land();
            if name.contains("mangrove") {
                level = Flat::sea(60, ob::MUD);
            }
            let mut rng = Rng(seed * 7919 + 1);
            let origin = IVec3::new(0, level.ground + 1, 0);
            let mut no_nested = |_: &Value, _: &mut dyn Level, _: &mut Rng, _: IVec3| false;
            if let Some(g) = tree::place(cfg(&name), &mut level, &mut rng, origin, &mut no_nested) {
                grew += 1;
                assert!(!g.logs.is_empty(), "{name}: logs");
                let logs = level.count(|b| b.is_log());
                let leaves = level.count(|b| b.is_leaves());
                assert!(logs > 0, "{name}: {logs} logs");
                assert!(leaves > 0 || name.contains("mushroom"), "{name}: {leaves} leaves");
                let top = level.set.keys().map(|p| p.y).max().unwrap();
                assert!(top - origin.y <= 40, "{name}: {} tall", top - origin.y);
            }
        }
        assert!(grew > 0, "{name} never grew");
    }
}

/// Java's shapes: an oak is 4–6 logs with blob foliage of radius 2 under a
/// radius 1 crown; a spruce's foliage rings narrow to its top; a giant
/// spruce has a 2 × 2 trunk and podzol round its foot.
#[test]
fn tree_shapes_follow_javas_placers() {
    let mut no_nested = |_: &Value, _: &mut dyn Level, _: &mut Rng, _: IVec3| false;
    for seed in 0..20u64 {
        let mut level = Flat::land();
        let origin = IVec3::new(0, 65, 0);
        tree::place(cfg("oak"), &mut level, &mut Rng(seed), origin, &mut no_nested).expect("an oak");
        let trunk: Vec<i32> =
            level.set.iter().filter(|(p, b)| b.is_log() && p.x == 0 && p.z == 0).map(|(p, _)| p.y).collect();
        assert!((4..=6).contains(&trunk.len()), "oak trunk {}", trunk.len());
        // The block under the trunk becomes dirt (`soil_beneath_tree`).
        assert_eq!(level.set.get(&IVec3::new(0, 64, 0)), Some(&Block::DIRT));
        let r = level.set.iter().filter(|(_, b)| b.is_leaves()).map(|(p, _)| p.x.abs().max(p.z.abs())).max().unwrap();
        assert_eq!(r, 2, "blob radius");
    }
    let mut level = Flat::land();
    tree::place(cfg("mega_spruce"), &mut level, &mut Rng(5), IVec3::new(0, 65, 0), &mut no_nested).expect("a giant");
    for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        assert!(level.set.get(&IVec3::new(dx, 66, dz)).is_some_and(|b| b.is_log()), "2 × 2 trunk");
    }
    assert!(level.count(|b| b == ob::PODZOL) > 10, "alter_ground podzol");
}

/// The huge mushrooms: a red cap rings its stem, a brown one is flat.
#[test]
fn huge_mushrooms_follow_java() {
    for seed in 0..10u64 {
        let mut level = Flat::land();
        let placed = tree::huge_mushroom(cfg("huge_red_mushroom"), &mut level, &mut Rng(seed), IVec3::new(0, 65, 0));
        assert!(placed.is_some());
        assert!(level.count(|b| b == ob::RED_MUSHROOM_BLOCK) >= 20);
        assert!(level.count(|b| b == ob::MUSHROOM_STEM) >= 4);
        let mut level = Flat::land();
        tree::huge_mushroom(cfg("huge_brown_mushroom"), &mut level, &mut Rng(seed), IVec3::new(0, 65, 0)).unwrap();
        let caps: Vec<i32> =
            level.set.iter().filter(|(_, b)| **b == ob::BROWN_MUSHROOM_BLOCK).map(|(p, _)| p.y).collect();
        assert_eq!(caps.len(), 7 * 7 - 4, "a 7 × 7 cap without corners");
        assert!(caps.windows(2).all(|w| w[0] == w[1]));
    }
}

/// The lush caves' features: a moss patch covers the floor with moss and
/// plants, the ceiling one hangs cave vines, a clay pool holds water and
/// dripleaves.
#[test]
fn lush_cave_features_follow_java() {
    let floor = IVec3::new(0, 51, 0);
    let mut level = Flat::cave(51, 60);
    assert!(place(cfg("moss_patch"), &mut level, &mut Rng(3), floor));
    assert!(level.count(|b| b == ob::MOSS_BLOCK) > 20, "moss floor");
    assert!(level.count(|b| b == ob::MOSS_CARPET || b == Block::TALL_GRASS || b == ob::AZALEA) > 5);
    let mut level = Flat::cave(51, 60);
    let mut vines = 0;
    for seed in 0..10 {
        place(cfg("moss_patch_ceiling"), &mut level, &mut Rng(seed), IVec3::new(0, 60, 0));
        vines = level.count(|b| ob::CAVE_VINES.0 <= b.0 && b.0 <= ob::CAVE_VINES_PLANT_LIT.0);
    }
    assert!(level.count(|b| b == ob::MOSS_BLOCK) > 20, "moss ceiling");
    assert!(vines > 0, "cave vines under the moss");
    let mut level = Flat::cave(51, 60);
    let mut water = 0;
    for seed in 0..10 {
        place(cfg("clay_pool_with_dripleaves"), &mut level, &mut Rng(seed), floor);
        water = level.count(|b| b == Block::WATER);
    }
    assert!(water > 0 && level.count(|b| b == Block::CLAY) > 0, "clay pools");
}

/// The dripstone caves' features: clusters lay dripstone blocks and
/// pointed dripstone between floor and ceiling; large dripstone builds
/// columns of dripstone blocks.
#[test]
fn dripstone_features_follow_java() {
    let mut level = Flat::cave(40, 55);
    for seed in 0..6 {
        place(cfg("dripstone_cluster"), &mut level, &mut Rng(seed), IVec3::new(0, 47, 0));
    }
    assert!(level.count(|b| b == ob::DRIPSTONE_BLOCK) > 10);
    assert!(level.count(|b| ob::dripstone_of(b).is_some()) > 5);
    let mut level = Flat::cave(40, 60);
    let mut any = false;
    for seed in 0..20 {
        any |= place(cfg("large_dripstone"), &mut level, &mut Rng(seed), IVec3::new(0, 50, 0));
    }
    assert!(any && level.count(|b| b == ob::DRIPSTONE_BLOCK) > 20, "large dripstone");
}

/// A deep-dark sculk patch spreads sculk and veins over the cave floor.
#[test]
fn sculk_patches_spread_from_their_origin() {
    let mut level = Flat::cave(-40, -30);
    level.top = Block::DEEPSLATE;
    for seed in 0..4 {
        place(cfg("sculk_patch_deep_dark"), &mut level, &mut Rng(seed), IVec3::new(seed as i32 * 30, -40, 0));
    }
    assert!(level.count(|b| b.canonical() == cb::SCULK) > 20, "sculk");
    assert!(level.count(|b| matches!(cb::multiface_of(b), Some((Multiface::SculkVein, _, _)))) > 5, "veins");
}

/// Warm ocean reefs: coral blocks with corals and fans on them.
#[test]
fn coral_reefs_follow_java() {
    let mut level = Flat::sea(50, Block::SAND);
    for seed in 0..20 {
        place(cfg("warm_ocean_vegetation"), &mut level, &mut Rng(seed), IVec3::new(seed as i32 * 12, 51, 0));
    }
    assert!(level.count(|b| ob::coral_of(b).is_some_and(|c| c.0 == 0)) > 20, "coral blocks");
    assert!(level.count(|b| ob::coral_of(b).is_some_and(|c| c.0 > 0)) > 5, "corals");
}

/// Bamboo grows 5 to 16 tall with leaves on top, on podzol now and then;
/// an ice spike stands on snow.
#[test]
fn bamboo_and_ice_spikes_follow_java() {
    let mut level = Flat::land();
    for seed in 0..10 {
        place(cfg("bamboo_some_podzol"), &mut level, &mut Rng(seed), IVec3::new(seed as i32 * 12, 65, 0));
    }
    assert!(level.count(|b| ob::bamboo_stalk(b).is_some()) >= 50);
    let mut level = Flat::land();
    level.top = Block::SNOW;
    assert!(place(cfg("ice_spike"), &mut level, &mut Rng(1), IVec3::new(0, 65, 0)));
    assert!(level.count(|b| b == crate::world::gadgets::PACKED_ICE) > 20);
}

/// R7c (GEN-02c): `VinesFeature` tries the up face first, so a vine under
/// a ceiling is a ceiling vine; beside a wall with open sky it is a wall
/// vine.
#[test]
fn vines_feature_hangs_under_ceilings_first() {
    let mut cave = Flat::cave(70, 72);
    let under = IVec3::new(0, 72, 0);
    assert!(place(cfg("vines"), &mut cave, &mut Rng(1), under));
    assert_eq!(cave.get(under), ob::CEILING_VINE);
    let mut land = Flat::land();
    let wall = IVec3::new(0, 66, 0);
    land.set(wall, Block::STONE);
    let beside = wall + IVec3::Z;
    assert!(place(cfg("vines"), &mut land, &mut Rng(1), beside));
    assert_eq!(land.get(beside), ob::vine(crate::world::block::Facing::North));
    assert!(!place(cfg("vines"), &mut land, &mut Rng(1), IVec3::new(5, 70, 5)), "nothing to hold");
}

/// R7c: the sulfur caves' `sulfur_spike` and `sulfur_spike_cluster` are
/// Java's speleothem features with sulfur: spikes grow from sulfur floors
/// and ceilings, and the cluster lays sulfur and its spikes.
#[test]
fn sulfur_spikes_grow_from_javas_speleothem_features() {
    let sulfur = state(&Value::String("sulfur".into())).expect("sulfur");
    let spikes = |level: &Flat| level.count(|b| crate::world::gen5_blocks::spike_of(b.canonical()).is_some());
    // A cave with sulfur floor and ceiling layers, as the sulfur caves'
    // strata give.
    let sulfur_cave = || {
        let mut cave = Flat::cave(70, 74);
        for x in -12..=12 {
            for z in -12..=12 {
                for y in [68, 69, 75, 76] {
                    cave.set(IVec3::new(x, y, z), sulfur);
                }
            }
        }
        cave
    };
    for seed in 0..8 {
        let mut cave = sulfur_cave();
        assert!(place(cfg("sulfur_spike"), &mut cave, &mut Rng(seed), IVec3::new(0, 72, 0)), "seed {seed}");
        assert!(spikes(&cave) > 0, "seed {seed}");
        assert!(cave.count(|b| ob::dripstone_of(b).is_some()) == 0, "no dripstone");
    }
    let mut grown = 0;
    for seed in 0..8 {
        let mut cave = sulfur_cave();
        if place(cfg("sulfur_spike_cluster"), &mut cave, &mut Rng(seed), IVec3::new(0, 72, 0)) {
            grown += spikes(&cave);
        }
    }
    assert!(grown > 0, "cluster spikes");
}

/// v1.9: the ice caves' `icicle_cluster` hangs Track 2's icicles from a
/// packed ice ceiling (`ceiling_only`), the one against the ice `attached`,
/// and `ice_crystal` stands Track 2's ice crystal on the floor.
#[test]
fn ice_cave_features_place_icicles_and_ice_crystals() {
    use crate::world::ice_blocks as ice;
    let packed = state(&Value::String("packed_ice".into())).expect("packed ice");
    let icy_cave = || {
        let mut cave = Flat::cave(70, 76);
        for x in -12..=12 {
            for z in -12..=12 {
                for y in [68, 69, 77, 78] {
                    cave.set(IVec3::new(x, y, z), packed);
                }
            }
        }
        cave
    };
    let mut icicles = 0;
    for seed in 0..8 {
        let mut cave = icy_cave();
        if !place(cfg("icicle_cluster"), &mut cave, &mut Rng(seed), IVec3::new(0, 73, 0)) {
            continue;
        }
        for (p, b) in cave.set.clone() {
            let Some(s) = ice::icicle_of(b) else { continue };
            icicles += 1;
            assert!(s.down, "ceiling only: {p}");
            assert_eq!(s.attached, cave.get(p + IVec3::Y) == packed, "attached against the ice at {p}");
        }
        assert!(cave.count(|b| ob::dripstone_of(b).is_some()) == 0, "no dripstone");
    }
    assert!(icicles > 0, "icicles hang from the ceiling");
    let mut cave = icy_cave();
    assert!(place(cfg("ice_crystal"), &mut cave, &mut Rng(1), IVec3::new(0, 70, 0)));
    assert_eq!(cave.get(IVec3::new(0, 70, 0)), ice::crystal_facing(IVec3::Y, false).unwrap());
}

/// Java 26.4's `below_heightmap` predicate (at the origin, never offset)
/// and `matching_fluids`' optional `state` (the fluid state's properties).
#[test]
fn below_heightmap_and_fluid_states_test_as_java_26_4() {
    let mut level = Flat::land();
    let below: Value = serde_json::json!({"type": "minecraft:below_heightmap", "heightmap": "MOTION_BLOCKING"});
    assert!(test(&below, &mut level, IVec3::new(0, 64, 0)));
    assert!(!test(&below, &mut level, IVec3::new(0, 65, 0)));
    let offset: Value =
        serde_json::json!({"type": "below_heightmap", "heightmap": "MOTION_BLOCKING", "offset": [0, -5, 0]});
    assert!(!test(&offset, &mut level, IVec3::new(0, 65, 0)), "the offset is ignored");

    let p = IVec3::new(3, 70, 3);
    let flowing = |state: Value| serde_json::json!({"type": "matching_fluids", "fluids": ["minecraft:water", "minecraft:flowing_water"], "state": state});
    level.set(p, Block::WATER);
    assert!(test(&flowing(serde_json::json!({"falling": "false"})), &mut level, p));
    assert!(!test(&flowing(serde_json::json!({"level": {"min": 1}})), &mut level, p), "a source has no level");
    // Water's block level 3 is a flowing state of amount 5.
    let three = Block::flowing_water(3);
    assert_eq!(three.water_level(), Some(3));
    level.set(p, three);
    assert!(test(&flowing(serde_json::json!({"level": "5", "falling": "false"})), &mut level, p));
    assert!(!test(&flowing(serde_json::json!({"level": {"min": 6}})), &mut level, p));
    level.set(p, Block::FALLING_WATER);
    assert!(test(&flowing(serde_json::json!({"level": 8, "falling": true})), &mut level, p));
    // No state: as before.
    let any: Value = serde_json::json!({"type": "matching_fluids", "fluids": "minecraft:water"});
    assert!(test(&any, &mut level, p));
}
