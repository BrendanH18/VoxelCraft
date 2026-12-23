//! v1.14 Track 2: leaves, cactus, ice, dirt paths, soils, bone meal and
//! bamboo as a player meets them: placed and used through `PlayerSession`,
//! ticked by the shared simulation, saved and loaded again. Expected values
//! are Java 26.4.1's, by the class named at each test.
use glam::{DVec3, IVec3};
use std::sync::Arc;
use voxelcraft::{
    entity::{Entities, PlayerId},
    inventory::Stack,
    item::Item,
    session::{
        PlayerSession,
        interact::{UseContext, Used},
    },
    simulation,
    world::{
        World,
        block::Block,
        chunk::ChunkData,
        growth_states::{Leaf, bamboo, cactus_age, leaf, with_leaf},
        storage::{LevelInfo, Storage},
        terrain::Generator,
    },
};

/// The block the player stands on and looks down at.
const GROUND: IVec3 = IVec3::new(8, 144, 8);
const DOWN: f32 = -std::f32::consts::FRAC_PI_2;

fn named(id: &str) -> Block {
    voxelcraft::java_registry::block(id, "").unwrap_or_else(|| panic!("{id}"))
}

fn item(id: &str) -> Item {
    voxelcraft::java_registry::item(id, "").unwrap_or_else(|| panic!("{id}"))
}

fn empty() -> World {
    let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
    for x in -1..=1 {
        for z in -1..=1 {
            for y in 3..=5 {
                world.receive_chunk(IVec3::new(x, y, z), Arc::new(ChunkData::Uniform(Block::AIR)));
            }
        }
    }
    world
}

/// A player on stone at [`GROUND`], two blocks from the column in front.
struct Scene {
    world: World,
    session: PlayerSession,
    entities: Entities,
}

impl Scene {
    fn new() -> Self {
        let mut world = empty();
        world.set_block(GROUND, Block::STONE);
        let mut session = PlayerSession::new(PlayerId(6), GROUND.as_dvec3() + DVec3::new(0.5, 1., 0.5));
        session.player.on_ground = true;
        session.player.pitch = DOWN;
        Self { world, session, entities: Entities::new(7) }
    }

    fn hold(&mut self, i: Item, n: u8) {
        self.session.inventory.slots[0] = Some(Stack::new(i, n));
    }

    fn use_held(&mut self) -> Option<Used> {
        let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
        // A tool that does nothing here is an item that can't be placed.
        self.session.use_held(0, &mut self.world, &mut self.entities, &ctx).ok().flatten().map(|u| u.used)
    }

    /// Stands the player over `p` and looks down at its top.
    fn over(&mut self, p: IVec3) {
        self.session.player.pos = p.as_dvec3() + DVec3::new(0.5, 2.5, 0.5);
        self.session.player.pitch = DOWN;
    }

    /// Places the held item on top of `p` from beside it: whether it stands
    /// there now.
    fn place_on(&mut self, p: IVec3) -> bool {
        self.over(p);
        self.session.player.pos.y = f64::from(p.y) + 3.2;
        let before = self.world.get_block(p + IVec3::Y);
        let _ = self.session.place_held(0, &mut self.world, &[]);
        self.world.get_block(p + IVec3::Y) != before
    }

    fn tick(&mut self, ticks: u32, speed: u32) {
        tick(&mut self.world, ticks, speed);
    }
}

fn tick(world: &mut World, ticks: u32, speed: u32) {
    for _ in 0..ticks {
        simulation::tick_world_rules(world, GROUND.as_dvec3(), false, speed);
    }
}

/// The world saved to a folder of its own and loaded again.
fn reloaded(world: &mut World, name: &str) -> World {
    let path = std::env::temp_dir().join(format!("voxelcraft-growth-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    let storage = Storage::new(path.clone());
    world.finish_leaves();
    let props = [("redstone".to_string(), world.redstone_to_string())].into_iter().collect();
    storage.save(&LevelInfo { seed: 7, player: None, props }, &world.modified_chunks()).unwrap();
    let level = storage.load_level().unwrap();
    let mut again = empty();
    for (pos, data) in storage.load_chunks().unwrap() {
        again.receive_chunk(pos, data);
    }
    again.load_redstone(&level.props["redstone"]);
    std::fs::remove_dir_all(path).unwrap();
    again
}

fn count(world: &World, f: impl Fn(Block) -> bool) -> usize {
    let mut n = 0;
    for x in -14..=14 {
        for y in 0..=20 {
            for z in -14..=14 {
                n += usize::from(world.get_block(GROUND + IVec3::new(x, y, z)).is_some_and(&f));
            }
        }
    }
    n
}

/// `LeavesBlock.getStateForPlacement` and `randomTick`: what a player places
/// stays without a log, before and after a save, while a grown tree's leaves
/// go once its logs do, and none of them at random tick speed 0.
#[test]
fn placed_leaves_stay_and_a_felled_trees_leaves_go() {
    let mut s = Scene::new();
    for x in -3..=3 {
        for z in -3..=3 {
            s.world.set_block(GROUND + IVec3::new(x, 0, z), Block::GRASS);
        }
    }
    s.hold(item("oak_sapling"), 1);
    assert!(s.place_on(GROUND), "a sapling on grass");
    let sapling = GROUND + IVec3::Y;
    assert!((0..60).any(|_| s.world.grow_tree(sapling)));
    s.tick(5, 0);
    let grown = count(&s.world, |b| leaf(b) == Some(Leaf::Natural));
    assert!(grown > 30, "{grown}");
    // One more leaf of the player's, on stone out of the tree's reach.
    let far = GROUND + IVec3::new(10, 0, 0);
    s.world.set_block(far, Block::STONE);
    s.hold(item("oak_leaves"), 1);
    assert!(s.place_on(far));
    let kept = far + IVec3::Y;
    let kept_state = s.world.get_block(kept).unwrap();
    assert_eq!(leaf(kept_state), Some(Leaf::Persistent));
    // With the tree standing nothing goes, however fast the ticks.
    s.tick(100, 500);
    assert_eq!(count(&s.world, |b| leaf(b) == Some(Leaf::Natural)), grown);

    for x in -14..=14 {
        for y in 0..=20 {
            for z in -14..=14 {
                let p = GROUND + IVec3::new(x, y, z);
                if s.world.get_block(p).is_some_and(Block::is_log) {
                    s.world.destroy_block(p, true);
                }
            }
        }
    }
    s.tick(10, 0);
    assert_eq!(count(&s.world, |b| leaf(b) == Some(Leaf::CutOff)), grown, "cut off, and waiting for a random tick");
    let mut again = reloaded(&mut s.world, "leaves");
    assert_eq!(count(&again, |b| leaf(b) == Some(Leaf::CutOff)), grown);
    assert_eq!(again.get_block(kept), Some(kept_state));
    tick(&mut again, 400, 200);
    assert_eq!(count(&again, |b| b.is_leaves()), 1);
    assert_eq!(again.get_block(kept), Some(kept_state));
}

/// Leaves nobody knows the distance of (a hedge from a build before v1.14
/// or a generated roof) don't start to rot, by themselves or after a load.
#[test]
fn a_hedge_from_an_older_world_stands() {
    let mut world = empty();
    for x in 0..12 {
        world.set_block(GROUND + IVec3::X * x, Block::LEAVES);
        world.set_block(GROUND + IVec3::new(x, 1, 0), with_leaf(named("spruce_leaves"), Leaf::Persistent));
    }
    tick(&mut world, 200, 300);
    let mut again = reloaded(&mut world, "hedge");
    tick(&mut again, 200, 300);
    assert_eq!(count(&again, |b| b.is_leaves()), 24);
}

/// `CactusBlock.canSurvive` for a player, and its growth to three high with
/// its age saved.
#[test]
fn a_cactus_is_placed_on_sand_in_the_open_and_grows() {
    let mut s = Scene::new();
    let sand = GROUND + IVec3::X * 3;
    let at = sand + IVec3::Y;
    s.hold(item("cactus"), 9);
    s.world.set_block(sand - IVec3::Y, Block::STONE);
    s.world.set_block(sand, Block::GRASS);
    assert!(!s.place_on(sand), "not on grass");
    s.world.set_block(sand, Block::SAND);
    s.world.set_block(at + IVec3::Z, Block::GLASS);
    assert!(!s.place_on(sand), "not beside glass");
    assert_eq!(s.session.inventory.get(0).map(|s| s.count), Some(9), "nothing is spent");
    s.world.set_block(at + IVec3::Z, Block::AIR);
    assert!(s.place_on(sand));
    assert_eq!(s.world.get_block(at), Some(Block::CACTUS));

    // About 200 random ticks a second, until it has an age to save.
    while s.world.get_block(at) == Some(Block::CACTUS) {
        s.tick(1, 100);
    }
    let age = s.world.get_block(at).and_then(cactus_age).unwrap();
    assert!(age > 0);
    let mut world = reloaded(&mut s.world, "cactus");
    assert_eq!(world.get_block(at).and_then(cactus_age), Some(age));
    let mut flowers = 0;
    let mut tallest = 0;
    for _ in 0..60 {
        tick(&mut world, 60, 400);
        let tall = (0..8).take_while(|y| world.get_block(at + IVec3::Y * *y).and_then(cactus_age).is_some()).count();
        assert!((1..=3).contains(&tall));
        tallest = tallest.max(tall);
        if let Some(b) = world.get_block(at + IVec3::Y * tall as i32).filter(|&b| b != Block::AIR) {
            assert_eq!(b, named("cactus_flower"));
            flowers += 1;
            world.set_block(at + IVec3::Y * tall as i32, Block::AIR);
        }
    }
    assert_eq!(tallest, 3, "{flowers} flowers");

    // A block placed beside its middle breaks it from there up.
    world.set_block(at + IVec3::new(1, 1, 0), Block::STONE);
    tick(&mut world, 5, 0);
    assert!(world.get_block(at).and_then(cactus_age).is_some());
    assert_eq!(world.get_block(at + IVec3::Y), Some(Block::AIR));
    assert_eq!(world.get_block(at + IVec3::Y * 2), Some(Block::AIR));
}

/// `IceBlock.randomTick`: ice in block light above 10 melts to water; ice in
/// dimmer light or daylight and packed ice stay.
#[test]
fn ice_melts_beside_bright_block_light_only() {
    let mut world = empty();
    for x in -14..=14 {
        world.set_block(GROUND + IVec3::X * x, Block::STONE);
    }
    let row = GROUND + IVec3::Y;
    // Glowstone's 15 is 11 four blocks away and 10 five away.
    for (x, b) in [(0, "glowstone"), (4, "ice"), (5, "ice"), (-1, "packed_ice")] {
        world.set_block(row + IVec3::X * x, named(b));
    }
    tick(&mut world, 300, 0);
    assert_eq!(world.block_light(row + IVec3::X * 4), 11);
    assert_eq!(world.get_block(row + IVec3::X * 4), Some(Block::ICE), "not at random tick speed 0");
    let mut again = reloaded(&mut world, "ice");
    tick(&mut again, 400, 300);
    assert!(again.get_block(row + IVec3::X * 4).is_some_and(Block::is_water));
    assert_eq!(again.get_block(row + IVec3::X * 5), Some(Block::ICE));
    assert_eq!(again.get_block(row - IVec3::X), Some(named("packed_ice")));
    let mut open = empty();
    open.set_block(row, Block::ICE);
    tick(&mut open, 300, 300);
    assert_eq!(open.get_block(row), Some(Block::ICE), "daylight doesn't melt ice");
}

/// `block_transformer/shovel`: every `#turns_into_dirt_path` block, with one
/// durability, and nothing under a block.
#[test]
fn a_shovel_makes_a_path_of_every_soil() {
    let snowy = [Block::SNOWY_GRASS, voxelcraft::world::snowy::SNOWY_PODZOL];
    let plain = ["grass_block", "dirt", "podzol", "coarse_dirt", "mycelium", "rooted_dirt"].map(named);
    for soil in plain.into_iter().chain(snowy) {
        let id = soil.name();
        let mut s = Scene::new();
        s.world.set_block(GROUND, soil);
        s.hold(item("iron_shovel"), 1);
        assert_eq!(s.use_held(), Some(Used::Path { cell: GROUND }), "{id}");
        assert_eq!(s.world.get_block(GROUND), Some(Block::DIRT_PATH), "{id}");
        assert_eq!(s.session.inventory.get(0).unwrap().damage, 1, "{id}");
    }
    for id in ["farmland", "sand", "moss_block", "mud", "stone"] {
        let mut s = Scene::new();
        s.world.set_block(GROUND, named(id));
        s.hold(item("iron_shovel"), 1);
        assert_eq!(s.use_held(), None, "{id}");
        assert_eq!(s.session.inventory.get(0).unwrap().damage, 0, "{id}");
    }
    let mut s = Scene::new();
    s.world.set_block(GROUND, named("podzol"));
    s.world.set_block(GROUND + IVec3::Y, named("white_carpet"));
    s.hold(item("iron_shovel"), 1);
    s.session.player.pos = GROUND.as_dvec3() + DVec3::new(-1.5, 0., 0.5);
    s.session.player.yaw = 0.;
    s.session.player.pitch = -0.6;
    s.use_held();
    assert_eq!(s.world.get_block(GROUND), Some(named("podzol")), "something lies on it");
}

/// `block_transformer/hoe`: grass, paths and dirt to farmland, coarse dirt
/// to dirt, rooted dirt to dirt with a hanging root.
#[test]
fn a_hoe_turns_every_soil() {
    for (id, turned) in [
        ("grass_block", "farmland"),
        ("dirt", "farmland"),
        ("dirt_path", "farmland"),
        ("coarse_dirt", "dirt"),
        ("rooted_dirt", "dirt"),
    ] {
        let mut s = Scene::new();
        s.world.set_block(GROUND, named(id));
        s.hold(item("iron_hoe"), 1);
        assert_eq!(s.use_held(), Some(Used::Tilled { cell: GROUND }), "{id}");
        assert_eq!(s.world.get_block(GROUND), Some(named(turned)), "{id}");
        assert_eq!(s.session.inventory.get(0).unwrap().damage, 1, "{id}");
        let roots = s.entities.items.iter().filter(|i| i.stack.item == item("hanging_roots")).count();
        assert_eq!(roots, usize::from(id == "rooted_dirt"), "{id}");
    }
    for id in ["podzol", "mycelium", "farmland", "mud", "sand"] {
        let mut s = Scene::new();
        s.world.set_block(GROUND, named(id));
        s.hold(item("iron_hoe"), 1);
        assert_eq!(s.use_held(), None, "{id}");
    }
    // Coarse dirt under something stays; rooted dirt doesn't ask.
    for (id, turned) in [("coarse_dirt", "coarse_dirt"), ("rooted_dirt", "dirt")] {
        let mut s = Scene::new();
        s.world.set_block(GROUND, named(id));
        s.world.set_block(GROUND + IVec3::Y, Block::STONE);
        s.world.set_block(GROUND - IVec3::X * 2 - IVec3::Y, Block::STONE);
        s.session.player.pos = GROUND.as_dvec3() + DVec3::new(-1.5, -1., 0.5);
        s.session.player.yaw = 0.;
        s.session.player.pitch = 0.;
        while s.session.block_target(&s.world).map(|t| t.0) != Some(GROUND) {
            s.session.player.pitch -= 0.05;
            assert!(s.session.player.pitch > -1.5, "the player faces the soil's side");
        }
        s.hold(item("iron_hoe"), 1);
        s.use_held();
        assert_eq!(s.world.get_block(GROUND), Some(named(turned)), "{id}");
    }
}

/// `PathBlock`: a block a player puts on a path turns it to dirt, and a path
/// placed under one is dirt.
#[test]
fn a_block_on_a_path_turns_it_to_dirt() {
    let path = GROUND + IVec3::X * 3;
    let mut s = Scene::new();
    s.world.set_block(path, Block::DIRT_PATH);
    s.hold(item("oak_fence_gate"), 1);
    assert!(s.place_on(path));
    s.tick(3, 0);
    assert_eq!(s.world.get_block(path), Some(Block::DIRT_PATH), "a gate is fine");
    s.world.set_block(path + IVec3::Y, Block::AIR);
    s.hold(item("cobblestone"), 1);
    assert!(s.place_on(path));
    // The change waits in the save as a scheduled tick.
    let mut again = reloaded(&mut s.world, "path");
    assert_eq!(again.get_block(path), Some(Block::DIRT_PATH));
    tick(&mut again, 2, 0);
    assert_eq!(again.get_block(path), Some(Block::DIRT));
    s.tick(3, 0);
    assert_eq!(s.world.get_block(path), Some(Block::DIRT));
}

/// Bone meal from the hand on grass, moss and bamboo, and bamboo's growth to
/// its last stalk with `stage` saved.
#[test]
fn bone_meal_and_time_grow_what_java_grows() {
    let mut s = Scene::new();
    for x in -8..=8 {
        for z in -8..=8 {
            s.world.set_block(GROUND + IVec3::new(x, 0, z), Block::GRASS);
        }
    }
    s.hold(Item::BONE_MEAL, 64);
    s.use_held();
    assert_eq!(s.session.inventory.get(0).map(|s| s.count), Some(63));
    let grass = count(&s.world, |b| b == Block::TALL_GRASS);
    assert!((15..=100).contains(&grass), "{grass}");

    let mut s = Scene::new();
    for x in -8..=8 {
        for z in -8..=8 {
            s.world.set_block(GROUND + IVec3::new(x, 0, z), Block::STONE);
        }
    }
    s.world.set_block(GROUND, named("moss_block"));
    s.hold(Item::BONE_MEAL, 64);
    s.use_held();
    assert_eq!(s.session.inventory.get(0).map(|s| s.count), Some(63));
    assert!(count(&s.world, |b| b == named("moss_block")) >= 5);

    let mut s = Scene::new();
    let ground = GROUND + IVec3::X * 3;
    s.world.set_block(ground, Block::GRASS);
    for y in 1..=17 {
        s.world.set_block(ground + IVec3::new(1, y, 0), Block::GLOWSTONE);
    }
    s.hold(item("bamboo"), 1);
    assert!(s.place_on(ground));
    assert_eq!(s.world.get_block(ground + IVec3::Y), Some(named("bamboo_sapling")));
    s.tick(6000, 200);
    let top =
        |w: &World| (1..20).take_while(|y| w.get_block(ground + IVec3::Y * *y).and_then(bamboo).is_some()).count();
    let height = top(&s.world);
    assert!((12..=16).contains(&height), "{height}");
    let mut again = reloaded(&mut s.world, "bamboo");
    let last = again.get_block(ground + IVec3::Y * height as i32).and_then(bamboo);
    assert_eq!(last, Some((1, 2, 1)), "thick, with large leaves and `stage=1`");
    tick(&mut again, 1000, 200);
    assert_eq!(top(&again), height, "a finished plant stays as high after a save");
}

/// `VegetationBlock.mayPlaceOn` (`#supports_vegetation`): flowers, grass and
/// saplings go on every soil, and a sapling grows there.
#[test]
fn plants_are_placed_on_every_soil() {
    let ground = GROUND + IVec3::X * 3;
    for soil in ["podzol", "coarse_dirt", "mycelium", "rooted_dirt", "moss_block", "mud", "farmland", "grass_block"] {
        for plant in ["dandelion", "short_grass", "birch_sapling"] {
            let mut s = Scene::new();
            s.world.set_block(ground, named(soil));
            s.hold(item(plant), 1);
            assert!(s.place_on(ground), "{plant} on {soil}");
            // It stays when a neighbour changes.
            s.world.set_block(ground + IVec3::Z, Block::STONE);
            assert_ne!(s.world.get_block(ground + IVec3::Y), Some(Block::AIR), "{plant} on {soil}");
        }
    }
    let mut s = Scene::new();
    s.world.set_block(ground, named("podzol"));
    s.hold(item("birch_sapling"), 1);
    assert!(s.place_on(ground));
    assert!((0..60).any(|_| s.world.grow_tree(ground + IVec3::Y)), "a birch grows on podzol");
    let mut s = Scene::new();
    s.world.set_block(ground, Block::STONE);
    s.hold(item("dandelion"), 1);
    assert!(!s.place_on(ground));
}
