//! v1.13 Track 1 (DEF-06): custom blocks and items in play. A process
//! registers its mods once, before it reads a block, so every test here
//! starts with [`mods`]. Saves are `mod_saves.rs`.

#[path = "common/mod.rs"]
mod common;
#[path = "mod_content/gems.rs"]
mod gems;

use std::sync::{Arc, Once};

use glam::{DVec3, IVec3, Vec3};
use voxelcraft::content::advanced_tooltip::java_id;
use voxelcraft::enchant::Enchants;
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::inventory::{Inventory, ItemName, Stack, stack_from_str, stack_to_string};
use voxelcraft::item::{Item, Tier, ToolKind};
use voxelcraft::mesh::{self, Region, quad_layer};
use voxelcraft::mining::{self, Digger};
use voxelcraft::mods::content::{self, ContentPack, RegisterError};
use voxelcraft::player::EYE_HEIGHT;
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::session::PlayerSession;
use voxelcraft::session::mining::Outcome;
use voxelcraft::world::World;
use voxelcraft::world::block::{Block, RenderKind};
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::shape;
use voxelcraft::world::terrain::Generator;

fn mods() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        gems::load(&[gems::gems(), gems::alloys()]);
    });
}

fn block(id: &str) -> Block {
    Block::from_name(id).unwrap_or_else(|| panic!("no block {id}"))
}

fn item(id: &str) -> Item {
    Item::from_name(id).unwrap_or_else(|| panic!("no item {id}"))
}

fn with(id: &str, set: &[(&str, &str)]) -> Block {
    set.iter().fold(block(id), |b, (k, v)| content::with_property(b, k, v).unwrap_or_else(|| panic!("{id}: {k}={v}")))
}

fn world() -> World {
    let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
    for x in -1..=1 {
        for z in -1..=1 {
            world.receive_chunk(IVec3::new(x, 4, z), Arc::new(ChunkData::Uniform(Block::AIR)));
        }
    }
    world
}

const AT: IVec3 = IVec3::new(8, 140, 8);

#[test]
fn a_second_registration_is_refused_and_changes_nothing() {
    mods();
    let ore = block("gems:ruby_ore");
    let again = content::register(&[ContentPack { id: "late".into(), ..Default::default() }]);
    assert_eq!(again.unwrap_err(), RegisterError::Twice);
    assert_eq!(content::mods().iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["alloys", "gems"]);
    assert_eq!(block("gems:ruby_ore"), ore);
}

#[test]
fn names_and_properties_go_both_ways() {
    mods();
    for ty in content::blocks() {
        assert_eq!(Block::from_name(ty.id), Some(ty.default_state()), "{}", ty.id);
        assert_eq!(Item::from_name(ty.id), Some(Item::from_block(ty.default_state())));
        for b in ty.states() {
            assert_eq!((b.name(), content::block_type(b).map(|t| t.id)), (ty.id, Some(ty.id)));
            let set = content::properties(b);
            let back = set.iter().fold(ty.default_state(), |b, (k, v)| content::with_property(b, k, v).unwrap());
            assert_eq!(back, b, "{set:?}");
            assert!(set.iter().all(|(k, v)| content::property(b, k) == Some(*v)));
            // Every state drops and stacks as one item.
            assert_eq!(Item::from_block(b).name(), ty.id);
        }
    }
    for ty in content::items() {
        assert_eq!((Item::from_name(ty.id), ty.item.name()), (Some(ty.item), ty.id));
        assert_eq!(java_id(&Stack::new(ty.item, 1)), ty.id);
    }
    assert_eq!(Item::from_name("gems:nothing"), None);
    assert_eq!(Block::from_name("gems:ruby"), None);
    assert_eq!(content::with_property(block("gems:lamp"), "lit", "maybe"), None);
    assert_eq!(content::with_property(Block::STONE, "lit", "true"), None);
    assert_eq!(Stack::new(item("gems:ruby"), 1).display_name(), "Ruby");
    assert_eq!(Stack::new(block("gems:ruby_ore"), 1).display_name(), "Ruby Ore");
    assert_eq!(Stack::new(block("gems:ruby_sand"), 1).display_name(), "Ruby Sand");
}

#[test]
fn a_block_mines_by_its_hardness_tool_and_level() {
    mods();
    let ore = block("gems:ruby_ore");
    assert_eq!((ore.hardness(), ore.blast_resistance()), (3.0, 5.0));
    let pick = |tier| Item::tool(ToolKind::Pickaxe, tier);
    assert!(!mining::can_harvest(ore, None));
    assert!(!mining::can_harvest(ore, Some(pick(Tier::Stone))));
    assert!(!mining::can_harvest(ore, Some(Item::tool(ToolKind::Axe, Tier::Diamond))));
    assert!(mining::can_harvest(ore, Some(pick(Tier::Iron))));
    assert!(mining::can_harvest(ore, Some(item("gems:ruby_pickaxe"))));
    let digger = |held: Option<Item>| Digger {
        held: held.map(|i| Stack::new(i, 1)),
        helmet: Enchants::NONE,
        eyes_in_water: false,
        on_ground: true,
        attrs: None,
    };
    let per_tick = |b, held| mining::dig_progress(b, digger(held), 1.0);
    // Java's `getDestroyProgress`: speed / hardness / 30, or / 100 without
    // the right tool.
    assert_eq!(per_tick(ore, Some(pick(Tier::Iron))), 6.0 / 3.0 / 30.0);
    assert_eq!(per_tick(ore, Some(item("gems:ruby_pickaxe"))), 12.0 / 3.0 / 30.0);
    assert_eq!(per_tick(ore, None), 1.0 / 3.0 / 100.0);
    // Its own tool speeds up the game's blocks too, and only its own.
    assert_eq!(per_tick(Block::STONE, Some(item("gems:ruby_pickaxe"))), 12.0 / 1.5 / 30.0);
    assert_eq!(per_tick(Block::DIRT, Some(item("gems:ruby_pickaxe"))), 1.0 / 0.5 / 30.0);
    assert_eq!(per_tick(block("gems:ruby_sand"), Some(Item::tool(ToolKind::Shovel, Tier::Iron))), 6.0 / 0.5 / 30.0);
    // `-1` can't be broken.
    assert_eq!(per_tick(block("gems:crystal"), Some(pick(Tier::Netherite))), 0.0);
}

/// Digs the block at [`AT`] with `held` until it goes.
fn dig(b: Block, held: Option<Item>) -> (World, PlayerSession) {
    let mut w = world();
    w.set_block(AT, b);
    let mut s = PlayerSession::new(PlayerId(3), DVec3::new(6.5, 139.0, 8.5));
    s.player.on_ground = true;
    s.inventory.slots[0] = held.map(|i| Stack::new(i, 1));
    let mut e = Entities::new(7);
    for _ in 0..4000 {
        if !matches!(s.tick_mining(0, &mut w, &mut e, &GameRules::default()).unwrap(), Outcome::Hit { .. }) {
            assert_eq!(w.get_block(AT), Some(Block::AIR));
            return (w, s);
        }
    }
    panic!("{} never broke", b.name());
}

#[test]
fn a_dug_block_drops_itself_nothing_or_what_its_loot_table_says() {
    mods();
    let drops = |b: Block, held| dig(b, held).0.drops.iter().map(|(_, s)| *s).collect::<Vec<_>>();
    let ore = block("gems:ruby_ore");
    let pick = Some(item("gems:ruby_pickaxe"));
    assert_eq!(drops(ore, pick), [Stack::new(ore, 1)]);
    assert_eq!(drops(ore, None), [], "the wrong tool");
    // Every state gives the item of the default one.
    let lamp = with("gems:lamp", &[("lit", "true"), ("facing", "east")]);
    assert_eq!(drops(lamp, None), [Stack::new(block("gems:lamp"), 1)]);
    assert_eq!(drops(with("gems:post", &[("facing", "east")]), None), []);
    // A tool of a mod wears.
    let (_, s) = dig(ore, pick);
    assert_eq!(s.inventory.slots[0].unwrap().damage, 1);
    assert_eq!(item("gems:ruby_pickaxe").durability(), Some(700));
}

#[test]
fn a_loot_drop_reads_the_mods_own_table_and_nothing_without_one() {
    mods();
    let _held = common::lock();
    let crystal = block("gems:crystal");
    let mut w = world();
    let broken = |w: &mut World| {
        w.set_block(AT, crystal);
        w.drops.clear();
        w.spill_block(AT, crystal);
        w.drops.iter().map(|(_, s)| *s).collect::<Vec<_>>()
    };
    assert_eq!(broken(&mut w), []);
    let dir = common::world_dir("mod-content", "loot");
    let table = r#"{"type": "minecraft:block", "pools": [{"rolls": 1, "entries": [
        {"type": "minecraft:item", "name": "minecraft:diamond"}]}]}"#;
    common::pack(&dir, "gems", &[("data/gems/loot_table/blocks/crystal.json", table)]);
    let _packs = common::install(&dir);
    assert_eq!(broken(&mut w), [Stack::new(Item::DIAMOND, 1)]);
    // `drops: self` reads no table, whatever a pack has.
    let table = table.replace("diamond", "stick");
    common::pack(&dir, "gems", &[("data/gems/loot_table/blocks/ruby_ore.json", &table)]);
    let _packs = common::install(&dir);
    w.drops.clear();
    w.spill_block(AT, block("gems:ruby_ore"));
    assert_eq!(w.drops.iter().map(|(_, s)| s.item).collect::<Vec<_>>(), [Item::from_block(block("gems:ruby_ore"))]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Places `item` from an eye at `eye` looking at `point`.
fn place(w: &mut World, item: Item, eye: DVec3, point: DVec3) -> Option<Block> {
    let mut s = PlayerSession::new(PlayerId::HOST, DVec3::ZERO);
    s.inventory.slots[0] = Some(Stack::new(item, 3));
    let d = (point - eye).normalize();
    s.player.pos = eye - DVec3::Y * EYE_HEIGHT;
    s.player.yaw = d.z.atan2(d.x) as f32;
    s.player.pitch = d.y.asin() as f32;
    let out = s.place_held(0, w, &[]);
    let voxelcraft::session::placement::Outcome::Placed { cell, .. } = out.ok()? else { return None };
    assert_eq!(s.inventory.slots[0].unwrap().count, 2);
    w.get_block(cell)
}

#[test]
fn placing_turns_a_block_by_the_clicked_face_and_the_players_view() {
    mods();
    let centre = AT.as_dvec3() + DVec3::splat(0.5);
    // Clicking each side of a stone from that side.
    for (from, axis, front, all) in [
        (DVec3::new(3.0, 0.2, 0.0), "x", "east", "east"),
        (DVec3::new(-3.0, 0.2, 0.0), "x", "west", "west"),
        (DVec3::new(0.0, 0.2, 3.0), "z", "south", "south"),
        (DVec3::new(0.0, 0.2, -3.0), "z", "north", "north"),
        (DVec3::new(0.3, 4.0, 0.0), "y", "east", "up"),
        (DVec3::new(0.0, -3.0, 0.3), "y", "south", "down"),
    ] {
        for (id, property, value) in
            [("gems:pillar", "axis", axis), ("gems:lamp", "facing", front), ("gems:nozzle", "facing", all)]
        {
            let mut w = world();
            w.set_block(AT, Block::STONE);
            let placed = place(&mut w, item(id), centre + from, centre).unwrap_or_else(|| panic!("{id} from {from}"));
            assert_eq!(content::property(placed, property), Some(value), "{id} from {from}");
            // The rest keep their defaults.
            assert_eq!(placed, with(id, &[(property, value)]));
        }
    }
}

#[test]
fn all_facing_breaks_equal_look_components_like_a_dispenser() {
    use voxelcraft::{session::placement::PlaceContext, world::block::Facing};

    mods();
    // Direction.orderedByNearest prefers a horizontal axis to Y, and Z to X.
    // Supply exact ties here, without converting through yaw and pitch.
    for (look, front) in [
        (Vec3::new(1., 1., 0.), "west"),
        (Vec3::new(0., 1., -1.), "south"),
        (Vec3::new(-1., 0., 1.), "north"),
        (Vec3::new(-1., -1., -1.), "south"),
    ] {
        let ctx = PlaceContext {
            clicked: AT,
            clicked_block: Block::STONE,
            face: IVec3::Y,
            click: DVec3::new(0.5, 1., 0.5),
            at: AT + IVec3::Y,
            facing: Facing::South,
            look: look.normalize(),
            sneaking: false,
        };
        let placed = content::placed(block("gems:nozzle"), &ctx).unwrap();
        assert_eq!(content::property(placed, "facing"), Some(front), "{look}");
    }
}

#[test]
fn creative_picking_and_breaking_work_on_a_custom_block() {
    mods();
    let mut w = world();
    w.set_block(AT, with("gems:lamp", &[("lit", "true")]));
    let mut s = PlayerSession::new(PlayerId(3), DVec3::new(6.5, 139.0, 8.5));
    s.set_mode(GameMode::Creative);
    s.pick_block(0, &w);
    assert!(s.inventory.slots.iter().flatten().any(|s| s.item == item("gems:lamp")));
    let mut e = Entities::new(7);
    s.inventory.slots[0] = None;
    assert!(matches!(s.tick_mining(0, &mut w, &mut e, &Default::default()).unwrap(), Outcome::Broken { .. }));
    assert!(w.drops.is_empty());
}

#[test]
fn light_comes_out_and_goes_through_as_defined() {
    mods();
    let mut w = world();
    w.set_block(AT, block("gems:lamp"));
    assert_eq!((w.block_light(AT + IVec3::Y), w.block_light(AT + IVec3::Y * 4)), (11, 8));
    // Walled in on all sides: cubes stop it, glass and a slab's open side
    // don't.
    let around = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::NEG_Y, IVec3::Y];
    for d in around {
        w.set_block(AT + d, block("gems:ruby_ore"));
    }
    assert_eq!(w.block_light(AT + IVec3::Y * 2), 0);
    w.set_block(AT + IVec3::Y, block("gems:ruby_glass"));
    assert_eq!(w.block_light(AT + IVec3::Y * 2), 10);
    // The slab's whole bottom face stops what comes from below.
    w.set_block(AT + IVec3::Y, block("gems:slab"));
    assert_eq!(w.block_light(AT + IVec3::Y * 2), 0);
    w.set_block(AT + IVec3::Y, Block::AIR);
    w.set_block(AT + IVec3::X, block("gems:slab"));
    assert!(w.block_light(AT + IVec3::X * 2) > 0);
    w.set_block(AT, Block::AIR);
    assert_eq!(w.block_light(AT + IVec3::Y), 0);
}

#[test]
fn shapes_collide_and_show_what_the_definition_draws() {
    mods();
    let none = |_| Block::AIR;
    let boxes = |b: Block| {
        let list = |s: shape::Boxes| s.as_slice().iter().map(|b| (b.min, b.max)).collect::<Vec<_>>();
        (
            list(shape::collision_or_cube(b, none, Block::AIR, shape::Above::NONE)),
            list(shape::outline(b, none, Block::AIR)),
        )
    };
    type Corners = Vec<([u8; 3], [u8; 3])>;
    let full: Corners = vec![([0, 0, 0], [16, 16, 16])];
    let low = vec![([0, 0, 0], [16, 8, 16])];
    assert_eq!(boxes(block("gems:slab")), (low.clone(), low));
    assert_eq!(boxes(block("gems:ruby_ore")), (full.clone(), full.clone()));
    let (solid, seen) = boxes(block("gems:sprout"));
    assert!(solid.is_empty() && !seen.is_empty());
    // Nothing to draw, but it can still be aimed at and broken.
    assert_eq!(boxes(block("gems:air_marker")), (vec![], full));
    // The post stands at the north side of its cell, and turns.
    for (facing, min, max) in [
        ("north", [6, 0, 0], [10, 16, 4]),
        ("east", [12, 0, 6], [16, 16, 10]),
        ("south", [6, 0, 12], [10, 16, 16]),
        ("west", [0, 0, 6], [4, 16, 10]),
    ] {
        let post = vec![(min, max)];
        assert_eq!(boxes(with("gems:post", &[("facing", facing)])), (post.clone(), post), "{facing}");
    }
}

#[test]
fn a_player_stands_on_and_walks_through_custom_shapes() {
    mods();
    let half = Vec3::new(0.3, 0.9, 0.3).as_dvec3();
    let drop_on = |b: Block| {
        let mut w = world();
        w.set_block(AT, b);
        let mut found = Vec::new();
        let at = AT.as_dvec3() + DVec3::new(0.5, 1.4, 0.5);
        voxelcraft::physics::colliders(&w, at - half - DVec3::Y * 2.0, at + half, &mut found);
        voxelcraft::physics::collide_axis(&found, at - DVec3::new(0.3, 0.0, 0.3), at + half, 1, -2.0)
    };
    assert!((drop_on(block("gems:ruby_ore")) + 0.4).abs() < 1e-9);
    assert!((drop_on(block("gems:slab")) + 0.9).abs() < 1e-9);
    assert_eq!(drop_on(block("gems:sprout")), -2.0);
    assert_eq!(drop_on(block("gems:air_marker")), -2.0);
}

#[test]
fn meshes_draw_every_shape_in_its_pass_with_its_own_layers() {
    mods();
    let layer = |texture: &str| content::textures().find(|(_, t)| *t == texture).map(|(l, _)| l).unwrap();
    let quads = |b: Block| {
        let mut w = world();
        w.set_block(AT, b);
        let m = mesh::build(&w.mesh_input(IVec3::new(0, 4, 0)), &mut Region::default());
        let per_pass = m.face_quads.map(|p| p.iter().sum::<u32>());
        (per_pass, m.quads.iter().map(|q| quad_layer(*q)).collect::<Vec<_>>())
    };
    let passes = |pass: usize, n: u32| std::array::from_fn(|i| if i == pass { n } else { 0 });
    assert_eq!(quads(block("gems:ruby_ore")), (passes(mesh::OPAQUE, 6), vec![layer("gems:block/ruby_ore"); 6]));
    let glass = (passes(mesh::TRANSLUCENT, 6), vec![layer("gems:block/ruby_glass"); 6]);
    assert_eq!(quads(block("gems:ruby_glass")), glass);
    let (drawn, layers) = quads(block("gems:sprout"));
    assert_eq!(drawn, passes(mesh::CROSS, layers.len() as u32));
    assert!(!layers.is_empty());
    assert!(layers.iter().all(|&l| l == layer("gems:block/sprout")));
    let (drawn, layers) = quads(block("gems:slab"));
    assert_eq!(drawn.iter().sum::<u32>(), 6);
    assert!(layers.iter().all(|&l| l == layer("gems:block/lamp")), "{layers:?}");
    assert_eq!(quads(block("gems:air_marker")), ([0; 4], vec![]));
    // No texture of its own: the missing one.
    let (_, layers) = quads(block("gems:nozzle"));
    assert_eq!(layers, [content::MISSING_LAYER; 6]);
    // A pillar's ends turn with it.
    for (axis, ends) in [("y", 2), ("x", 2), ("z", 2)] {
        let b = with("gems:pillar", &[("axis", axis)]);
        let (_, layers) = quads(b);
        assert_eq!(layers.iter().filter(|&&l| l == layer("gems:block/pillar_top")).count(), ends, "{axis}");
        let face = match axis {
            "x" => 0,
            "y" => 2,
            _ => 4,
        };
        assert_eq!(b.info().tex[face], layer("gems:block/pillar_top"), "{axis}");
    }
    assert_eq!(block("gems:ruby_ore").kind(), RenderKind::Opaque);
}

#[test]
fn gravity_and_fire_follow_the_definition() {
    mods();
    let sand = block("gems:ruby_sand");
    let mut w = world();
    w.set_block(AT - IVec3::Y * 4, Block::STONE);
    w.set_block(AT, sand);
    assert_eq!((w.get_block(AT), w.falling_blocks().len()), (Some(Block::AIR), 1));
    let mut w2 = world();
    w2.set_block(AT - IVec3::Y * 4, Block::STONE);
    w2.load_falling(&w.falling_to_string());
    for w in [&mut w, &mut w2] {
        for _ in 0..200 {
            w.tick_falling(0.05);
        }
        assert_eq!((w.get_block(AT - IVec3::Y * 3), w.falling_blocks().len()), (Some(sand), 0));
    }
    assert!(!block("gems:ruby_ore").has_gravity());
}

#[test]
fn items_have_the_numbers_their_definitions_give() {
    mods();
    let (ruby, pick, axe) = (item("gems:ruby"), item("gems:ruby_pickaxe"), item("gems:plain_axe"));
    assert!(ruby.is_rare() && !ruby.is_epic() && ruby.has_glint());
    assert_eq!((ruby.max_stack(), pick.max_stack(), item("gems:jam").max_stack()), (64, 1, 16));
    assert_eq!(item("gems:crystal").max_stack(), 16);
    assert_eq!((mining::attack_damage(Some(pick)), mining::attack_speed(Some(pick))), (7.0, 1.5));
    // Without numbers of its own a tool has the vanilla ones of its level.
    let iron = Item::tool(ToolKind::Axe, Tier::Iron);
    assert_eq!(mining::attack_damage(Some(axe)), mining::attack_damage(Some(iron)));
    assert!((mining::attack_speed(Some(axe)) - mining::attack_speed(Some(iron))).abs() < 1e-6);
    assert_eq!(axe.durability(), iron.durability());
    let lore: Vec<String> =
        voxelcraft::inventory::extra::lore_lines(&Stack::new(ruby, 1)).into_iter().map(|t| t.into_string()).collect();
    assert_eq!(lore, ["Shiny"]);
    // Fuel through the furnaces' own path, and only where it says so.
    use voxelcraft::content::fuel;
    assert_eq!(fuel::ticks(item("gems:ember")), Some(2400));
    assert_eq!(voxelcraft::world::furnace::burn_time(item("gems:ember")), Some(120.0));
    for id in ["gems:ruby", "gems:plain_axe", "gems:ruby_ore"] {
        assert_eq!(fuel::ticks(item(id)), None, "{id}");
    }
    // Borrowing a tier doesn't make it that tier's item.
    assert!(!voxelcraft::smithing::is_upgrade_base(pick));
    assert!(!voxelcraft::enchant::repairs(pick, Item::DIAMOND));
}

#[test]
fn food_is_eaten_through_the_normal_path() {
    mods();
    let mut s = PlayerSession::new(PlayerId(3), DVec3::new(4.5, 145., 4.5));
    s.inventory.slots[0] = Some(Stack::new(item("gems:jam"), 3));
    let mut e = Entities::new(7);
    // `can_always_eat`: with a full bar.
    let mut ate = 0;
    for _ in 0..64 {
        ate += s.tick_consumption(0, true, &mut e).unwrap().completed.is_some() as u32;
    }
    assert!(ate >= 1);
    assert_eq!(s.inventory.slots[0].unwrap().count, 3 - ate as u8);
    let mut s = PlayerSession::new(PlayerId(3), DVec3::new(4.5, 145., 4.5));
    s.vitals.hunger.food = 8.;
    s.vitals.hunger.saturation = 0.;
    s.inventory.slots[0] = Some(Stack::new(item("gems:jam"), 1));
    while s.inventory.slots[0].is_some() {
        s.tick_consumption(0, true, &mut e).unwrap();
    }
    assert_eq!((s.vitals.hunger.food, s.vitals.hunger.saturation), (13.0, 3.5));
}

#[test]
fn creative_tabs_list_mod_content_last_in_the_tab_it_names() {
    mods();
    let c = voxelcraft::creative::catalogue();
    let ids = |tab: &str| -> Vec<String> {
        let t = c.tabs.iter().find(|t| t.id == tab).unwrap();
        t.items.iter().map(java_id).filter(|id| id.contains(':') && !id.starts_with("minecraft:")).collect()
    };
    let blocks = ids("building_blocks");
    assert_eq!(blocks.first().map(String::as_str), Some("alloys:bronze"));
    assert!(blocks.contains(&"gems:ruby_ore".to_owned()));
    assert_eq!(ids("tools_and_utilities"), ["gems:plain_axe", "gems:ruby_pickaxe"]);
    assert_eq!(ids("food_and_drinks"), ["gems:jam"]);
    assert_eq!(ids("ingredients"), ["alloys:tin", "alloys:zinc", "gems:ember", "gems:ruby"]);
    let hits = |q: &str| c.search_hits(q).iter().map(|&i| java_id(&c.search[usize::from(i)])).collect::<Vec<_>>();
    assert_eq!(hits("ruby ore"), ["gems:ruby_ore"]);
    assert_eq!(hits("gems:ruby_p"), ["gems:ruby_pickaxe"]);
    assert!(hits("minecraft:stone").iter().all(|id| !id.starts_with("gems:")));
    let all: Vec<Item> = Item::all_items().collect();
    assert_eq!(all.iter().filter(|i| content::owns_item(i.0)).count(), content::items().len());
}

#[test]
fn stacks_are_written_by_name_and_only_for_mods() {
    mods();
    let ruby = Stack::new(item("gems:ruby"), 3);
    // The number is the same for every item of a mod, and no game's item.
    let text = "8191:3:0::0::0:~:~:~:~:~:gems.ruby";
    assert_eq!(stack_to_string(Some(ruby)), text);
    assert_eq!(stack_from_str(text), Some(Some(ruby)));
    let ore = Stack::new(block("gems:ruby_ore"), 64);
    let text = "8191:64:0::0::0:~:~:~:~:~:gems.ruby_ore";
    assert_eq!(stack_to_string(Some(ore)), text);
    assert_eq!(stack_from_str(text), Some(Some(ore)));
    assert_eq!(stack_to_string(Some(Stack::new(Item::DIAMOND, 3))), format!("{}:3", Item::DIAMOND.0));
    let mut worn = Stack::new(item("gems:ruby_pickaxe"), 1);
    worn.damage = 12;
    assert_eq!(stack_to_string(Some(worn)), "8191:1:12::0::0:~:~:~:~:~:gems.ruby_pickaxe");
    // An `item_name` component shares the field.
    worn.item_name = ItemName::new("filled_map.explorer_jungle");
    let text = "8191:1:12::0::0:~:~:~:~:~:gems.ruby_pickaxe.filled_map.explorer_jungle";
    assert_eq!(stack_to_string(Some(worn)), text);
    assert_eq!(stack_from_str(text), Some(Some(worn)));
    // A number of the range is nobody's, though something has it now.
    for id in [item("gems:ruby").0, Item::from_block(block("gems:ruby_ore")).0] {
        assert_eq!(stack_from_str(&format!("{id}:3")), Some(None));
    }
    assert_eq!(stack_from_str("8191:3"), Some(None));
    assert_eq!(stack_from_str("8191:3:0::0::0:~:~:~:~:~:~"), Some(None));
    for bad in ["gems.", ".ruby", "gems", "gems.ru/by", "minecraft.stone", "Gems.ruby", "gems.ruby.", ""] {
        assert_eq!(stack_from_str(&format!("8191:3:0::0::0:~:~:~:~:~:{bad}")), None, "{bad}");
    }
    // An item of a mod that isn't there keeps its name, count and wear.
    let text = "8191:1:40::0::0:~:~:~:~:~:lost_mod.sword";
    let lost = stack_from_str(text).unwrap().unwrap();
    assert_eq!((lost.item, lost.missing()), (content::MISSING_ITEM, Some("lost_mod:sword")));
    assert_eq!(lost.display_name(), "lost_mod:sword");
    assert_eq!(stack_to_string(Some(lost)), text);
    assert!(!lost.stacks_with(&lost));
    let other = stack_from_str("8191:1:0::0::0:~:~:~:~:~:lost_mod.bow").unwrap().unwrap();
    assert_ne!(lost, other);
    // It moves between slots like any stack, and never into another's.
    let mut inventory = Inventory::default();
    for stack in [lost, other, lost] {
        assert_eq!(inventory.add_stack(stack), 0);
    }
    assert_eq!(inventory.slots.iter().flatten().filter(|s| s.missing().is_some()).count(), 3);
    let back = Inventory::deserialize(&inventory.serialize()).unwrap();
    assert_eq!(back.slots, inventory.slots);
}

/// With the same mods on both sides: a guest is sent a custom block with its
/// properties, and places one that the host turns towards it.
#[test]
fn a_lan_guest_sees_and_places_custom_blocks() {
    use voxelcraft::lan::{Connection, Packet, headless::HeadlessHost};
    mods();
    let mut chunk = ChunkData::Uniform(Block::AIR);
    for (x, z) in (0..32).flat_map(|x| (0..32).map(move |z| (x, z))) {
        chunk.set(x, 22, z, Block::STONE);
    }
    chunk.set(3, 24, 0, Block::STONE);
    let pillar = with("gems:pillar", &[("axis", "z")]);
    chunk.set(8, 24, 8, pillar);
    let mut saved = rustc_hash::FxHashMap::default();
    saved.insert(IVec3::new(0, 4, 0), Arc::new(chunk));
    let host_world = World::new_headless(Arc::new(Generator::new(12345)), saved, 2);
    let spawn = DVec3::new(0.5, 151.0, 0.5);
    let mut host = HeadlessHost::new("127.0.0.1:0".parse().unwrap(), host_world, spawn, GameMode::Creative).unwrap();
    let mut guest = Connection::connect(host.address(), "Alex").unwrap();
    let mut seen = World::new_remote(Arc::new(Generator::new(12345)), 2);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let placed = IVec3::new(2, 152, 0);
    let mut asked = false;
    while seen.get_block(placed) != Some(with("gems:lamp", &[("facing", "west")])) {
        assert!(std::time::Instant::now() < deadline, "asked: {asked}, there: {:?}", seen.get_block(placed));
        host.step().unwrap();
        for packet in guest.poll().unwrap() {
            match packet {
                Packet::Chunk { pos, data } => seen.receive_chunk(pos, data),
                Packet::Edits { pos, cells } => seen.receive_edits(pos, &cells),
                _ => {}
            }
        }
        if !asked && seen.get_block(IVec3::new(8, 152, 8)) == Some(pillar) {
            let agent = host.players.get_mut("Alex").unwrap();
            let slot = agent.selected;
            agent.session.inventory.slots[slot] = Some(Stack::new(block("gems:lamp"), 2));
            guest.send(Packet::Command("place".into())).unwrap();
            asked = true;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(host.world.get_block(placed), seen.get_block(placed));
}

/// `chunks.bin`, which only stands in for the region folder, names mod
/// blocks too, and damage to it never becomes a block or a crash.
#[test]
fn chunks_bin_names_the_blocks_of_mods() {
    use voxelcraft::mods::content::saved;
    use voxelcraft::world::storage::{LevelInfo, Storage};
    mods();
    let dir = std::env::temp_dir().join(format!("voxelcraft-mod-chunks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join("chunks.bin");
    let storage = Storage::new(&dir);
    let level = LevelInfo { seed: 7, player: None, props: Default::default() };
    let mut mixed = ChunkData::Uniform(Block::STONE);
    let lamp = with("gems:lamp", &[("lit", "true"), ("facing", "west")]);
    mixed.set(1, 2, 3, lamp);
    mixed.set(4, 5, 6, block("gems:ruby_ore"));
    let plain = Arc::new(ChunkData::Uniform(Block::DIRT));
    let chunks = [(IVec3::new(1, 4, 2), Arc::new(mixed)), (IVec3::new(2, 4, 2), plain)];
    storage.save(&level, &chunks).unwrap();
    let bytes = std::fs::read(&file).unwrap();
    assert_eq!(&bytes[..4], b"VXC5");
    let text = "gems:lamp[colour=red,facing=west,lit=true]";
    let at = bytes.windows(text.len()).position(|w| w == text.as_bytes()).expect("the name");
    let cells = |at: IVec3| {
        let chunk = &storage.load_chunks().unwrap()[&at];
        [chunk.get(1, 2, 3), chunk.get(4, 5, 6), chunk.get(0, 0, 0)]
    };
    assert_eq!(cells(chunks[0].0), [lamp, block("gems:ruby_ore"), Block::STONE]);
    assert_eq!(cells(chunks[1].0), [Block::DIRT; 3]);

    // Without the lamp's mod the name stays, and is written back the same.
    let mut other = bytes.clone();
    other[at..at + 4].copy_from_slice(b"gone");
    std::fs::write(&file, &other).unwrap();
    let [gone, ore, _] = cells(chunks[0].0);
    assert!(saved::is_missing(gone) && ore == block("gems:ruby_ore"));
    assert_eq!(saved::state_name(gone).unwrap(), text.replace("gems", "gone"));
    let loaded: Vec<_> = chunks.iter().map(|(p, _)| (*p, storage.load_chunks().unwrap()[p].clone())).collect();
    storage.save(&level, &loaded).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), other);

    // Cut anywhere or with any one byte changed, it loads or it doesn't.
    let kept = |bytes: &[u8]| {
        std::fs::write(&file, bytes).unwrap();
        storage.load_chunks().map(|c| c.len()).unwrap_or(0)
    };
    assert!((0..bytes.len()).all(|n| kept(&bytes[..n]) == 0));
    for i in 4..bytes.len() {
        for flip in [1, 0x80, 0xff] {
            let mut damaged = bytes.clone();
            damaged[i] ^= flip;
            kept(&damaged);
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}
