//! v1.14 leftovers, through the path a player uses: what water and lava a
//! player pours wash away (`FlowingFluid.canHoldAnyFluid` and `spreadTo`).
//! The answers are Java 26.4.1's; `world::yielding` checks every state. One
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
