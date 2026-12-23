//! v1.14 leftovers, through the path a player uses: what water and lava a
//! player pours wash away (`FlowingFluid.canHoldAnyFluid` and `spreadTo`),
//! and what a falling block breaks on (`FallingBlockEntity.tick`). The
//! answers are Java 26.4.1's; `world::yielding` checks every state. One
//! test has a data pack decide, and packs are the process's: each holds the
//! lock.
mod common;

use std::sync::Arc;

use common::{install, lock, pack, world_dir};
use glam::{DVec3, IVec2, IVec3};
use voxelcraft::{
    commands::{
        blocks::{BlockArg, properties, state_java_id},
        reader::Reader,
    },
    content::advanced_tooltip::item_java_id,
    entity::{Entities, PlayerId},
    inventory::Stack,
    item::Item,
    java_registry,
    player::EYE_HEIGHT,
    session::{PlayerSession, interact::UseContext},
    survival_items::bucket::{self, Effect},
    world::{
        World,
        block::{Block, Fluid},
        chunk::ChunkData,
        terrain::Generator,
    },
};

/// The stone floor's height, and the cell on it that most tests use.
const FLOOR: i32 = 144;
const AT: IVec3 = IVec3::new(7, FLOOR + 1, 7);

/// A stone floor in open air.
fn world() -> World {
    let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
    for y in [4, 5] {
        w.receive_chunk(IVec3::new(0, y, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    }
    floor(&mut w);
    w
}

/// The same high over the ground of a world that can be saved.
fn saved_world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    w.load_test_column(IVec2::ZERO, 0);
    floor(&mut w);
    w
}

fn floor(w: &mut World) {
    for x in 0..16 {
        for z in 0..16 {
            w.set_block(IVec3::new(x, FLOOR, z), Block::STONE);
        }
    }
}

/// A state by Java's name, as a command writes it.
fn state(text: &str) -> Block {
    BlockArg::parse(&mut Reader::new(text, &[])).unwrap_or_else(|e| panic!("{text}: {}", e.message)).0
}

fn item(id: &str) -> Item {
    java_registry::item(id, &id.replace('_', " ")).unwrap_or_else(|| panic!("no item {id}"))
}

fn session(held: Option<Stack>) -> PlayerSession {
    let mut s = PlayerSession::new(PlayerId::HOST, DVec3::new(4.5, 145., 4.5));
    s.inventory.slots[0] = held;
    s
}

/// Looks from `eye` at `point`.
fn aim(s: &mut PlayerSession, eye: DVec3, point: DVec3) {
    let d = (point - eye).normalize();
    s.player.pos = eye - DVec3::Y * EYE_HEIGHT;
    s.player.yaw = d.z.atan2(d.x) as f32;
    s.player.pitch = d.y.asin() as f32;
}

/// A player empties `bucket` on the floor of `cell`.
fn pour(w: &mut World, bucket: Item, cell: IVec3) {
    let mut s = session(Some(Stack::new(bucket, 1)));
    let floor = cell.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    aim(&mut s, floor + DVec3::new(0.1, 3.0, 0.1), floor);
    s.use_held(0, w, &mut Entities::new(1), &UseContext { sneaking: false, others: &[], spare_block: false })
        .unwrap()
        .expect("the bucket was emptied");
    assert_eq!(s.inventory.get(0).unwrap().item, Item::BUCKET);
}

fn flow(w: &mut World, quarter_seconds: usize) {
    for _ in 0..quarter_seconds {
        w.tick_fluids(0.25);
    }
}

/// The items dropped so far, as `(id, count)`, sorted.
fn drops(w: &World) -> Vec<(String, u32)> {
    let mut out: std::collections::BTreeMap<String, u32> = Default::default();
    for (_, s) in &w.drops {
        *out.entry(item_java_id(s.item)).or_default() += u32::from(s.count);
    }
    out.into_iter().collect()
}

#[test]
fn poured_water_and_lava_wash_away_what_javas_tag_holds() {
    let _held = lock();
    let support = |w: &mut World, state: &str| {
        // What hangs on a wall has it to the south; the cocoa its log.
        let wall = if state.starts_with("cocoa") { "jungle_log" } else { "stone" };
        w.set_block(AT + IVec3::Z, self::state(wall));
    };
    for (washed, dropped) in [
        ("lever[face=floor]", vec![("lever", 1)]),
        ("lever[face=wall,facing=north]", vec![("lever", 1)]),
        ("stone_button[face=floor]", vec![("stone_button", 1)]),
        ("redstone_wire", vec![("redstone", 1)]),
        ("redstone_torch", vec![("redstone_torch", 1)]),
        ("redstone_wall_torch[facing=north]", vec![("redstone_torch", 1)]),
        ("repeater[delay=3]", vec![("repeater", 1)]),
        ("comparator", vec![("comparator", 1)]),
        ("tripwire", vec![("string", 1)]),
        ("tripwire_hook[facing=north]", vec![("tripwire_hook", 1)]),
        ("red_carpet", vec![("red_carpet", 1)]),
        ("moss_carpet", vec![("moss_carpet", 1)]),
        ("pale_moss_carpet", vec![("pale_moss_carpet", 1)]),
        ("skeleton_skull[rotation=5]", vec![("skeleton_skull", 1)]),
        ("creeper_wall_head[facing=north]", vec![("creeper_head", 1)]),
        ("flower_pot", vec![("flower_pot", 1)]),
        ("potted_poppy", vec![("flower_pot", 1), ("poppy", 1)]),
        ("cobweb", vec![("string", 1)]),
        ("end_rod[facing=up]", vec![("end_rod", 1)]),
        ("cocoa[age=0,facing=south]", vec![("cocoa_beans", 1)]),
        // Their tables want shears, a shovel or a bucket.
        ("vine[south=true]", vec![]),
        ("snow", vec![]),
        ("snow[layers=5]", vec![]),
        ("powder_snow", vec![]),
    ] {
        for (bucket, fluid) in [(Item::WATER_BUCKET, Fluid::Water), (Item::LAVA_BUCKET, Fluid::Lava)] {
            let mut w = world();
            support(&mut w, washed);
            assert!(w.set_block(AT, state(washed)), "{washed}");
            assert_eq!(w.get_block(AT), Some(state(washed)), "{washed} stays by itself");
            w.drops.clear();
            pour(&mut w, bucket, AT + IVec3::X);
            flow(&mut w, 30);
            assert_eq!(w.get_block(AT).unwrap().fluid(), Some(fluid), "{washed} under {fluid:?}");
            let expected: Vec<_> = dropped.iter().map(|&(id, n): &(&str, u32)| (id.to_owned(), n)).collect();
            assert_eq!(drops(&w), expected, "{washed} under {fluid:?}");
        }
    }
}

/// Waterloggable blocks are `LiquidBlockContainer`s, which flowing fluid
/// never destroys: the tag names rails and candles, and they stay. What the
/// tag leaves out stays too.
#[test]
fn rails_plates_and_signs_stay_in_the_water() {
    let _held = lock();
    for kept in [
        "rail[shape=north_south]",
        "powered_rail[shape=north_south]",
        "detector_rail[shape=north_south]",
        "activator_rail[shape=north_south]",
        "white_candle",
        "sea_pickle[waterlogged=false]",
        "copper_golem_statue",
        "heavy_core",
        "stone_pressure_plate",
        "oak_pressure_plate",
        "light_weighted_pressure_plate",
        "oak_sign",
        "white_banner",
        "oak_door",
        "sugar_cane",
        "white_bed",
        "cake",
        "chorus_flower",
    ] {
        for bucket in [Item::WATER_BUCKET, Item::LAVA_BUCKET] {
            let mut w = world();
            let floor = match kept {
                "sugar_cane" => "sand",
                "chorus_flower" => "end_stone",
                _ => "stone",
            };
            w.set_block(AT - IVec3::Y, state(floor));
            // Sugar cane wants water by its roots.
            w.set_block(AT - IVec3::Y - IVec3::Z, state("stone"));
            if kept == "sugar_cane" {
                w.set_block(AT - IVec3::Y - IVec3::Z, Block::WATER);
                w.set_block(AT - IVec3::Z, Block::STONE);
            }
            assert!(w.set_block(AT, state(kept)), "{kept}");
            w.drops.clear();
            pour(&mut w, bucket, AT + IVec3::X);
            flow(&mut w, 30);
            assert_eq!(w.get_block(AT), Some(state(kept)), "{kept}");
            assert_eq!(drops(&w), [], "{kept}");
        }
    }
}

/// What the washed-away block did for others ends with it.
#[test]
fn a_washed_away_lever_shuts_the_door_and_the_dust_goes_out() {
    let _held = lock();
    let mut w = world();
    let door = AT - IVec3::X;
    w.set_block(door, state("iron_door[half=lower,facing=north]"));
    w.set_block(door + IVec3::Y, state("iron_door[half=upper,facing=north]"));
    // The lever's floor powers dust behind it, and the dust a lamp.
    let dust = AT + IVec3::Z;
    let lamp = dust + IVec3::Z;
    w.set_block(lamp, state("redstone_lamp"));
    w.set_block(dust, state("redstone_wire"));
    w.set_block(AT, state("lever[face=floor]"));
    let mut s = session(None);
    let lever = AT.as_dvec3() + DVec3::new(0.5, 0.2, 0.5);
    aim(&mut s, lever + DVec3::new(0.1, 2.5, 0.1), lever);
    s.use_held(0, &mut w, &mut Entities::new(1), &UseContext { sneaking: false, others: &[], spare_block: false })
        .unwrap()
        .expect("the lever was pulled");
    let open = |w: &World, p: IVec3, key: &str| {
        properties(w.get_block(p).unwrap()).iter().any(|&(k, v)| k == key && v == "true")
    };
    for _ in 0..6 {
        w.tick_redstone();
    }
    assert!(open(&w, door, "open") && open(&w, door + IVec3::Y, "open") && open(&w, lamp, "lit"));
    // Water from the north: it takes the lever first, then the dust.
    w.drops.clear();
    pour(&mut w, Item::WATER_BUCKET, AT - IVec3::Z);
    flow(&mut w, 2);
    for _ in 0..8 {
        w.tick_redstone();
    }
    assert!(w.get_block(AT).unwrap().is_water());
    assert!(!open(&w, door, "open") && !open(&w, door + IVec3::Y, "open"), "the door shut");
    assert!(!open(&w, lamp, "lit"), "the lamp went out");
    flow(&mut w, 10);
    assert_eq!(drops(&w), [("lever".to_owned(), 1), ("redstone".to_owned(), 1)]);
}

/// Two-block things lose both halves, and what lay on a washed-away block
/// falls: `updateShape` reaches the neighbours.
#[test]
fn both_halves_and_what_stood_on_them_go() {
    let _held = lock();
    let west = IVec3::NEG_X;
    for (first, second, offset, dropped) in [
        ("straw_bed[part=foot,facing=west]", "straw_bed[part=head,facing=west]", west, "straw_bed"),
        ("straw_bed[part=head,facing=east]", "straw_bed[part=foot,facing=east]", west, "straw_bed"),
        ("sunflower[half=lower]", "sunflower[half=upper]", IVec3::Y, "sunflower"),
        ("red_carpet", "blue_carpet", IVec3::Y, "carpets"),
    ] {
        let mut w = world();
        w.set_block(AT - IVec3::Y, state("grass_block"));
        w.set_block(AT + west - IVec3::Y, state("grass_block"));
        if dropped == "sunflower" {
            // A half can't stand alone.
            let mut s = session(Some(Stack::new(item(dropped), 1)));
            let ground = AT.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            aim(&mut s, ground + DVec3::new(2.0, 2.0, 0.1), ground);
            assert!(s.place_held(0, &mut w, &[]).is_ok());
        } else {
            w.set_block(AT, state(first));
            w.set_block(AT + offset, state(second));
        }
        assert_eq!((w.get_block(AT), w.get_block(AT + offset)), (Some(state(first)), Some(state(second))));
        w.drops.clear();
        pour(&mut w, Item::WATER_BUCKET, AT + IVec3::X);
        // One step of flow reaches the first half only.
        flow(&mut w, 1);
        assert!(w.get_block(AT).unwrap().is_water(), "{first}");
        assert_ne!(w.get_block(AT + offset), Some(state(second)), "{first}");
        flow(&mut w, 12);
        let expected: Vec<(String, u32)> = match dropped {
            "carpets" => vec![("blue_carpet".into(), 1), ("red_carpet".into(), 1)],
            id => vec![(id.into(), 1)],
        };
        assert_eq!(drops(&w), expected, "{first}");
    }
}

/// `dropResources(state, level, pos, blockEntity)`: a head keeps its owner
/// and its name.
#[test]
fn a_washed_away_head_keeps_its_owner() {
    let _held = lock();
    let mut w = world();
    let head = voxelcraft::inventory::extra::with_extra(Stack::new(item("player_head"), 1), |x| {
        x.profile = Some(voxelcraft::inventory::extra::Profile { name: "Somebody".into() });
    });
    let mut s = session(Some(head));
    let floor = AT.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    aim(&mut s, floor + DVec3::new(0.1, 3.0, 0.1), floor);
    assert!(s.place_held(0, &mut w, &[]).is_ok());
    assert_eq!(state_java_id(w.get_block(AT).unwrap()), Some("player_head"));
    pour(&mut w, Item::WATER_BUCKET, AT + IVec3::X);
    flow(&mut w, 4);
    let (_, stack) = w.drops.iter().find(|(_, s)| s.item == item("player_head")).expect("the head dropped");
    assert_eq!(stack.extra.and_then(|e| e.profile.clone()).map(|p| p.name), Some("Somebody".into()));
}

/// The same cells after the world is written and read again, and nothing
/// comes back.
#[test]
fn a_washed_floor_is_the_same_after_a_reload() {
    let _held = lock();
    let mut w = saved_world();
    for (d, id) in [(0, "lever[face=floor]"), (-1, "red_carpet"), (-2, "potted_poppy"), (-3, "repeater")] {
        w.set_block(AT + IVec3::X * d, state(id));
    }
    // A rail and a plate stay where they are.
    w.set_block(AT + IVec3::new(-1, 0, 1), state("rail"));
    w.set_block(AT + IVec3::new(-1, 0, -1), state("stone_pressure_plate"));
    pour(&mut w, Item::WATER_BUCKET, AT + IVec3::X);
    flow(&mut w, 30);
    let row = |w: &World| -> Vec<Option<Block>> {
        (-4..=1).flat_map(|x| (-1..=1).map(move |z| w.get_block(AT + IVec3::new(x, 0, z)))).collect()
    };
    let before = row(&w);
    assert_eq!(before.iter().flatten().filter(|b| b.is_water()).count(), 16);
    let saved = w.modified_chunks().into_iter().collect();
    let mut again = World::new_headless(Arc::new(Generator::new(7)), saved, 2);
    again.load_test_column(IVec2::ZERO, 0);
    assert_eq!(row(&again), before);
    flow(&mut again, 30);
    assert_eq!(row(&again), before);
}

/// The slope search crosses what fluid washes away and nothing else, the
/// shapes on the way counted (`getSlopeDistance`, `canPassThroughWall`).
#[test]
fn water_runs_to_a_drop_over_what_it_washes_away() {
    let _held = lock();
    for (between, crossed) in [
        ("red_carpet", true),
        ("lever[face=floor]", true),
        ("repeater", true),
        ("rail", false),
        ("stone_pressure_plate", false),
    ] {
        let mut w = world();
        // A drop three cells west, `between` on the way.
        w.set_block(AT + IVec3::new(-2, -1, 0), Block::AIR);
        w.set_block(AT, state(between));
        pour(&mut w, Item::WATER_BUCKET, AT + IVec3::X);
        flow(&mut w, 1);
        let west = w.get_block(AT).unwrap().is_water();
        let others = [IVec3::X, IVec3::Z, IVec3::NEG_Z].map(|d| w.get_block(AT + IVec3::X + d).unwrap().is_water());
        // Around what it can't cross the way is longer, but not too long.
        assert_eq!((west, others), (crossed, [false, !crossed, !crossed]), "{between}");
    }
}

/// `getNewLiquid`: two sources make a third over a floor that `isSolid`.
/// A candle and a rail aren't, whatever they do to the water.
#[test]
fn a_third_source_wants_a_solid_floor() {
    let _held = lock();
    for (floor, source) in
        [("stone", true), ("oak_slab", true), ("chest", true), ("white_candle", false), ("rail", false)]
    {
        let mut w = world();
        // A trench of three cells, one up, with `floor` under the middle.
        let mid = AT + IVec3::Y;
        for x in -2i32..=2 {
            for z in -1..=1 {
                if z != 0 || x.abs() == 2 {
                    w.set_block(mid + IVec3::new(x, 0, z), Block::STONE);
                }
            }
        }
        for x in [-1, 1] {
            w.set_block(AT + IVec3::X * x, Block::STONE);
        }
        w.set_block(AT, state(floor));
        pour(&mut w, Item::WATER_BUCKET, mid + IVec3::X);
        pour(&mut w, Item::WATER_BUCKET, mid - IVec3::X);
        flow(&mut w, 8);
        let water = w.get_block(mid).unwrap();
        assert!(water.is_water(), "{floor}");
        assert_eq!(water == Block::WATER, source, "{floor}");
    }
}

/// `BucketItem.emptyContents` asks `canBeReplaced(Fluid)`: a bucket's and a
/// dispenser's fluid takes the place of what isn't solid.
#[test]
fn a_bucket_replaces_what_is_not_solid() {
    let _held = lock();
    for (there, gone) in [
        ("red_carpet", true),
        ("skeleton_skull", true),
        ("potted_poppy", true),
        ("repeater", true),
        ("redstone_torch", true),
        ("rail", true),
        ("ladder[facing=north]", true),
        ("snow[layers=8]", true),
        ("lily_pad", true),
        ("stone_pressure_plate", false),
        ("oak_sign", false),
        ("white_banner", false),
        ("cobweb", false),
        ("bamboo_sapling", false),
        ("amethyst_cluster", false),
        ("pointed_dripstone", false),
    ] {
        let mut w = world();
        w.set_block(AT, state(there));
        let poured = bucket::empty_at(&mut w, AT, Block::LAVA, None);
        assert_eq!(poured, gone.then_some(Effect::Poured { at: AT, fluid: Block::LAVA }), "{there}");
        assert_eq!(w.get_block(AT), Some(if gone { Block::LAVA } else { state(there) }), "{there}");
    }
}

/// A dispenser asks the same (`EmptyBucketDispenseBehavior` empties the
/// bucket as a player does), a bucket of fish too.
#[test]
fn a_dispenser_pours_into_what_is_not_solid() {
    let _held = lock();
    for bucket in [Item::WATER_BUCKET, Item::LAVA_BUCKET, Item::COD_BUCKET] {
        let fluid = if bucket == Item::LAVA_BUCKET { Block::LAVA } else { Block::WATER };
        for (there, poured) in
            [("red_carpet", true), ("repeater", true), ("stone_pressure_plate", false), ("cobweb", false)]
        {
            let mut w = world();
            w.set_block(AT, state(there));
            let dispenser = AT - IVec3::X;
            w.set_block(dispenser, state("dispenser[facing=east]"));
            w.chest_mut(dispenser).unwrap().slots[0] = Some(Stack::new(bucket, 1));
            w.drops.clear();
            w.set_block(dispenser - IVec3::X, state("redstone_block"));
            for _ in 0..8 {
                w.tick_redstone();
            }
            let left = w.chest(dispenser).unwrap().slots[0].map(|s| s.item);
            let (now, item) = if poured { (fluid, Item::BUCKET) } else { (state(there), bucket) };
            assert_eq!(w.get_block(AT), Some(now), "{bucket:?} into {there}");
            // What can't be poured is thrown out as it is.
            assert_eq!(left, poured.then_some(item), "{bucket:?} into {there}");
        }
    }
}

/// `ConcretePowderBlock.updateShape`: water that flows up to it sets it.
#[test]
fn flowing_water_sets_concrete_powder() {
    let _held = lock();
    let mut w = world();
    w.set_block(AT, state("red_concrete_powder"));
    pour(&mut w, Item::WATER_BUCKET, AT + IVec3::X * 3);
    assert_eq!(w.get_block(AT), Some(state("red_concrete_powder")));
    flow(&mut w, 6);
    assert_eq!(w.get_block(AT), Some(state("red_concrete")));
}

/// A data pack's `#washed_away_by_fluids`, which every question here reads.
#[test]
fn a_packs_own_list_decides() {
    let _held = lock();
    let dir = world_dir("fluids-and-falls", "washed");
    pack(
        &dir,
        "washed",
        &[(
            "data/minecraft/tags/block/washed_away_by_fluids.json",
            r##"{"replace":true,"values":["#minecraft:air","minecraft:water","minecraft:lava",
                "minecraft:stone_pressure_plate","minecraft:rail","minecraft:stone"]}"##,
        )],
    );
    let _packs = install(&dir);
    for (id, washed) in
        [("stone_pressure_plate", true), ("lever[face=floor]", false), ("rail", false), ("stone", false)]
    {
        let mut w = world();
        w.set_block(AT, state(id));
        w.drops.clear();
        pour(&mut w, Item::WATER_BUCKET, AT + IVec3::X);
        flow(&mut w, 4);
        assert_eq!(w.get_block(AT).unwrap().is_water(), washed, "{id}");
        assert_eq!(drops(&w).len(), usize::from(washed), "{id}");
    }
}

/// A player stacks `blocks` on a stone `up` over [`AT`] and mines the stone:
/// they fall. What the falls drop is what [`drops`] then lists.
fn undermine(w: &mut World, up: i32, blocks: &[&str]) {
    let stone = AT + IVec3::Y * up;
    w.set_block(stone, Block::STONE);
    let mut s = session(None);
    for (i, id) in blocks.iter().enumerate() {
        s.inventory.slots[0] = Some(Stack::new(item(id), 1));
        let top = stone.as_dvec3() + DVec3::new(0.45, 1.0 + i as f64, 0.45);
        aim(&mut s, top + DVec3::new(0.1, 3.0, 0.1), top);
        assert!(s.place_held(0, w, &[]).is_ok(), "{id}");
    }
    assert_eq!((w.falling_blocks().len(), s.inventory.get(0)), (0, None));
    s.set_mode(voxelcraft::rules::GameMode::Creative);
    let side = stone.as_dvec3() + DVec3::new(1.0, 0.5, 0.5);
    aim(&mut s, side + DVec3::X * 2.0, side);
    s.tick_mining(0, w, &mut Entities::new(1), &voxelcraft::rules::GameRules::default()).unwrap();
    assert_eq!(w.get_block(stone), Some(Block::AIR));
    assert_eq!(w.falling_blocks().len(), blocks.len());
    w.drops.clear();
}

/// Ticks until nothing falls, and how many it took.
fn fall(w: &mut World) -> usize {
    (0..700)
        .find(|_| {
            w.tick_falling(0.05);
            w.falling_blocks().is_empty()
        })
        .expect("it came down")
}

fn one(id: &str) -> Vec<(String, u32)> {
    vec![(id.to_owned(), 1)]
}

const FALLING: [&str; 6] = ["sand", "gravel", "white_concrete_powder", "anvil", "dragon_egg", "red_sand"];

/// `FallingBlockEntity.tick`: the cell a block comes to rest in has to give
/// way (`canBeReplaced`), or it breaks into its own item: gravel never into
/// flint. What is lower than a block has the falling one in its own cell.
#[test]
fn a_falling_block_breaks_on_what_does_not_give_way() {
    let _held = lock();
    for there in [
        "snow[layers=2]",
        "snow[layers=7]",
        "snow[layers=8]",
        "rail",
        "redstone_wire",
        "stone_pressure_plate",
        "oak_sign",
        "torch",
        "lever[face=floor]",
        "repeater",
        "white_candle",
        "red_carpet",
        "oak_slab[type=bottom]",
        "soul_sand",
        "farmland",
        "chest",
        "lectern",
        "stonecutter",
        "white_bed",
        "poppy",
    ] {
        for id in FALLING {
            let mut w = world();
            if there == "poppy" {
                w.set_block(AT - IVec3::Y, state("grass_block"));
            }
            w.set_block(AT, state(there));
            undermine(&mut w, 5, &[id]);
            fall(&mut w);
            assert_eq!(w.get_block(AT), Some(state(there)), "{id} on {there}");
            assert_eq!(w.get_block(AT + IVec3::Y), Some(Block::AIR), "{id} on {there}");
            assert_eq!(drops(&w), one(id), "{id} on {there}");
        }
    }
}

/// What gives way is replaced without a trace, and what is a whole block
/// high or higher holds the falling one on top.
#[test]
fn a_falling_block_settles_in_what_gives_way_and_on_what_is_high_enough() {
    let _held = lock();
    for (there, on) in [
        ("air", 0),
        ("snow", 0),
        ("short_grass", 0),
        ("vine[south=true]", 0),
        ("fire", 0),
        ("lava", 0),
        ("oak_slab[type=top]", 1),
        ("oak_fence", 1),
        ("hopper", 1),
        ("oak_leaves[persistent=true]", 1),
        ("glass", 1),
    ] {
        for id in ["sand", "gravel", "white_concrete_powder", "dragon_egg"] {
            let mut w = world();
            match there {
                "short_grass" => _ = w.set_block(AT - IVec3::Y, state("grass_block")),
                "vine[south=true]" => _ = w.set_block(AT + IVec3::Z, Block::STONE),
                _ => {}
            }
            w.set_block(AT, state(there));
            undermine(&mut w, 5, &[id]);
            fall(&mut w);
            assert_eq!(w.get_block(AT + IVec3::Y * on), Some(state(id)), "{id} on {there}");
            assert_eq!(drops(&w), [], "{id} on {there}");
        }
    }
}

/// `entity_drops` (`doEntityDrops`) is the rule for a broken block's item.
#[test]
fn a_block_broken_by_its_fall_drops_by_the_entity_rule() {
    let _held = lock();
    for (entity_drops, dropped) in [(true, one("gravel")), (false, vec![])] {
        let mut w = world();
        w.set_block(AT, state("rail"));
        undermine(&mut w, 5, &["gravel"]);
        w.rules.entity_drops = entity_drops;
        fall(&mut w);
        assert_eq!((w.get_block(AT), drops(&w)), (Some(state("rail")), dropped));
    }
}

/// Entities tick one after another: a tower lands as a tower, its upper
/// blocks on the lower, and falls apart on a carpet.
#[test]
fn a_tower_falls_as_one() {
    let _held = lock();
    let tower = ["sand", "gravel", "sand", "gravel"];
    let mut w = world();
    undermine(&mut w, 10, &tower);
    fall(&mut w);
    let there: Vec<_> = (0..5).map(|y| w.get_block(AT + IVec3::Y * y).unwrap()).collect();
    assert_eq!(there, [state("sand"), state("gravel"), state("sand"), state("gravel"), Block::AIR]);
    assert_eq!(drops(&w), []);

    let mut w = world();
    w.set_block(AT, state("red_carpet"));
    undermine(&mut w, 10, &tower);
    fall(&mut w);
    assert_eq!((w.get_block(AT), w.get_block(AT + IVec3::Y)), (Some(state("red_carpet")), Some(Block::AIR)));
    assert_eq!(drops(&w), [("gravel".to_owned(), 2), ("sand".to_owned(), 2)]);
}

/// `causeFallDamage`: from high enough an anvil always lands one step more
/// worn. Broken by its landing place, it drops as it was; worn out, it is
/// gone (`cancelDrop`).
#[test]
fn an_anvil_wears_as_it_lands_and_drops_as_it_fell() {
    let _held = lock();
    let ground = state("stone");
    for (id, there, left, dropped) in [
        ("anvil", ground, "chipped_anvil", vec![]),
        ("chipped_anvil", ground, "damaged_anvil", vec![]),
        ("damaged_anvil", ground, "air", vec![]),
        ("anvil", state("oak_slab"), "air", one("anvil")),
        ("chipped_anvil", state("oak_slab"), "air", one("chipped_anvil")),
        ("damaged_anvil", state("oak_slab"), "air", vec![]),
    ] {
        let mut w = world();
        w.set_block(AT, there);
        undermine(&mut w, 30, &[id]);
        fall(&mut w);
        let landed = w.get_block(AT + IVec3::Y).unwrap();
        assert_eq!(state_java_id(landed), Some(left), "{id} on {there:?}");
        assert_eq!((w.get_block(AT), drops(&w)), (Some(there), dropped), "{id}");
    }
}

/// `ConcretePowderBlock`: it sets in the first water it falls into, held up
/// by nothing, and beside water it lands next to.
#[test]
fn concrete_powder_sets_in_the_water_it_falls_through() {
    let _held = lock();
    let mut w = world();
    for y in 0..3 {
        w.set_block(AT + IVec3::Y * y, Block::WATER);
    }
    undermine(&mut w, 6, &["red_concrete_powder"]);
    fall(&mut w);
    let column: Vec<_> = (0..4).map(|y| w.get_block(AT + IVec3::Y * y).unwrap()).collect();
    assert_eq!(column, [Block::WATER, Block::WATER, state("red_concrete"), Block::AIR]);

    // Fast enough to pass a cell in a tick, too.
    let mut w = world();
    w.set_block(AT + IVec3::Y, Block::WATER);
    w.set_block(AT, Block::WATER);
    undermine(&mut w, 40, &["red_concrete_powder"]);
    fall(&mut w);
    assert_eq!(w.get_block(AT + IVec3::Y), Some(state("red_concrete")));

    let mut w = world();
    w.set_block(AT + IVec3::X, Block::WATER);
    undermine(&mut w, 5, &["red_concrete_powder"]);
    fall(&mut w);
    assert_eq!(w.get_block(AT), Some(state("red_concrete")));

    // Not on what it breaks on, wet or not.
    let mut w = world();
    w.set_block(AT + IVec3::X, Block::WATER);
    w.set_block(AT, state("stone_pressure_plate"));
    undermine(&mut w, 5, &["red_concrete_powder"]);
    fall(&mut w);
    assert_eq!((w.get_block(AT), drops(&w)), (Some(state("stone_pressure_plate")), one("red_concrete_powder")));
}

/// `WebBlock.entityInside` holds a falling block back; it comes down all the
/// same, and can't stay.
#[test]
fn a_cobweb_holds_a_falling_block_back() {
    let _held = lock();
    let mut w = world();
    w.set_block(AT, Block::COBWEB);
    undermine(&mut w, 3, &["sand"]);
    // 0.002 blocks a tick from where it got stuck.
    let ticks = fall(&mut w);
    assert!((250..520).contains(&ticks), "{ticks}");
    assert_eq!((w.get_block(AT), drops(&w)), (Some(Block::COBWEB), one("sand")));
}

/// A block saved in its fall lands as it would have.
#[test]
fn a_block_saved_in_its_fall_breaks_after_the_reload() {
    let _held = lock();
    for (there, left, dropped) in [("snow[layers=4]", "snow[layers=4]", one("sand")), ("snow", "sand", vec![])] {
        let mut w = saved_world();
        w.set_block(AT, state(there));
        undermine(&mut w, 9, &["sand"]);
        for _ in 0..8 {
            w.tick_falling(0.05);
        }
        let (blocks, motion) = (w.falling_to_string(), w.falling_motion_to_string());
        let saved = w.modified_chunks().into_iter().collect();
        let mut again = World::new_headless(Arc::new(Generator::new(7)), saved, 2);
        again.load_test_column(IVec2::ZERO, 0);
        again.load_falling_with_motion(&blocks, &motion);
        assert_eq!(again.falling_blocks()[0].pos, w.falling_blocks()[0].pos);
        assert_eq!(fall(&mut again), fall(&mut w), "{there}");
        for w in [&w, &again] {
            assert_eq!((w.get_block(AT), drops(w)), (Some(state(left)), dropped.clone()), "{there}");
        }
    }
}
