//! Structure files and commands copy a block's own inventory and progress.

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use glam::{DVec3, IVec2, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::block_nbt::block_data;
use voxelcraft::commands::{LevelRef, PlayerRef, Server};
use voxelcraft::content::shulker_box;
use voxelcraft::datapack::{DataPackConfig, PackManager};
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::inventory::Stack;
use voxelcraft::inventory::components::{Payload, PotDecorations};
use voxelcraft::item::Item;
use voxelcraft::nbt::{Compound, Tag, binary};
use voxelcraft::potion::Potion;
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::{Block, Facing};
use voxelcraft::world::region::RegionStore;
use voxelcraft::world::structure_block::{Action, Entity, Mode};
use voxelcraft::world::terrain::{Dimension, Generator};
use voxelcraft::world::{jukebox, utilities};

const EDITOR: IVec3 = IVec3::new(4, 80, 4);
const SRC: IVec3 = IVec3::new(5, 80, 4);
const DST: IVec3 = IVec3::new(5, 80, 8);
const LEVEL: Dimension = Dimension::Overworld;
const OP: PermissionLevel = PermissionLevel::Gamemasters;

struct Game {
    root: PathBuf,
    world: World,
    session: PlayerSession,
    entities: Entities,
    rules: GameRules,
    packs: PackManager,
}

impl Game {
    fn new(name: &str) -> Self {
        let root = common::world_dir("structure-inventories", name);
        let mut world = World::new_headless(Arc::new(Generator::new(1)), Default::default(), 2);
        world.load_test_column(IVec2::ZERO, 64);
        assert!(world.set_block(EDITOR, Block::STRUCTURE_BLOCK));
        let mut session = PlayerSession::new(PlayerId::HOST, EDITOR.as_dvec3() + DVec3::new(0.5, -1.0, 3.5));
        session.mode = GameMode::Creative;
        session.operator = true;
        let packs = PackManager::open(Some(&root), &DataPackConfig::default());
        Self { root, world, session, entities: Entities::new(1), rules: GameRules::default(), packs }
    }

    fn server(&mut self) -> Server<'_> {
        let player = PlayerRef { name: "Ada".into(), selected: 0, session: &mut self.session };
        let level = LevelRef { dimension: LEVEL, world: &mut self.world, entities: &mut self.entities };
        let mut server = Server::new(vec![player], LEVEL, vec![level], &self.rules, 1);
        server.packs = Some(&mut self.packs);
        server
    }

    #[track_caller]
    fn ok(&mut self, line: &str) -> String {
        let reply = self.server().run(0, OP, line);
        assert!(reply.errors.is_empty(), "{line} returned {reply:?}");
        reply.feedback.join("\n")
    }

    #[track_caller]
    fn edit(&mut self, action: Action, size: IVec3) {
        self.edit_with_strict(action, size, false);
    }

    #[track_caller]
    fn edit_with_strict(&mut self, action: Action, size: IVec3, strict: bool) {
        let (mode, offset, message) = match action {
            Action::Save => (Mode::Save, SRC - EDITOR, "Structure saved"),
            Action::Load => (Mode::Load, DST - EDITOR, "Structure loaded"),
            _ => unreachable!(),
        };
        let edit = Entity { name: "test:inventory".into(), mode, offset, size, strict, ..Entity::default() };
        let reply = self.server().edit_structure(0, OP, LEVEL, EDITOR, action, edit);
        assert!(reply.as_ref().is_some_and(|s| s.starts_with(message)), "{reply:?}");
    }

    fn save(&mut self, size: IVec3) -> Compound {
        self.edit(Action::Save, size);
        // Make the next placement use the gzip file, even in this world.
        self.packs = PackManager::open(Some(&self.root), &DataPackConfig::default());
        binary::read(&fs::read(self.root.join("generated/test/structure/inventory.nbt")).unwrap()).unwrap()
    }

    fn data(&self, p: IVec3) -> Compound {
        let mut data = block_data(&self.world, p).unwrap_or_else(|| panic!("no block data at {p}"));
        for key in ["x", "y", "z"] {
            data.remove(key);
        }
        data
    }

    fn reload_column(&mut self) {
        let (store, damage) = RegionStore::open(self.root.join("regions"), true).unwrap();
        assert!(damage.is_empty());
        self.world.attach_regions(store, Some(Default::default()), 0, true);
        self.world.unload_test_column(IVec2::ZERO);
        self.world.flush_regions().unwrap();
        self.world.load_test_column(IVec2::ZERO, 64);
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn a_brewing_stand_keeps_reagent_fuel_and_potion_components_and_finishes_the_brew_once() {
    let mut g = Game::new("brewing");
    g.world.set_block(SRC, Block::BREWING_STAND);
    let b = g.world.brewing_stand_mut(SRC).unwrap();
    let water = Some(Stack::new(Item::potion(Potion::WATER), 1));
    b.bottles = [water, None, water];
    b.ingredient = Some(Stack::new(Item::NETHER_WART, 2));
    b.fuel = Some(Stack::new(Item::BLAZE_POWDER, 3));
    g.world.tick_brewing(0.1);
    g.ok(r#"data merge block 5 80 4 {CustomName:{text:"Apothecary",color:"blue"},lock:{items:"minecraft:stick"}}"#);
    let expected = g.data(SRC);
    assert_eq!(expected.int("BrewTime"), Some(399));
    assert_eq!(expected.int("Fuel"), Some(19));
    assert_eq!(
        expected
            .list("Items")
            .unwrap()
            .iter()
            .map(|t| t.as_compound().unwrap().int("Slot").unwrap())
            .collect::<Vec<_>>(),
        [0, 2, 3, 4]
    );
    g.save(IVec3::ONE);
    g.world.set_block(DST, g.world.get_block(SRC).unwrap());
    g.world.brewing_stand_mut(DST).unwrap().bottles[1] = Some(Stack::new(Item::GLASS_BOTTLE, 1));
    g.edit(Action::Load, IVec3::ONE);
    assert_eq!(g.data(DST), expected);
    assert_eq!(g.world.brewing_stand(DST).unwrap().bottles, [water, None, water]);
    assert_eq!(g.world.custom_name(DST), Some("Apothecary"));
    assert!(!g.world.may_unlock(DST, None, false));
    assert!(g.world.may_unlock(DST, Some(&Stack::new(Item::STICK, 1)), false));
    g.reload_column();
    assert_eq!(g.data(DST), expected);
    g.world.tick_brewing(19.95);
    let b = g.world.brewing_stand(DST).unwrap();
    let awkward = Some(Stack::new(Item::potion(Potion::AWKWARD), 1));
    assert_eq!(b.bottles, [awkward, None, awkward]);
    assert_eq!(b.ingredient, Some(Stack::new(Item::NETHER_WART, 1)));
    assert_eq!(b.fuel, Some(Stack::new(Item::BLAZE_POWDER, 2)));
    assert_eq!((b.brew_ticks, b.fuel_left), (0, 19));
    assert!(g.world.drops.is_empty());
}

#[test]
fn restoring_a_jukebox_never_ejects_restarts_or_advances_the_playlist() {
    let mut g = Game::new("playlist");
    let playing = Stack::new(jukebox::FLURRY, 1);
    let next = Stack::new(jukebox::DISC_5, 1);
    for p in [SRC, DST] {
        g.world.set_block(p, jukebox::JUKEBOX);
        g.world.set_block(p + IVec3::Y, Block::CHEST);
        g.world.chest_mut(p + IVec3::Y).unwrap().slots[3] = Some(next);
    }
    assert!(g.world.insert_disc(SRC, playing));
    assert!(g.world.insert_disc(DST, Stack::new(jukebox::DISC_OTHERSIDE, 1)));
    g.world.set_jukebox_playlist(SRC, Some(2));
    for _ in 0..23 {
        g.world.tick_jukeboxes();
    }
    let starts = g.world.records_started.len();
    let data = g.data(SRC);
    assert_eq!(data.get("ticks_since_song_started"), Some(&Tag::Long(23)));
    assert_eq!(data.int("playlist_position"), Some(2));
    assert_eq!(data.compound("RecordItem").unwrap().string("id"), Some("minecraft:music_disc_flurry"));
    g.save(IVec3::ONE);
    g.edit(Action::Load, IVec3::ONE);
    assert_eq!(g.data(DST), data);
    assert_eq!(g.world.records_started.len(), starts);
    g.reload_column();
    assert_eq!(g.data(DST), data);
    g.world.tick_jukeboxes();
    let j = g.world.jukebox(DST).unwrap();
    assert_eq!((j.record, j.playing, j.playlist), (Some(playing), Some(24), Some(2)));
    assert_eq!(g.world.jukebox_playing_next(DST), Some(3));
    g.ok("data remove block 5 80 8 RecordItem");
    assert_eq!(g.world.jukebox(DST).unwrap().record, None);
    assert!(!g.world.jukebox_playing(DST));
    assert_eq!(g.world.chest(DST + IVec3::Y).unwrap().slots[3], Some(next));
    assert!(g.world.drops.is_empty() && g.world.take_item_pops().is_empty());
    g.ok(r#"data merge block 5 80 8 {RecordItem:{id:"minecraft:music_disc_cat"},ticks_since_song_started:9223372036854775807L}"#);
    assert!(!g.world.jukebox_playing(DST));
    assert_eq!(g.world.eject_disc(DST), Some(Stack::new(jukebox::disc(1), 1)));
    assert_eq!(g.world.eject_disc(DST), None);
    assert_eq!(g.world.take_item_pops().len(), 1);
}

#[test]
fn a_working_furnace_replaces_an_identical_one_without_spilling_items_or_xp() {
    let mut g = Game::new("furnace");
    let cases = [
        (Block::FURNACE, Item::RAW_IRON, "minecraft:furnace", "minecraft:iron_ingot_from_smelting_raw_iron"),
        (
            Block::BLAST_FURNACE,
            Item::RAW_IRON,
            "minecraft:blast_furnace",
            "minecraft:iron_ingot_from_blasting_raw_iron",
        ),
        (Block::SMOKER, Item::RAW_BEEF, "minecraft:smoker", "minecraft:cooked_beef_from_smoking"),
    ];
    for (i, (block, input, ..)) in cases.iter().copied().enumerate() {
        let p = SRC + i as i32 * IVec3::X;
        g.world.set_block(p, block.with_facing(Facing::East));
        let f = g.world.furnace_mut(p).unwrap();
        f.input = Some(Stack::new(input, 5));
        f.fuel = Some(Stack::new(Item::COAL, 4));
    }
    g.world.tick_furnaces(11.0);
    let size = IVec3::new(3, 1, 1);
    let root = g.save(size);
    let blocks = root.list("blocks").unwrap();
    for (i, (_, _, id, recipe)) in cases.iter().copied().enumerate() {
        let nbt = blocks[i].as_compound().unwrap().compound("nbt").expect("saved furnace inventory");
        assert_eq!(nbt.string("id"), Some(id));
        assert_eq!(block_data(&g.world, SRC + i as i32 * IVec3::X).unwrap().string("id"), Some(id));
        assert!(!nbt.contains("x") && !nbt.contains("y") && !nbt.contains("z"));
        assert_eq!(nbt.list("Items").unwrap().len(), 3);
        assert_eq!(nbt.int("cooking_time_spent"), Some(20));
        assert_eq!(nbt.compound("RecipesUsed").unwrap().int(recipe), Some(if i == 0 { 1 } else { 2 }));
        let from = SRC + i as i32 * IVec3::X;
        let to = DST + i as i32 * IVec3::X;
        g.world.set_block(to, g.world.get_block(from).unwrap());
        let mut stale = g.world.furnace(from).unwrap().clone();
        stale.input = Some(Stack::new(Item::DIAMOND, 64));
        *g.world.furnace_mut(to).unwrap() = stale;
    }
    g.edit(Action::Load, size);
    g.ok("place template test:inventory 5 80 8");
    g.ok(r#"setblock 10 80 12 barrel{LootTable:"minecraft:chests/village/village_cartographer"}"#);
    g.ok(r#"setblock 10 80 13 jukebox{RecordItem:{id:"minecraft:music_disc_13"}}"#);
    g.ok("place template test:inventory 10 80 12 clockwise_90 none 1.0 0 strict");
    assert!(g.world.loot_sequences.sequences.is_empty() && g.world.take_item_pops().is_empty());
    assert!(!g.world.has_container_loot(IVec3::new(10, 80, 12)));
    assert!(g.world.drops.is_empty() && g.world.xp_drops.is_empty());
    for i in 0..3 {
        let from = SRC + i * IVec3::X;
        let to = DST + i * IVec3::X;
        assert_eq!(g.world.get_block(to), g.world.get_block(from));
        assert_eq!(g.world.furnace(to), g.world.furnace(from));
        let rotated = IVec3::new(10, 80, 12 + i);
        assert_eq!(
            g.world.get_block(rotated),
            Some(g.world.get_block(from).unwrap().base().with_facing(Facing::South))
        );
        assert_eq!(g.world.furnace(rotated), g.world.furnace(from));
    }
    g.world.tick_furnaces(4.0);
    assert_eq!(g.world.furnace(DST + IVec3::X).unwrap().output, Some(Stack::new(Item::IRON_INGOT, 3)));
    let mut back = Game::new("furnace-reload");
    back.world.load_furnaces(&g.world.furnaces_to_string());
    assert_eq!(back.world.furnace(DST), g.world.furnace(DST));
    g.world.set_block(DST, Block::AIR);
    assert_eq!(g.world.drops.len(), 3);
    assert!(!g.world.drops.iter().any(|(_, s)| s.item == Item::DIAMOND));
}

#[test]
fn placement_gives_each_pending_table_a_seed_without_changing_the_saved_template() {
    use voxelcraft::enchant::JavaRandom;
    let mut g = Game::new("placement-seeds");
    g.ok("setblock 5 80 4 chest{Items:[{Slot:0b,id:'minecraft:apple'}]}");
    g.ok("setblock 6 80 4 barrel{LootTable:'minecraft:chests/village/village_cartographer',LootTableSeed:42L}");
    g.ok("setblock 7 80 4 dispenser{LootTable:'minecraft:chests/village/village_cartographer',LootTableSeed:43L}");
    let size = IVec3::new(3, 1, 1);
    g.save(size);
    for seed in [2718, 101, 2718] {
        g.ok(&format!("place template test:inventory 5 80 8 none none 1 {seed}"));
        let mut rng = JavaRandom::new(seed);
        // A chest with filled slots uses the first draw too.
        rng.next_long();
        for x in [1, 2] {
            let pending = g.world.container_loot(DST + IVec3::X * x).unwrap();
            assert_eq!(pending.seed, rng.next_long());
            assert_eq!(g.world.container_loot(SRC + IVec3::X * x).unwrap().seed, 41 + i64::from(x));
        }
    }
    assert!(g.world.loot_sequences.sequences.is_empty() && g.world.drops.is_empty());
}

#[test]
fn chest_slots_remain_physical_and_loot_stays_pending_beside_machine_state() {
    let mut g = Game::new("chests");
    let cases = [
        ("chest", "minecraft:chest", 27),
        ("trapped_chest", "minecraft:trapped_chest", 27),
        ("copper_chest", "minecraft:chest", 27),
        ("yellow_shulker_box", "minecraft:shulker_box", 27),
        ("dispenser", "minecraft:dispenser", 9),
        ("dropper", "minecraft:dropper", 9),
        ("hopper", "minecraft:hopper", 5),
        ("crafter", "minecraft:crafter", 9),
    ];
    for (i, (block, id, capacity)) in cases.iter().copied().enumerate() {
        let x = SRC.x + i as i32;
        let last = capacity - 1;
        g.ok(&format!(r#"setblock {x} 80 4 {block}{{Items:[{{Slot:{last}b,id:"minecraft:emerald",count:7}},{{Slot:{capacity}b,id:"minecraft:diamond"}},{{Slot:-1b,id:"minecraft:coal"}}]}}"#));
        let data = g.data(IVec3::new(x, 80, 4));
        assert_eq!(data.string("id"), Some(id));
        let items = data.list("Items").unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].as_compound().unwrap().int("Slot"), Some(last));
    }
    g.ok("data merge block 11 80 4 {TransferCooldown:7}");
    g.ok("data merge block 12 80 4 {disabled_slots:[I;-1,1,2,8,9],crafting_ticks_remaining:4}");
    g.ok(r#"setblock 13 80 4 barrel{CustomName:"Vault",lock:{items:"minecraft:stick"},LootTable:"minecraft:chests/village/village_cartographer",LootTableSeed:42L,Items:[{Slot:1b,id:"minecraft:diamond"}]}"#);
    g.ok(r#"setblock 13 80 8 barrel{Items:[{Slot:2b,id:"minecraft:coal"}]}"#);
    let size = IVec3::new(9, 1, 1);
    let root = g.save(size);
    let pending = root
        .list("blocks")
        .unwrap()
        .iter()
        .filter_map(|t| t.as_compound()?.compound("nbt"))
        .find(|c| c.string("id") == Some("minecraft:barrel"))
        .unwrap();
    assert_eq!(pending.get("LootTableSeed"), Some(&Tag::Long(42)));
    assert!(!pending.contains("Items"));
    g.edit(Action::Load, size);
    for i in 0..cases.len() as i32 {
        assert_eq!(g.data(DST + i * IVec3::X), g.data(SRC + i * IVec3::X));
    }
    assert_eq!(g.data(IVec3::new(11, 80, 8)).int("TransferCooldown"), Some(7));
    let crafter = g.world.crafter(IVec3::new(12, 80, 8)).unwrap();
    assert_eq!((crafter.disabled, crafter.crafting_ticks), (0b110, 4));
    let barrel = IVec3::new(13, 80, 8);
    assert_eq!(g.world.custom_name(barrel), Some("Vault"));
    assert!(!g.world.may_unlock(barrel, None, false));
    assert_eq!(g.world.container_loot(barrel).unwrap().loot_table, "minecraft:chests/village/village_cartographer");
    assert!(g.world.chest(barrel).unwrap().slots.iter().all(Option::is_none));
    assert!(g.world.loot_sequences.sequences.is_empty() && g.world.drops.is_empty());
    g.world.read_chest(barrel);
    assert!(g.world.chest(barrel).unwrap().slots.iter().any(Option::is_some));
    assert!(!g.world.has_container_loot(barrel));
    g.world.tick_redstone();
    assert_eq!(g.data(IVec3::new(11, 80, 8)).int("TransferCooldown"), Some(6));
    assert_eq!(g.world.crafter(IVec3::new(12, 80, 8)).unwrap().crafting_ticks, 3);
    let at = DST + IVec3::X * 3;
    let block = g.world.get_block(at).unwrap();
    g.world.set_block(at, Block::AIR);
    g.world.creative_shulker_box_drop(at, block);
    assert_eq!(g.world.drops.len(), 1);
    assert_eq!(shulker_box::contents(&g.world.drops[0].1)[26], Some(Stack::new(Item::EMERALD, 7)));
}

// Each operation silently installs a temporary barrier at DST. A
// non-strict final write must still update the neighbours of the block
// that used to be there. Include the source cleared by a move.
fn replace_through_barrier(name: &str, prepare: impl Fn(&mut World), check: impl Fn(&mut World, bool, &str)) {
    for (cmd, strict) in [
        ("clone 5 80 4 5 80 4 5 80 8 strict", true),
        ("clone 5 80 8 5 80 8 5 80 12 strict move", true),
        ("place template test:inventory 5 80 8 none none 1.0 0 strict", true),
        ("clone 5 80 4 5 80 4 5 80 8", false),
        ("clone 5 80 8 5 80 8 5 80 12 move", false),
        ("place template test:inventory 5 80 8", false),
    ] {
        let mut g = Game::new(name);
        if cmd.starts_with("place") {
            g.ok("setblock 5 80 4 barrel{Items:[{Slot:0b,id:'minecraft:diamond'}]}");
            g.save(IVec3::ONE);
        } else {
            g.ok("setblock 5 80 4 stone");
        }
        prepare(&mut g.world);
        g.ok(cmd);
        check(&mut g.world, strict, cmd);
    }
}

#[test]
fn replacing_a_chest_half_through_a_barrier_updates_its_partner() {
    use voxelcraft::world::double_chest::{self, ChestState, ChestType, Kind};

    let other = DST + IVec3::X;
    let half = |ty| double_chest::block(ChestState { kind: Kind::Plain, facing: Facing::North, ty, wet: false });
    replace_through_barrier(
        "barrier-chests",
        |w| {
            w.set_block(DST, half(ChestType::Left));
            w.set_block(other, half(ChestType::Right));
            assert_eq!(w.chest_partner(DST), Some(other));
            w.chest_mut(other).unwrap().slots[0] = Some(Stack::new(Item::EMERALD, 4));
        },
        |w, strict, cmd| {
            let ty = if strict { ChestType::Right } else { ChestType::Single };
            assert_eq!(w.get_block(other), Some(half(ty)), "{cmd}");
            assert_eq!(w.chest(other).unwrap().slots[0], Some(Stack::new(Item::EMERALD, 4)), "{cmd}");
        },
    );
}

#[test]
fn replacing_stairs_through_a_barrier_updates_the_corner() {
    use voxelcraft::world::slab_stair_states as steps;

    let corner = DST + IVec3::Z;
    let shape = |w: &World| w.get_block(corner).and_then(steps::stairs).unwrap().shape;
    replace_through_barrier(
        "barrier-stairs",
        |w| {
            w.set_block(corner, steps::with_facing(Block::STONE_STAIRS, Facing::South).unwrap());
            w.set_block(DST, steps::with_facing(Block::STONE_STAIRS, Facing::East).unwrap());
            assert_eq!(shape(w), steps::StairShape::OuterLeft);
        },
        |w, strict, cmd| {
            let want = if strict { steps::StairShape::OuterLeft } else { steps::StairShape::Straight };
            assert_eq!(shape(w), want, "{cmd}");
        },
    );
}

#[test]
fn replacing_a_log_through_a_barrier_updates_adjacent_leaves() {
    use voxelcraft::world::growth_states::{Leaf, leaf};

    let at = DST + IVec3::X;
    replace_through_barrier(
        "barrier-log",
        |w| {
            w.set_block(DST, Block::LOG);
            w.set_block(at, Block::LEAVES);
            w.finish_leaves();
            assert_eq!(w.get_block(at).and_then(leaf), Some(Leaf::Natural));
        },
        |w, strict, cmd| {
            w.finish_leaves();
            let want = if strict { Leaf::Natural } else { Leaf::CutOff };
            assert_eq!(w.get_block(at).and_then(leaf), Some(want), "{cmd}");
        },
    );
}

#[test]
fn replacing_water_through_a_barrier_starts_the_coral_timer() {
    use voxelcraft::world::overworld_blocks::coral;

    let at = DST + IVec3::X;
    let live = coral(2, 0, false).with_water(false);
    replace_through_barrier(
        "barrier-coral",
        |w| {
            w.set_block(DST, Block::WATER);
            w.set_block(at - IVec3::Y, Block::STONE);
            w.set_block(at, live);
        },
        |w, strict, cmd| {
            for _ in 0..59 {
                w.tick_redstone();
            }
            assert_eq!(w.get_block(at), Some(live), "{cmd}");
            for _ in 59..100 {
                w.tick_redstone();
            }
            assert_eq!(w.get_block(at), Some(if strict { live } else { coral(2, 0, true) }), "{cmd}");
        },
    );
}

#[test]
fn a_double_chest_serializes_each_half_once_and_commands_cannot_cross_the_seam() {
    use voxelcraft::world::double_chest::{self, ChestState, ChestType, Kind};

    let mut g = Game::new("double");
    for (p, ty, item) in [(SRC, ChestType::Left, Item::DIAMOND), (SRC + IVec3::X, ChestType::Right, Item::EMERALD)] {
        let block = double_chest::block(ChestState { kind: Kind::Plain, facing: Facing::North, ty, wet: false });
        assert!(g.world.place_by_command(p, block, true));
        g.world.chest_mut(p).unwrap().slots[26] = Some(Stack::new(item, 7));
    }
    assert_eq!(g.world.chest_partner(SRC), Some(SRC + IVec3::X));
    let size = IVec3::new(2, 1, 1);
    g.save(size);
    g.edit(Action::Load, size);
    assert_eq!(g.world.chest_partner(DST), Some(DST + IVec3::X));
    for i in 0..2 {
        let from = SRC + i * IVec3::X;
        let to = DST + i * IVec3::X;
        assert_eq!(g.data(from).list("Items").unwrap().len(), 1);
        assert_eq!(g.world.chest(to), g.world.chest(from));
    }
    g.ok(r#"data modify block 5 80 8 Items set value [{Slot:0b,id:"minecraft:iron_ingot"},{Slot:27,id:"minecraft:coal"},{Slot:256,id:"minecraft:diamond"},{Slot:3b,id:"minecraft:air",count:0}]"#);
    let left = g.world.chest(DST).unwrap();
    assert_eq!(left.slots[0], Some(Stack::new(Item::IRON_INGOT, 1)));
    assert!(left.slots[1..].iter().all(Option::is_none));
    assert_eq!(g.world.chest(DST + IVec3::X), g.world.chest(SRC + IVec3::X));
    assert!(g.world.drops.is_empty());

    g.ok("setblock 5 80 8 ender_chest");
    let mut player = voxelcraft::world::chest::Chest::default();
    player.slots[26] = Some(Stack::new(Item::COAL, 32));
    g.world.lend_chest(DST, player);
    g.edit(Action::Load, size);
    let partner = DST + IVec3::X;
    assert_eq!(g.world.chest_partner(partner), Some(DST));
    assert_eq!(g.world.with_chest_slots(DST, |s| s.len()), Some(27));
    assert_eq!(g.world.read_chest_slot(DST, 26), player.slots[26]);
    let diamond = Some(Stack::new(Item::DIAMOND, 7));
    assert_eq!(g.world.container_stack(DST, 53), diamond);
    assert_eq!(g.world.chest_slot(partner, 53), diamond);
    assert_eq!(g.world.with_chest_slots(partner, |s| (s.len(), s[53].take())), Some((54, diamond)));
    assert_eq!(g.world.take_lent_chest(DST), Some(player));
    assert!(g.world.chest(DST).unwrap().slots.iter().all(Option::is_none));
    assert_eq!(g.world.chest(partner), g.world.chest(SRC + IVec3::X));
}

#[test]
fn data_edits_and_clone_move_copy_only_the_source_and_reject_bad_locks_before_destroy() {
    let mut g = Game::new("commands");
    let cmd = r#"setblock 5 80 4 smoker{CustomName:"Grill",lock:{items:"minecraft:stick"},Items:[{id:"minecraft:beef",count:4,components:{"minecraft:custom_name":"Dinner"}},{Slot:2b,id:"minecraft:cooked_beef",count:2}],cooking_time_spent:15,cooking_total_time:100,lit_time_remaining:50,lit_total_time:100,speed_multiplier:2f,RecipesUsed:{"minecraft:cooked_beef_from_smoking":2}}"#;
    g.ok(cmd);
    assert_eq!(g.server().run(0, OP, cmd).errors, ["Could not set the block"]);
    g.ok("data modify block 5 80 4 Items[0].count set value 3");
    g.ok("execute store result block 5 80 4 cooking_time_spent int 2 run data get block 5 80 4 Items[0].count");
    g.ok("execute if data block 5 80 4 Items[{Slot:2b}]");
    let f = g.world.furnace(SRC).unwrap();
    assert_eq!(f.input.unwrap().name.as_str(), Some("Dinner"));
    assert_eq!((f.input.unwrap().count, f.speed, f.cook), (3, 2.0, 6));
    assert_eq!(f.stored_xp(), 0.7);
    let before = g.data(SRC);
    for bad in [
        "setblock 5 80 4 blast_furnace{lock:{invalid:1}} destroy",
        "setblock 5 80 4 brewing_stand{lock:{invalid:1}} destroy",
        "data merge block 5 80 4 {lock:{invalid:1}}",
    ] {
        let reply = g.server().run(0, OP, bad);
        assert!(reply.errors.first().is_some_and(|e| e.contains("Invalid container lock")), "{bad} returned {reply:?}");
        assert_eq!(g.data(SRC), before);
    }
    g.ok(r#"setblock 6 80 4 oak_shelf{Items:[{Slot:2b,id:"minecraft:stick",count:8}]}"#);
    g.ok(r#"setblock 7 80 4 decorated_pot{item:{id:"minecraft:gold_ingot"},sherds:{left:"minecraft:angler_pottery_sherd"}}"#);
    g.ok(r#"setblock 8 80 4 jukebox{RecordItem:{id:"minecraft:music_disc_otherside"},ticks_since_song_started:23L}"#);
    g.ok(r#"setblock 9 80 4 brewing_stand{Fuel:12,Items:[{Slot:4b,id:"minecraft:blaze_powder"}]}"#);
    g.ok("clone 5 80 4 9 80 4 5 80 8");
    let compare = "execute if blocks 5 80 4 9 80 4 5 80 8 all";
    g.ok(compare);
    g.ok("data remove block 5 80 8 Items");
    assert_eq!(g.server().run(0, OP, compare).errors, ["Test failed"]);
    assert_eq!(g.data(SRC), before);
    g.ok("clone 5 80 4 9 80 4 5 80 8 replace move");
    for i in 0..5 {
        assert_eq!(g.world.get_block(SRC + i * IVec3::X), Some(Block::AIR));
    }
    assert_eq!(g.data(DST), before);
    assert!(g.world.drops.is_empty() && g.world.xp_drops.is_empty() && g.world.take_item_pops().is_empty());
    g.ok("setblock 7 80 4 decorated_pot");
    assert_eq!(g.world.pot_decorations(SRC + 2 * IVec3::X), Some(PotDecorations::all_brick()));
    assert_eq!(g.world.decorated_pot_item(SRC + 2 * IVec3::X), None);
    assert_eq!(g.world.decorated_pot_item(DST + 2 * IVec3::X), Some(Stack::new(Item::GOLD_INGOT, 1)));
    g.ok("setblock 5 80 8 smoker{}");
    let f = g.world.furnace(DST).unwrap();
    assert!(f.input.is_none() && f.output.is_none() && f.fuel.is_none());
    assert_eq!((f.cook, f.lit, f.stored_xp()), (0, 0, 0.0));
    assert_eq!(g.world.custom_name(DST), None);
    assert!(g.world.may_unlock(DST, None, false));
}

#[test]
fn ender_storage_belongs_to_the_player_even_while_a_menu_is_open() {
    let mut g = Game::new("ender");
    let block = utilities::ender_chest(Facing::North, false);
    g.world.set_block(SRC, block);
    let mut player = voxelcraft::world::chest::Chest::default();
    player.slots[0] = Some(Stack::new(Item::DIAMOND, 40));
    g.world.lend_chest(SRC, player);
    assert!(block_data(&g.world, SRC).is_none());
    let root = g.save(IVec3::ONE);
    assert!(!root.list("blocks").unwrap()[0].as_compound().unwrap().contains("nbt"));
    g.edit(Action::Load, IVec3::ONE);
    g.ok("clone 5 80 4 5 80 4 5 80 8");
    assert_eq!(g.world.chest(DST), None);
    assert_eq!(g.world.take_lent_chest(SRC), Some(player));

    // A command can replace the block between opening and closing the
    // player's menu. Save, copy and move only the placed barrel's slots.
    g.world.lend_chest(DST, player);
    g.ok(r#"setblock 5 80 4 barrel{Items:[{Slot:0b,id:"minecraft:emerald",count:7}]}"#);
    g.save(IVec3::ONE);
    g.edit(Action::Load, IVec3::ONE);
    assert_eq!(g.world.chest(DST), Some(&player));
    assert_eq!(g.data(DST), g.data(SRC));
    let mut barrel = *g.world.chest(SRC).unwrap();
    player.slots[26] = Some(Stack::new(Item::STICK, 3));
    assert!(g.world.set_chest_slot(DST, 26, player.slots[26]));
    g.ok("item replace block 5 80 8 container.1 from block 5 80 8 container.0");
    barrel.slots[1] = barrel.slots[0];
    g.ok("setblock 10 80 8 stone");
    g.ok("loot insert 5 80 8 mine 10 80 8 wooden_pickaxe");
    barrel.slots[2] = Some(Stack::new(Block::COBBLESTONE, 1));
    assert_eq!(g.world.container_stack(DST, 2), barrel.slots[2]);
    assert_eq!(g.world.chest(DST), Some(&player));
    assert_eq!(g.world.read_chest_slot(DST, 0), player.slots[0]);
    assert_eq!(g.world.read_chest_slot(DST, 26), player.slots[26]);
    let mut back = Game::new("ender-reload");
    back.world.set_block(DST, Block::BARREL);
    back.world.load_chests(&g.world.chests_to_string());
    assert_eq!(back.world.chest(DST), Some(&barrel));
    g.ok("clone 5 80 8 5 80 8 6 80 8 replace move");
    assert_eq!(g.world.chest(DST + IVec3::X), Some(&barrel));
    assert_eq!(g.world.take_lent_chest(DST), Some(player));
    assert_eq!(g.world.chest(DST), None);
    assert!(g.world.drops.is_empty());

    // A newly installed playlist reads the physical chest even while
    // the player's menu has a different disc in the very same slot.
    g.world.set_block(DST, block);
    player.slots[0] = Some(Stack::new(jukebox::DISC_5, 1));
    g.world.lend_chest(DST, player);
    g.world.set_block(DST - IVec3::Y, jukebox::JUKEBOX);
    g.ok(r#"setblock 5 80 8 chest{Items:[{Slot:0b,id:"minecraft:music_disc_cat"}]}"#);
    g.world.tick_jukeboxes();
    assert_eq!(g.world.jukebox(DST - IVec3::Y).unwrap().record, Some(Stack::new(jukebox::disc(1), 1)));
    assert_eq!(g.world.take_lent_chest(DST), Some(player));
    assert!(g.world.chest(DST).unwrap().slots.iter().all(Option::is_none));
}

#[test]
fn automation_uses_only_the_machine_placed_behind_an_open_ender_menu() {
    use voxelcraft::world::redstone_blocks::REDSTONE_BLOCK;

    let mut g = Game::new("ender-machines");
    let mut player = voxelcraft::world::chest::Chest::default();
    player.slots[0] = Some(Stack::new(Item::DIAMOND, 40));
    player.slots[26] = Some(Stack::new(Item::COAL, 3));
    let ender = utilities::ender_chest(Facing::West, false);
    g.world.set_block(SRC, ender);
    g.world.lend_chest(SRC, player);
    g.ok(r#"setblock 5 80 4 crafter{Items:[{Slot:0b,id:"minecraft:oak_planks",count:2},{Slot:3b,id:"minecraft:oak_planks"}]}"#);
    assert_eq!(g.world.container_signal(SRC), Some(2));
    g.world.set_block(SRC + IVec3::Y, REDSTONE_BLOCK);
    for _ in 0..4 {
        g.world.tick_redstone();
    }
    assert_eq!(g.world.container_stack(SRC, 0).unwrap().count, 1);
    assert_eq!(g.world.container_stack(SRC, 3), None);
    assert_eq!(g.world.container_signal(SRC), Some(1));
    assert_eq!(g.world.take_lent_chest(SRC), Some(player));

    g.world.set_block(DST, ender);
    g.world.lend_chest(DST, player);
    g.ok(r#"setblock 5 80 8 dropper[facing=east]{Items:[{Slot:1b,id:"minecraft:stick",count:2}]}"#);
    g.world.set_block(DST + IVec3::X, Block::BARREL);
    g.world.set_block(DST + IVec3::Y, REDSTONE_BLOCK);
    for _ in 0..4 {
        g.world.tick_redstone();
    }
    assert_eq!(g.world.container_stack(DST, 1), Some(Stack::new(Item::STICK, 1)));
    assert_eq!(g.world.container_stack(DST + IVec3::X, 0), Some(Stack::new(Item::STICK, 1)));
    assert_eq!(g.world.take_lent_chest(DST), Some(player));
}

#[test]
fn copying_a_triggered_crafter_does_not_schedule_a_craft() {
    use voxelcraft::world::{crafter, redstone_blocks::REDSTONE_BLOCK};

    let mut g = Game::new("copy-triggered");
    // Keep the anchor two cells above the machine so a rotation leaves it
    // in the same column and an ordinary placement sends no signal to it.
    g.ok("setblock 5 82 4 jigsaw[orientation=down_north]{name:'test:anchor',final_state:'minecraft:stone'}");
    g.ok(r#"setblock 5 80 4 crafter[triggered=true]{Items:[{Slot:0b,id:"minecraft:iron_ingot",count:2}],disabled_slots:[I;3]} strict"#);
    let size = IVec3::new(1, 3, 1);
    common::pack(
        &g.root,
        "machines",
        &[(
            "data/test/worldgen/template_pool/machines.json",
            r#"{"fallback":"minecraft:empty","elements":[{"weight":1,"element":{
                "element_type":"minecraft:single_pool_element","location":"test:inventory",
                "projection":"rigid","processors":"minecraft:empty"}}]}"#,
        )],
    );
    g.save(size);
    g.edit_with_strict(Action::Load, size, true);
    g.ok("place template test:inventory 9 80 8");
    g.ok("place template test:inventory 13 80 8 none none 1.0 0 strict");
    g.ok("place jigsaw test:machines test:anchor 1 17 83 8");
    g.ok("clone 5 80 4 5 80 4 21 80 8");
    g.ok("clone 5 80 4 5 80 4 25 80 8 strict");
    let machines = [SRC, DST, DST.with_x(9), DST.with_x(13), DST.with_x(17), DST.with_x(21), DST.with_x(25)];
    for p in machines {
        assert!(g.world.get_block(p).and_then(crafter::decode).unwrap().triggered, "{p}");
        assert!(g.world.crafter_result(p).is_some(), "{p}");
    }
    for _ in 0..=crafter::CRAFTING_TICK_DELAY {
        g.world.tick_redstone();
    }
    let events = g.world.take_crafter_events();
    assert!(events.is_empty(), "{events:?}");
    for p in machines {
        assert_eq!(g.world.chest_slot(p, 0), Some(Stack::new(Item::IRON_INGOT, 2)), "{p}");
        assert!(g.world.crafter_slot_disabled(p, 3));
    }

    // An actual neighbour change clears the latch. The next rising edge
    // still crafts once, four ticks later.
    g.world.set_block(DST - IVec3::Y, Block::STONE);
    assert!(!g.world.get_block(DST).and_then(crafter::decode).unwrap().triggered);
    g.world.set_block(DST - IVec3::Y, REDSTONE_BLOCK);
    for _ in 1..crafter::CRAFTING_TICK_DELAY {
        g.world.tick_redstone();
    }
    assert_eq!(g.world.chest_slot(DST, 0), Some(Stack::new(Item::IRON_INGOT, 2)));
    g.world.tick_redstone();
    assert_eq!(g.world.chest_slot(DST, 0), Some(Stack::new(Item::IRON_INGOT, 1)));
    assert_eq!(g.world.take_crafter_events(), [crafter::Event { pos: DST, cue: crafter::Cue::Craft }]);
}

#[test]
fn only_clone_copies_a_real_craft_tick_with_its_remaining_delay() {
    use voxelcraft::world::{crafter, redstone_blocks::REDSTONE_BLOCK};

    let mut g = Game::new("clone-craft-tick");
    g.ok("setblock 5 80 4 crafter{Items:[{Slot:0b,id:'minecraft:iron_ingot',count:2}]} strict");
    g.world.set_block(SRC - IVec3::Y, REDSTONE_BLOCK);
    g.world.tick_redstone();
    g.world.tick_redstone();
    assert!(g.world.get_block(SRC).and_then(crafter::decode).unwrap().triggered);

    g.save(IVec3::ONE);
    g.edit_with_strict(Action::Load, IVec3::ONE, true);
    assert_eq!(g.world.get_block(SRC), g.world.get_block(DST));
    assert!(g.world.same_contents(SRC, DST));
    g.ok("clone 5 80 4 5 80 4 9 80 8");
    g.ok("clone 5 80 4 5 80 4 13 80 8 strict");
    // The falling edge clears TRIGGERED, but the craft is still due.
    g.world.set_block(SRC - IVec3::Y, Block::AIR);
    assert!(!g.world.get_block(SRC).and_then(crafter::decode).unwrap().triggered);
    g.ok("clone 5 80 4 5 80 4 17 80 8 replace move");
    assert_eq!(g.world.get_block(SRC), Some(Block::AIR));
    g.world.tick_redstone();
    assert!(g.world.take_crafter_events().is_empty());
    g.world.tick_redstone();
    let events = g.world.take_crafter_events();
    assert_eq!(events.len(), 3);
    for p in [DST.with_x(9), DST.with_x(13), DST.with_x(17)] {
        assert!(events.contains(&crafter::Event { pos: p, cue: crafter::Cue::Craft }));
        assert_eq!(g.world.chest_slot(p, 0), Some(Stack::new(Item::IRON_INGOT, 1)));
    }
    for _ in 0..crafter::CRAFTING_TICK_DELAY {
        g.world.tick_redstone();
    }
    assert!(g.world.take_crafter_events().is_empty());
    assert_eq!(g.world.chest_slot(DST, 0), Some(Stack::new(Item::IRON_INGOT, 2)));
}

#[test]
fn a_replacement_crafter_keeps_the_destination_deadline() {
    use voxelcraft::world::{crafter, redstone_blocks::REDSTONE_BLOCK};

    let mut g = Game::new("craft-deadline");
    // The four destination timers are due in one tick. The source will
    // have three ticks left. A template contains no scheduled ticks.
    let targets = [DST, DST.with_x(9), DST.with_x(11), DST.with_x(13)];
    for p in targets {
        g.world.set_block(p, crafter::CRAFTER);
        g.world.set_block(p - IVec3::Y, REDSTONE_BLOCK);
    }
    g.world.tick_redstone();
    g.world.tick_redstone();
    g.ok("setblock 5 80 4 crafter{Items:[{Slot:0b,id:'minecraft:iron_ingot',count:2}]} strict");
    g.world.set_block(SRC - IVec3::Y, REDSTONE_BLOCK);
    g.world.tick_redstone();
    g.save(IVec3::ONE);
    g.edit_with_strict(Action::Load, IVec3::ONE, true);
    g.ok("place template test:inventory 9 80 8");
    g.ok("clone 5 80 4 5 80 4 11 80 8 strict");
    g.ok("clone 5 80 4 5 80 4 13 80 8");
    g.world.tick_redstone();
    let events = g.world.take_crafter_events();
    for p in targets {
        assert!(events.contains(&crafter::Event { pos: p, cue: crafter::Cue::Craft }), "{p}: {events:?}");
        assert_eq!(g.world.chest_slot(p, 0), Some(Stack::new(Item::IRON_INGOT, 1)));
    }
    assert_eq!(events.len(), targets.len());
    g.world.tick_redstone();
    g.world.tick_redstone();
    assert_eq!(g.world.take_crafter_events(), [crafter::Event { pos: SRC, cue: crafter::Cue::Craft }]);
}

#[test]
fn replacing_a_support_with_a_block_entity_never_exposes_temporary_air() {
    let mut g = Game::new("support-under-fire");
    g.ok("setblock 5 80 4 furnace{Items:[{Slot:0b,id:'minecraft:raw_iron'}]}");
    g.save(IVec3::ONE);
    for strict in [true, false] {
        g.world.set_block(DST, Block::STONE);
        g.world.set_block(DST + IVec3::Y, Block::FIRE);
        g.edit_with_strict(Action::Load, IVec3::ONE, strict);
        assert_eq!(g.world.get_block(DST + IVec3::Y), Some(Block::FIRE));
        assert_eq!(g.world.container_stack(DST, 0), Some(Stack::new(Item::RAW_IRON, 1)));
    }
    // Explicit known-shape edits leave the neighbour alone, even when
    // the support really goes. An ordinary edit updates it again.
    g.ok("setblock 5 80 8 air strict");
    assert_eq!(g.world.get_block(DST + IVec3::Y), Some(Block::FIRE));
    g.ok("setblock 5 80 8 stone strict");
    g.ok("setblock 5 80 8 air");
    assert_eq!(g.world.get_block(DST + IVec3::Y), Some(Block::AIR));
}

#[test]
fn a_template_replaces_a_shelf_pair_without_replaying_the_old_woods_removal() {
    use voxelcraft::world::wood::shelves::{Chain, shelf};
    let mut g = Game::new("shelf-overwrite");
    g.ok("fill 5 80 4 6 80 4 spruce_shelf[facing=south]");
    g.ok("fill 5 79 4 6 79 4 redstone_block");
    g.save(IVec3::new(2, 1, 1));
    let chain = |g: &Game| [DST, DST + IVec3::X].map(|p| g.world.get_block(p).and_then(shelf).unwrap().chain);

    g.ok("fill 5 79 8 6 79 8 redstone_block");
    g.ok("setblock 6 80 8 oak_shelf[facing=south,powered=true] strict");
    g.ok("setblock 5 80 8 oak_shelf[facing=south] strict");
    // SetBlockCommand runs affectNeighborsAfterRemoval after onPlace.
    g.ok("setblock 5 80 8 spruce_shelf[facing=south,powered=true]");
    assert_eq!(chain(&g), [Chain::Left, Chain::Unconnected]);
    g.ok("setblock 5 80 8 oak_shelf[facing=south] strict");
    g.edit(Action::Load, IVec3::new(2, 1, 1));
    assert_eq!(chain(&g), [Chain::Left, Chain::Right]);

    // With the same wood, only onPlace runs, using the new facing.
    g.ok("setblock 5 80 8 spruce_shelf[facing=east,powered=true]");
    assert_eq!(chain(&g), [Chain::Unconnected, Chain::Right]);
}

#[test]
fn strict_shelf_copies_keep_the_chain_and_wait_for_a_neighbour_change() {
    use voxelcraft::world::vibration::GameEvent;
    use voxelcraft::world::wood::shelves::{Chain, shelf};

    let mut g = Game::new("copy-shelves");
    g.ok("setblock 5 80 4 oak_shelf[facing=south]{Items:[{Slot:2b,id:'minecraft:diamond'}]}");
    g.ok("setblock 6 80 4 spruce_shelf[facing=south]");
    g.ok("fill 5 79 4 6 79 4 redstone_block");
    assert_eq!(g.world.shelf_chain(SRC), [SRC, SRC + IVec3::X]);
    g.save(IVec3::new(2, 1, 1));
    g.world.set_entity_listeners(true);
    g.world.event_sounds.clear();
    g.world.trace_redstone(true);
    g.ok("place template test:inventory 5 80 8 none none 1.0 0 strict");
    assert_eq!(g.world.shelf_chain(DST), [DST, DST + IVec3::X]);
    assert_eq!(g.world.container_stack(DST, 2), Some(Stack::new(Item::DIAMOND, 1)));
    assert!(g.world.take_redstone_trace().is_empty());
    assert!(g.world.event_sounds.is_empty() && g.world.take_entity_game_events().is_empty());

    // Removing one end strictly leaves its neighbour as saved, even if
    // the saved power is absent at the destination.
    g.ok("setblock 6 80 8 air strict");
    assert_eq!(g.world.get_block(DST).and_then(shelf).unwrap().chain, Chain::Left);
    assert!(g.world.take_redstone_trace().is_empty());
    g.reload_column();
    assert_eq!(g.world.get_block(DST), g.world.get_block(SRC));
    assert_eq!(g.world.container_stack(DST, 2), Some(Stack::new(Item::DIAMOND, 1)));
    g.world.set_block(DST - IVec3::Y, Block::STONE);
    let state = g.world.get_block(DST).and_then(shelf).unwrap();
    assert_eq!((state.powered, state.chain), (false, Chain::Unconnected));
    assert_eq!(g.world.event_sounds, [(DST, "block.shelf.deactivate")]);
    assert!(g.world.take_entity_game_events().iter().any(|e| e.event == GameEvent::BlockDeactivate));
}

#[test]
fn copying_an_already_waterlogged_lit_campfire_is_not_a_liquid_placement() {
    let mut g = Game::new("copy-wet-campfires");
    g.world.set_block(SRC, utilities::CAMPFIRE);
    // A template that already holds a source keeps its saved state even
    // when the destination also held water.
    g.world.set_block(DST, Block::WATER);
    g.world.trace_redstone(true);
    g.world.set_entity_listeners(true);
    g.ok("setblock 5 80 4 campfire[lit=true,waterlogged=true]{Items:[{Slot:0b,id:'minecraft:potato'}]} strict");
    g.ok("setblock 6 80 4 soul_campfire[lit=true,waterlogged=true] strict");
    assert!(g.world.take_redstone_trace().is_empty());
    let size = IVec3::new(2, 1, 1);
    g.save(size);
    g.world.take_redstone_trace();
    g.ok("place template test:inventory 5 80 8 none none 1.0 0 strict");
    g.ok("clone 5 80 4 6 80 4 5 80 12 strict");
    assert!(g.world.take_redstone_trace().is_empty());
    assert!(g.world.event_sounds.is_empty() && g.world.take_entity_game_events().is_empty());
    for p in [SRC, DST, DST + IVec3::Z * 4] {
        assert_eq!(g.world.get_block(p), Some(utilities::CAMPFIRE.with_water(true)));
        assert_eq!(g.world.get_block(p + IVec3::X), Some(utilities::SOUL_CAMPFIRE.with_water(true)));
    }
    g.world.tick_utilities();
    assert_eq!(g.world.campfire_slots(DST).unwrap().progress[0], 1);
    g.world.set_block(DST - IVec3::Y, Block::HAY_BALE);
    let state = g.world.get_block(DST).and_then(utilities::campfire_of).unwrap();
    assert!(state.signal && state.lit && state.wet);
}

#[test]
fn loading_a_dry_lit_campfire_into_a_source_keeps_the_water_and_puts_out_the_fire() {
    let mut g = Game::new("campfire-in-water");
    g.ok("setblock 5 80 4 campfire{Items:[{Slot:0b,id:'minecraft:potato'}],CookingTimes:[I;7,0,0,0]}");
    g.save(IVec3::ONE);
    g.world.set_block(DST, Block::WATER);
    g.edit_with_strict(Action::Load, IVec3::ONE, true);
    let c = g.world.get_block(DST).and_then(utilities::campfire_of).unwrap();
    assert!(c.wet && !c.lit);
    let slots = g.world.campfire_slots(DST).unwrap();
    assert_eq!(slots.items[0], Some(Stack::new(Item::POTATO, 1)));
    assert_eq!(slots.progress[0], 7);
}

#[test]
fn shelves_campfires_and_pots_keep_sparse_slots_timers_sides_and_portable_items() {
    let mut g = Game::new("display");
    g.ok(r#"setblock 5 80 4 oak_shelf{Items:[{Slot:2b,id:"minecraft:blue_shulker_box",components:{"minecraft:container":[{slot:2,item:{id:"minecraft:beef",count:9}},{slot:24,item:{id:"minecraft:diamond",count:13,components:{"minecraft:custom_name":"Treasure"}}}]}}]}"#);
    g.ok(r#"setblock 6 80 4 chiseled_bookshelf[facing=east]{Items:[{Slot:5b,id:"minecraft:writable_book",components:{"minecraft:writable_book_content":{pages:[{raw:"chapter one"}]}}}],last_interacted_slot:3}"#);
    g.ok(r#"setblock 7 80 4 decorated_pot{item:{id:"minecraft:emerald",count:12},sherds:{front:{id:"minecraft:angler_pottery_sherd"},left:{id:"minecraft:brick"}}}"#);
    g.ok(r#"setblock 8 80 4 campfire{Items:[{Slot:2b,id:"minecraft:beef"}],CookingTimes:[I;0,0,598,0],CookingTotalTimes:[I;600,600,600,600]}"#);
    g.ok(r#"setblock 9 80 4 soul_campfire{Items:[{Slot:1b,id:"minecraft:potato"}],CookingTimes:[I;0,4],CookingTotalTimes:[I;600,92]}"#);
    let size = IVec3::new(5, 1, 1);
    let expected: Vec<_> = (0..size.x).map(|x| g.data(SRC + IVec3::X * x)).collect();
    g.save(size);
    g.edit(Action::Load, size);
    g.ok("execute if blocks 5 80 4 9 80 4 5 80 8 all");
    g.reload_column();
    for (i, data) in expected.iter().enumerate() {
        assert_eq!(&g.data(DST + i as i32 * IVec3::X), data);
    }
    let shelf = g.world.wood_entities().shelf(DST).unwrap();
    assert_eq!(shelf[..2], [None; 2]);
    let inner = shulker_box::contents(&shelf[2].unwrap());
    assert_eq!(inner[2], Some(Stack::new(Item::RAW_BEEF, 9)));
    let packed = inner[24].unwrap();
    assert_eq!((packed.item, packed.count, packed.name.as_str()), (Item::DIAMOND, 13, Some("Treasure")));
    let books = g.world.wood_entities().bookshelf(DST + IVec3::X).unwrap();
    assert_eq!(books.last_slot, Some(3));
    assert_eq!(books.books[5].unwrap().item, Item::WRITABLE_BOOK);
    assert!(
        matches!(books.books[5].unwrap().payload(), Some(Payload::WritableBook(pages)) if pages == &["chapter one"])
    );
    let pot = DST + 2 * IVec3::X;
    assert_eq!(g.world.decorated_pot_item(pot), Some(Stack::new(Item::EMERALD, 12)));
    let sides = g.world.pot_decorations(pot).unwrap();
    assert_eq!(sides.sides[PotDecorations::LEFT], Some(Stack::new(Item::BRICK, 1)));
    assert!(sides.sides[PotDecorations::FRONT].is_some());
    assert_eq!(PotDecorations::of(&g.world.pot_item_at(pot).unwrap()), sides);
    assert!(g.world.drops.is_empty());
    for _ in 0..2 {
        g.world.tick_utilities();
    }
    assert!(g.world.drops.contains(&(DST + 3 * IVec3::X, Stack::new(Item::STEAK, 1))));
    assert_eq!(g.world.campfire_slots(DST + 4 * IVec3::X).unwrap().progress[1], 6);
}

#[test]
fn empty_templates_replace_matching_inventories_and_never_scatter_the_old_contents() {
    let mut g = Game::new("empty");
    let item = r#"{Items:[{Slot:0b,id:"minecraft:diamond",count:5}]}"#;
    for (block, contents) in [
        ("furnace", item),
        ("blast_furnace", item),
        ("smoker", item),
        ("brewing_stand", r#"{Items:[{Slot:4b,id:"minecraft:blaze_powder"}],Fuel:11}"#),
        ("jukebox", r#"{RecordItem:{id:"minecraft:music_disc_13"},ticks_since_song_started:13L}"#),
        ("oak_shelf", item),
        ("chiseled_bookshelf", r#"{Items:[{Slot:0b,id:"minecraft:book"}],last_interacted_slot:5}"#),
        ("campfire", r#"{Items:[{Slot:0b,id:"minecraft:beef"}]}"#),
        ("soul_campfire", r#"{Items:[{Slot:0b,id:"minecraft:beef"}]}"#),
        ("decorated_pot", r#"{item:{id:"minecraft:gold_ingot"},sherds:{left:{id:"minecraft:brick"}}}"#),
        ("chest", item),
        ("trapped_chest", item),
        ("waxed_oxidized_copper_chest", item),
        ("blue_shulker_box", item),
        ("barrel", item),
        ("dropper", item),
        ("dispenser", item),
        ("hopper", r#"{Items:[{Slot:4b,id:"minecraft:diamond"}],TransferCooldown:5}"#),
        ("crafter", r#"{Items:[{Slot:8b,id:"minecraft:diamond"}],disabled_slots:[I;2,3]}"#),
    ] {
        g.ok(&format!("setblock 5 80 4 {block}"));
        g.ok(&format!("setblock 5 80 8 {block}{contents}"));
        let empty = g.data(SRC);
        assert_ne!(g.data(DST), empty, "{block}");
        g.save(IVec3::ONE);
        g.edit(Action::Load, IVec3::ONE);
        assert_eq!(g.data(DST), empty, "{block}");
        assert!(g.world.drops.is_empty() && g.world.xp_drops.is_empty(), "{block}");
        assert!(g.world.take_item_pops().is_empty(), "{block}");
    }
}

#[test]
fn cooking_tallies_round_trip_by_recipe_even_for_shared_results() {
    use voxelcraft::crafting::book::{self, Kind};
    use voxelcraft::world::furnace::{RecipeUse, recipe_key, smelt_xp};

    let _guard = common::lock();
    let mut g = Game::new("recipes");
    for (block, kind) in
        [(Block::FURNACE, Kind::Smelting), (Block::BLAST_FURNACE, Kind::Blasting), (Block::SMOKER, Kind::Smoking)]
    {
        g.world.set_block(SRC, block);
        let f = g.world.furnace_mut(SRC).unwrap();
        let mut expected = Compound::new();
        for r in book::recipes().iter().filter(|r| r.kind == kind) {
            let result = r.result.item;
            let key = recipe_key(r.ingredients[0][0], result);
            f.recipes_used.push(RecipeUse::builtin(key, smelt_xp(result), 3));
            expected.put(r.id.full_name(), Tag::Int(3));
        }
        assert!(!expected.is_empty());
        assert_eq!(g.data(SRC).compound("RecipesUsed"), Some(&expected));
        g.save(IVec3::ONE);
        g.edit(Action::Load, IVec3::ONE);
        assert_eq!(g.world.furnace(DST), g.world.furnace(SRC));
    }

    // Two different recipes for glass have the same built-in key. Each
    // pack id must keep its own count and give its own reward exactly once.
    common::pack(
        &g.root,
        "glass",
        &[
            (
                "data/test/recipe/cheap.json",
                r#"{"type":"smelting","ingredient":"minecraft:dirt","cookingtime":10,"experience":1.0,"result":"minecraft:glass"}"#,
            ),
            (
                "data/test/recipe/dear.json",
                r#"{"type":"smelting","ingredient":"minecraft:gravel","cookingtime":10,"experience":5.0,"result":"minecraft:glass"}"#,
            ),
        ],
    );
    g.packs = common::install(&g.root);
    g.world.set_block(SRC, Block::FURNACE);
    let f = g.world.furnace_mut(SRC).unwrap();
    f.fuel = Some(Stack::new(Item::COAL, 1));
    for input in [Block::DIRT, Block::GRAVEL, Block::GRAVEL] {
        f.set_input(Some(Stack::new(input, 1)));
        for _ in 0..10 {
            f.step();
        }
    }
    let data = g.data(SRC);
    let tally = data.compound("RecipesUsed").unwrap();
    assert_eq!((tally.int("test:cheap"), tally.int("test:dear")), (Some(1), Some(2)));
    g.save(IVec3::ONE);
    g.edit(Action::Load, IVec3::ONE);
    assert_eq!(g.world.furnace(DST), g.world.furnace(SRC));
    let f = g.world.furnace_mut(DST).unwrap();
    assert_eq!(f.take_xp_awards(|| 0.0), [1, 10]);
    assert!(f.take_xp_awards(|| 0.0).is_empty());
}
