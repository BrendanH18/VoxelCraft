//! v1.15 structure blocks against the Java 26.4.1 behavior recorded in
//! docs/verification/2026-12-24-v1.15-structure-blocks.md.

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use glam::{DVec3, IVec2, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::block_nbt::{block_data, set_block_data};
use voxelcraft::commands::template::{Mirror, Rotation};
use voxelcraft::commands::{LevelRef, PlayerRef, Server};
use voxelcraft::datapack::{DataPackConfig, PackManager};
use voxelcraft::entity::minecart::CartKind;
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::lan::{MAX_STRUCTURE_EDIT, Packet};
use voxelcraft::nbt::{Compound, Tag, binary};
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::session::PlayerSession;
use voxelcraft::session::interact::{UseContext, Used};
use voxelcraft::world::block::Block;
use voxelcraft::world::redstone_blocks::REDSTONE_BLOCK;
use voxelcraft::world::region::RegionStore;
use voxelcraft::world::storage::{LevelInfo, Storage};
use voxelcraft::world::structure_block::{Action, Entity, Mode, template_id};
use voxelcraft::world::terrain::{Dimension, Generator};
use voxelcraft::world::{GENERATION_KEY, REGION_KEY, World};

const P: IVec3 = IVec3::new(8, 80, 8);
const D: Dimension = Dimension::Overworld;
const OP: PermissionLevel = PermissionLevel::Gamemasters;
const NAME: &str = "test:stairs/red";

struct Game {
    root: PathBuf,
    world: World,
    entities: Entities,
    session: PlayerSession,
    packs: PackManager,
    rules: GameRules,
}

impl Game {
    fn new(name: &str) -> Self {
        let root = common::world_dir("structure-block", name);
        let mut world = World::new_headless(Arc::new(Generator::new(1)), Default::default(), 2);
        world.load_test_column(IVec2::ZERO, 64);
        assert!(world.set_block(P, Block::STRUCTURE_BLOCK));
        world.structure_author(P, "Ada");
        let mut session = PlayerSession::new(PlayerId::HOST, P.as_dvec3() + DVec3::new(0.5, -1.0, 3.5));
        session.mode = GameMode::Creative;
        session.operator = true;
        session.player.yaw = -std::f32::consts::FRAC_PI_2;
        let packs = PackManager::open(Some(&root), &DataPackConfig::default());
        Self { root, world, entities: Entities::new(1), session, packs, rules: GameRules::default() }
    }

    fn server(&mut self) -> Server<'_> {
        let player = PlayerRef { name: "Ada".into(), selected: 0, session: &mut self.session };
        let level = LevelRef { dimension: D, world: &mut self.world, entities: &mut self.entities };
        let mut server = Server::new(vec![player], D, vec![level], &self.rules, 1);
        server.packs = Some(&mut self.packs);
        server
    }

    fn edit(&mut self, action: Action, edit: Entity) -> Option<String> {
        self.server().edit_structure(0, OP, D, P, action, edit)
    }

    fn settings(&self) -> Entity {
        self.world.structure_block(P).unwrap().clone()
    }

    fn pulse(&mut self) {
        self.world.set_block(P - IVec3::X, REDSTONE_BLOCK);
        self.server().run_command_blocks(0);
        self.world.set_block(P - IVec3::X, Block::AIR);
    }

    fn with_disk_template(name: &str) -> Self {
        let mut game = Self::new(name);
        let (store, _) = RegionStore::open(game.root.join("region"), true).unwrap();
        game.world.attach_regions(store, Some(Default::default()), 0, true);
        game.world.set_block(P + IVec3::X, Block::STONE);
        assert!(game.edit(Action::Save, save()).unwrap().starts_with("Structure saved"));
        game
    }

    fn queue_load(&mut self, p: IVec3, target: IVec3) {
        let load = Entity { mode: Mode::Load, offset: target - p, ..save() };
        assert!(self.world.set_structure_block(p, load));
        self.queue_pulse(p);
    }

    fn queue_pulse(&mut self, p: IVec3) {
        assert!(self.world.set_block(p - IVec3::X, REDSTONE_BLOCK));
        assert!(self.world.structure_block(p).unwrap().powered);
        assert!(self.world.set_block(p - IVec3::X, Block::AIR));
    }

    fn checkpoint(&mut self) {
        self.world.save_records(Vec::new());
        self.world.flush_regions().unwrap();
        let mut level = LevelInfo { seed: 1, player: None, props: Default::default() };
        level.props.insert(REGION_KEY.into(), self.world.region_chunks_to_string());
        level.props.insert(GENERATION_KEY.into(), self.world.save_generation().to_string());
        if self.world.has_structure_blocks() {
            level.props.insert("structure_blocks".into(), self.world.structure_blocks_to_string());
        }
        Storage::new(&self.root).save_level(&level).unwrap();
    }

    fn reopen(&mut self) {
        self.world.flush_regions().unwrap();
        let level = Storage::new(&self.root).load_level().unwrap();
        self.world = World::new_headless(Arc::new(Generator::new(level.seed)), Default::default(), 2);
        self.entities = Entities::new(level.seed);
        let (store, damage) = RegionStore::open(self.root.join("region"), true).unwrap();
        assert!(damage.is_empty());
        let chunks = World::parse_region_chunks(&level.props[REGION_KEY]);
        let generation = level.props[GENERATION_KEY].parse().unwrap();
        self.world.attach_regions(store, Some(chunks), generation, true);
        if let Some(blocks) = level.props.get("structure_blocks") {
            self.world.load_structure_blocks(blocks);
        }
        self.packs = PackManager::open(Some(&self.root), &DataPackConfig::default());
    }

    fn file(&self) -> PathBuf {
        self.root.join("generated/test/structure/stairs/red.nbt")
    }

    fn place(&mut self, at: IVec3) {
        let command = format!("place template {NAME} {} {} {}", at.x, at.y, at.z);
        let reply = self.server().run(0, OP, &command);
        assert!(reply.errors.is_empty(), "{:?}", reply.errors);
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn save() -> Entity {
    Entity { name: NAME.into(), mode: Mode::Save, offset: IVec3::X, size: IVec3::ONE, ..Entity::default() }
}

#[test]
fn interaction_and_commits_require_a_current_creative_game_master_in_reach() {
    let mut game = Game::new("permission");
    let use_block = |g: &mut Game| {
        let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
        g.session.use_held(0, &mut g.world, &mut g.entities, &ctx).ok().flatten().map(|done| done.used)
    };
    assert_eq!(use_block(&mut game), Some(Used::EditStructureBlock { cell: P }));
    let mut cli = voxelcraft::agent::Agent::new(game.session.player.pos);
    cli.set_mode(GameMode::Creative);
    cli.operator = true;
    cli.player.yaw = game.session.player.yaw;
    let error = cli.execute(voxelcraft::agent::Command::Place, &mut game.world, &mut game.entities, &[]).unwrap_err();
    assert!(error.contains("data get block 8 80 8"), "{error}");
    game.session.operator = false;
    assert_ne!(use_block(&mut game), Some(Used::EditStructureBlock { cell: P }));
    game.session.operator = true;
    let no = PermissionLevel::guest(true, false);
    assert!(game.server().edit_structure(0, no, D, P, Action::Save, save()).unwrap().contains("opped"));
    game.session.mode = GameMode::Survival;
    assert_ne!(use_block(&mut game), Some(Used::EditStructureBlock { cell: P }));
    assert!(game.edit(Action::Save, save()).unwrap().contains("opped"));
    game.session.mode = GameMode::Creative;
    game.server().edit_structure(0, OP, Dimension::Nether, P, Action::Save, save());
    game.session.player.pos.x += 15.0;
    game.edit(Action::Save, save());
    assert_eq!(game.settings().mode, Mode::Load);
    assert!(!game.file().exists());
}

#[test]
fn structure_nbt_state_clone_and_dimension_save_keep_seed_flags_and_data() {
    let mut g = Game::new("nbt");
    assert_eq!(g.settings(), Entity { author: "Ada".into(), ..Entity::default() });
    let mut data = block_data(&g.world, P).unwrap();
    assert_eq!(data.string("id"), Some("minecraft:structure_block"));
    assert_eq!(data.int("posY"), Some(1));
    assert_eq!(data.string("mode"), Some("LOAD"));
    data.put("name", Tag::string("model"));
    data.put("mode", Tag::string("DATA"));
    data.put("mirror", Tag::string("FRONT_BACK"));
    data.put("rotation", Tag::string("CLOCKWISE_90"));
    data.put("metadata", Tag::string("α §x \"tag\""));
    data.put("posX", Tag::Int(-100));
    data.put("posY", Tag::Int(90));
    data.put("sizeX", Tag::Int(-10));
    data.put("sizeZ", Tag::Int(i32::MAX));
    data.put("seed", Tag::Long(i64::MIN + 9));
    data.put("strict", Tag::bool(true));
    data.put("ignoreEntities", Tag::bool(false));
    data.put("showair", Tag::bool(true));
    data.put("showboundingbox", Tag::bool(false));
    data.put("integrity", Tag::Float(0.125));
    assert!(set_block_data(&mut g.world, P, &data));
    let e = g.settings();
    assert_eq!(g.world.get_block(P), Some(Mode::Data.block()));
    assert_eq!(e.name, "minecraft:model");
    assert_eq!((e.seed, e.integrity), (i64::MIN + 9, 0.125));
    assert_eq!((e.offset, e.size), (IVec3::new(-48, 48, 0), IVec3::new(0, 0, 48)));
    assert!(e.strict && e.show_air && !e.show_box && !e.ignore_entities);
    assert_eq!(Entity::load(&Compound::new()).mode, Mode::Data);
    let other = P + IVec3::X;
    let contents = g.world.contents(P);
    g.world.set_block(other, Block::STRUCTURE_BLOCK);
    g.world.set_contents(other, &contents);
    assert!(g.world.same_contents(P, other));
    let saved = g.world.structure_blocks_to_string();
    g.world.set_block(P, Block::AIR);
    assert!(g.world.structure_block(P).is_none());
    g.world.set_block(P, Mode::Data.block());
    assert!(g.settings().name.is_empty());
    g.world.load_structure_blocks(&saved);
    assert_eq!(g.settings(), e);
    assert_eq!(g.world.structure_block(other), Some(&e));
}

#[test]
fn template_names_are_local_to_the_save_and_refresh_on_a_disk_write() {
    let mut g = Game::new("names");
    assert!(g.packs.generated_templates().is_empty());
    assert!(g.edit(Action::Save, save()).unwrap().starts_with("Structure saved"));
    assert_eq!(&*g.packs.generated_templates(), &[NAME]);
    assert!(Game::new("other-names").packs.generated_templates().is_empty());
    let parent = g.file().parent().unwrap().to_owned();
    fs::write(parent.join("UPPER.nbt"), b"unusable name").unwrap();
    fs::write(parent.join("note.txt"), b"unrelated").unwrap();
    g.packs = PackManager::open(Some(&g.root), &DataPackConfig::default());
    assert_eq!(&*g.packs.generated_templates(), &[NAME]);
}

#[test]
fn saved_gzip_omits_void_keeps_air_and_places_container_data_after_preparing() {
    let mut g = Game::new("disk");
    let src = P + IVec3::X;
    g.world.set_block(src, Block::STONE);
    g.world.set_block(src + IVec3::X, Block::STRUCTURE_VOID);
    let chest = src + IVec3::X * 3;
    g.world.set_block(chest, Block::CHEST);
    let diamonds = Stack::new(Item::DIAMOND, 7);
    g.world.chest_mut(chest).unwrap().slots[2] = Some(diamonds);
    let size = IVec3::new(4, 1, 1);
    assert_eq!(g.edit(Action::Save, Entity { size, ..save() }).unwrap(), format!("Structure saved as '{NAME}'"));
    let bytes = fs::read(g.file()).unwrap();
    assert!(bytes.starts_with(&[31, 139]));
    let root = binary::read(&bytes).unwrap();
    assert_eq!(root.int("DataVersion"), Some(5141));
    let entries = root.list("blocks").unwrap();
    assert_eq!(entries.len(), 3);
    let names = root
        .list("palette")
        .unwrap()
        .iter()
        .map(|v| v.as_compound().unwrap().string("Name").unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names, ["minecraft:stone", "minecraft:air", "minecraft:chest"]);
    let nbt = entries[2].as_compound().unwrap().compound("nbt").unwrap();
    assert_eq!(nbt.string("id"), Some("minecraft:chest"));
    assert!(!nbt.contains("x") && !nbt.contains("y") && !nbt.contains("z"));
    assert!(root.list("entities").unwrap().is_empty());

    // A new manager has to read the file, not its in-memory copy.
    g.packs = PackManager::open(Some(&g.root), &DataPackConfig::default());
    let offset = IVec3::new(0, 3, 4);
    let dst = P + offset;
    for z in 0..4 {
        g.world.set_block(dst + IVec3::Z * z, Block::DIRT);
    }
    let load = Entity { name: NAME.into(), offset, rotation: Rotation::Clockwise90, ..Entity::default() };
    assert_eq!(g.edit(Action::Load, load).unwrap(), format!("Structure '{NAME}' position prepared"));
    assert_eq!(g.settings().size, size);
    assert_eq!(g.world.get_block(dst), Some(Block::DIRT));
    let preview = g.world.structure_previews(P.as_dvec3())[0];
    assert_eq!((preview.lo, preview.hi), (dst, dst + IVec3::Z * 3));
    assert_eq!(g.edit(Action::Load, g.settings()).unwrap(), format!("Structure loaded from '{NAME}'"));
    assert_eq!(g.world.get_block(dst), Some(Block::STONE));
    assert_eq!(g.world.get_block(dst + IVec3::Z), Some(Block::DIRT));
    assert_eq!(g.world.get_block(dst + IVec3::Z * 2), Some(Block::AIR));
    assert_eq!(g.world.chest(dst + IVec3::Z * 3).unwrap().slots[2], Some(diamonds));
    g.place(IVec3::new(20, 80, 20));
    assert_eq!(g.world.get_block(IVec3::new(20, 80, 20)), Some(Block::STONE));
}

#[test]
fn save_previews_retain_load_transforms_but_capture_the_original_axes() {
    // StructureBlockEntity.getRenderableBox uses the last mirror and
    // rotation in both modes. saveStructure captures along positive axes.
    let mut g = Game::new("save-axes");
    let from = P + IVec3::X;
    g.world.set_block(from + IVec3::X * 2, Block::GOLD_BLOCK);
    let settings = Entity {
        size: IVec3::new(3, 1, 1),
        rotation: Rotation::Clockwise90,
        mirror: Mirror::FrontBack,
        show_air: true,
        ..save()
    };
    g.edit(Action::Update, Entity { mode: Mode::Load, ..settings.clone() });
    assert!(g.edit(Action::Save, settings).unwrap().starts_with("Structure saved"));
    let preview = g.world.structure_previews(P.as_dvec3())[0];
    assert_eq!((preview.lo, preview.hi), (from - IVec3::Z * 2, from));
    assert!(preview.show_air);
    let to = P + IVec3::Y * 3;
    g.place(to);
    assert_eq!(g.world.get_block(to + IVec3::X * 2), Some(Block::GOLD_BLOCK));
}

#[test]
fn placing_a_nested_structure_block_keeps_its_data_and_invalidates_the_old_editor() {
    let mut g = Game::new("nested");
    let from = P + IVec3::X;
    let to = P + IVec3::Z;
    let data = Entity {
        mode: Mode::Data,
        metadata: "chest marker".into(),
        author: "map maker".into(),
        seed: i64::MAX,
        ..Entity::default()
    };
    g.world.set_block(from, Block::STRUCTURE_BLOCK);
    g.world.set_structure_block(from, data.clone());
    g.world.set_block(to, Mode::Corner.block());
    let old = g.world.structure_serial(to).unwrap();
    assert!(g.edit(Action::Save, save()).unwrap().starts_with("Structure saved"));
    g.packs = PackManager::open(Some(&g.root), &DataPackConfig::default());
    g.place(to);
    assert_eq!(g.world.structure_block(to), Some(&data));
    assert!(!g.world.structure_serial(to).unwrap().is(old));
}

#[test]
fn a_template_gives_a_command_block_a_fresh_identity_and_first_tick() {
    use voxelcraft::world::command_block::{Kind, State, encode};

    let mut g = Game::new("command-activation");
    let src = P + IVec3::X;
    let dst = P + IVec3::Z;
    let state = |kind, facing| encode(State { kind, facing, conditional: false });
    assert!(g.world.set_block(src, state(Kind::Repeating, 2)));
    g.world.command_block_mut(src).unwrap().base.set_command("say fresh");
    g.world.set_command_block_auto(src, true);
    assert!(g.edit(Action::Save, save()).unwrap().starts_with("Structure saved"));
    g.world.set_block(src, Block::AIR);
    assert!(g.world.set_block(dst, state(Kind::Chain, 3)));
    let old = g.world.command_block(dst).unwrap();
    assert!(old.auto);
    let old_id = old.serial;
    g.place(dst);
    let fresh = g.world.command_block(dst).unwrap();
    assert!(!fresh.serial.is(old_id));
    assert!(fresh.auto);
    for _ in 0..2 {
        g.world.tick_redstone();
        g.server().run_command_blocks(0);
        let fresh = g.world.command_block(dst).unwrap();
        assert_eq!(fresh.base.success_count, 1);
        assert_eq!(fresh.base.last_execution, g.world.command_game_time());
    }
}

#[test]
fn a_command_loading_a_template_over_itself_cannot_write_to_its_replacement() {
    use voxelcraft::world::command_block::{Kind, State, encode};

    let mut g = Game::new("command-replace");
    let src = P + IVec3::X;
    let dst = P + IVec3::Z;
    let block = encode(State { kind: Kind::Impulse, facing: 2, conditional: false });
    assert!(g.world.set_block(src, block));
    let saved = &mut g.world.command_block_mut(src).unwrap().base;
    saved.set_command("say new");
    saved.success_count = 5;
    assert!(g.edit(Action::Save, save()).unwrap().starts_with("Structure saved"));
    assert!(g.world.set_block(dst, block));
    let original = g.world.command_block_mut(dst).unwrap();
    original.base.set_command(&format!("place template {NAME} ~ ~ ~ 180"));
    let old_id = original.serial;
    g.world.set_command_block_auto(dst, true);
    g.world.tick_redstone();
    g.server().run_command_blocks(0);
    let replacement = g.world.command_block(dst).unwrap();
    assert!(!replacement.serial.is(old_id));
    assert_eq!(replacement.base.command, "say new");
    assert_eq!(replacement.base.success_count, 5);
    assert_eq!(replacement.base.last_execution, g.world.command_block(src).unwrap().base.last_execution);
}

#[test]
fn entities_use_relative_positions_and_a_new_identity_and_respect_both_switches() {
    let mut g = Game::new("entities");
    let at = (P + IVec3::X).as_dvec3() + 0.5;
    g.entities.spawn(MobKind::Pig, at);
    g.entities.spawn_cart(CartKind::Rideable, at);
    g.entities.pop_item_at(Stack::new(Item::DIAMOND, 3), at);
    g.entities.spawn_xp(at, 1);
    g.edit(Action::Save, save());
    assert!(binary::read(&fs::read(g.file()).unwrap()).unwrap().list("entities").unwrap().is_empty());
    g.edit(Action::Save, Entity { ignore_entities: false, ..save() });
    let root = binary::read(&fs::read(g.file()).unwrap()).unwrap();
    let entities = root.list("entities").unwrap();
    assert_eq!(entities.len(), 4);
    for tag in entities {
        let c = tag.as_compound().unwrap();
        assert_eq!(c.vec3("pos"), Some([0.5; 3]));
        assert_eq!(c.vec3("blockPos"), Some([0.0; 3]));
        assert!(c.compound("nbt").unwrap().string("id").is_some());
    }
    g.packs = PackManager::open(Some(&g.root), &DataPackConfig::default());
    let offset = IVec3::Z * 5;
    let load = Entity { mode: Mode::Load, offset, mirror: Mirror::FrontBack, ..save() };
    g.edit(Action::Load, load.clone());
    assert_eq!(g.entities.mobs.len(), 1);
    g.edit(Action::Load, Entity { ignore_entities: false, ..load });
    let here = (P + offset).as_dvec3() + 0.5;
    assert_eq!(g.entities.mobs[1].pos, here);
    assert_eq!(g.entities.items[1].pos, here);
    assert_eq!(g.entities.items[1].stack, Stack::new(Item::DIAMOND, 3));
    assert_eq!(g.entities.minecarts[1].pos, here);
    assert_ne!(g.entities.minecarts[1].id, g.entities.minecarts[0].id);
    assert_eq!(g.entities.orbs[1].pos, here);
    assert_ne!(g.entities.orbs[1].id, g.entities.orbs[0].id);
}

#[test]
fn a_rotated_command_loads_the_actual_destination_of_blocks_and_entities() {
    let mut g = Game::new("turned-edge");
    let size = IVec3::new(5, 1, 5);
    let last = P + IVec3::new(5, 0, 4);
    g.world.set_block(last, Block::GOLD_BLOCK);
    g.entities.spawn(MobKind::Pig, last.as_dvec3() + DVec3::splat(0.5));
    let capture = Entity { ignore_entities: false, size, ..save() };
    assert!(g.edit(Action::Save, capture).unwrap().starts_with("Structure saved"));
    let at = IVec3::new(-2, 80, -2);
    assert_eq!(g.world.get_block(at), None);
    let result = g.server().run(0, OP, &format!("place template {NAME} 2 80 2 180"));
    assert!(result.errors.is_empty(), "{result:?}");
    assert_eq!(g.world.get_block(at), Some(Block::GOLD_BLOCK));
    assert_eq!(g.entities.mobs.len(), 2);
    assert_eq!(g.entities.mobs[1].pos, at.as_dvec3() + DVec3::splat(0.5));
}

#[test]
fn an_unreadable_container_lock_refuses_the_entire_template_before_any_writes() {
    let mut g = Game::new("bad-lock");
    let folder = g.file().parent().unwrap().to_owned();
    fs::create_dir_all(folder).unwrap();
    let source = r#"{
        size:[2,1,1],palette:[{Name:"minecraft:stone"},{Name:"minecraft:chest",Properties:{facing:"east"}}],
        blocks:[
            {state:0,pos:[0,0,0]},
            {state:1,pos:[1,0,0],nbt:{Items:[{Slot:1b,id:"minecraft:diamond"}],
                lock:{components:{"minecraft:damage":1}}}}]
    }"#;
    let (root, _) = voxelcraft::nbt::parse_compound_prefix(source).unwrap();
    fs::write(g.file(), binary::write_compressed(&root)).unwrap();
    let dst = P + IVec3::Z;
    let chest = dst + IVec3::X;
    g.world.set_block(dst, Block::DIRT);
    g.world.set_block(chest, Block::CHEST);
    g.world.chest_mut(chest).unwrap().slots[3] = Some(Stack::new(Item::APPLE, 4));
    let before = block_data(&g.world, chest).unwrap();
    let reply = g.server().run(0, OP, &format!("place template {NAME} 8 80 9"));
    assert!(reply.errors.iter().any(|e| e.contains("Invalid container lock")), "{reply:?}");
    let load = Entity { mode: Mode::Load, size: IVec3::new(2, 1, 1), offset: IVec3::Z, ..save() };
    let message = g.edit(Action::Load, load).unwrap();
    assert!(message.contains("Invalid container lock"), "{message}");
    assert_eq!(g.world.get_block(dst), Some(Block::DIRT));
    assert_eq!(block_data(&g.world, chest), Some(before));
    assert!(g.world.drops.is_empty());

    // A failed redstone load must not change the size or author or bring
    // the new, still untouched destination into memory.
    let at = P + 40 * IVec3::X;
    let mut load = Entity { mode: Mode::Load, offset: at - P, ..save() };
    load.author = "Ada".into();
    g.world.set_structure_block(P, load);
    let before = g.settings();
    assert!(!g.world.is_loaded(at));
    g.pulse();
    assert!(!g.world.is_loaded(at));
    assert_eq!(g.settings(), before);
    assert!(!g.world.has_structure_edges());
}

#[test]
fn templates_share_summon_fields_and_rotate_hanging_objects_once() {
    use voxelcraft::entity::flags::Flag;
    let mut g = Game::new("summon-copies");
    for (id, data) in [
        (
            "armor_stand",
            "{UUID:[I;1,2,3,4],Silent:1b,Small:1b,ShowArms:1b,Pose:{RightArm:[-90f,0f,0f]},equipment:{mainhand:{id:'minecraft:stick'}}}",
        ),
        ("glow_item_frame", "{Facing:5b,Glowing:1b,Fixed:1b,ItemRotation:4b,Item:{id:'minecraft:apple'}}"),
        ("chest_minecart", "{Invulnerable:1b,Items:[{Slot:2b,id:'minecraft:bread',count:3}]}"),
        ("snowball", "{Tags:[missile],Motion:[0.1d,0.2d,0.3d]}"),
        ("falling_block", "{BlockState:'minecraft:stone',Time:9}"),
        ("tnt", "{fuse:40s,explosion_power:2f}"),
        ("slime", "{Size:3,Health:13f}"),
        ("lightning_bolt", "{}"),
    ] {
        let cmd = format!("summon {id} 9.5 80.5 8.5 {data}");
        let reply = g.server().run(0, OP, &cmd);
        assert!(reply.errors.is_empty(), "{cmd} {:?}", reply.errors);
    }
    let copy = Entity { ignore_entities: false, ..save() };
    g.edit(Action::Save, copy.clone());
    let root = binary::read(&fs::read(g.file()).unwrap()).unwrap();
    assert_eq!(root.list("entities").unwrap().len(), 7);
    g.packs = PackManager::open(Some(&g.root), &DataPackConfig::default());
    let offset = IVec3::Z * 5;
    let load = Entity { mode: Mode::Load, rotation: Rotation::Clockwise90, offset, ..copy };
    let result = g.edit(Action::Load, load);
    assert!(result.is_some_and(|s| s.starts_with("Structure loaded")));
    assert_eq!(g.entities.decor.len(), 4);
    let stand = &g.entities.decor[2];
    assert_ne!(stand.uuid, g.entities.decor[0].uuid);
    assert!(stand.settings().small && stand.settings().show_arms && stand.map_data.has(Flag::Silent));
    assert_eq!(stand.settings().hands[0].unwrap().item, Item::STICK);
    assert_eq!(stand.settings().joints, g.entities.decor[0].settings().joints);
    let frame = &g.entities.decor[3];
    assert_eq!((frame.cell, frame.facing, frame.rotation), (P + offset, IVec3::Z, 4));
    assert!(frame.settings().fixed && frame.map_data.has(Flag::Glowing));
    let cart = &g.entities.minecarts[1];
    assert!(cart.map_data.has(Flag::Invulnerable));
    assert_eq!(cart.slots[2], Some(Stack::new(Item::BREAD, 3)));
    assert_eq!(g.entities.thrown.len(), 2);
    assert!(g.entities.thrown[1].identity.tags.has("missile"));
    assert_eq!(g.world.falling_blocks().len(), 2);
    assert_eq!(g.world.falling_blocks()[1].block, Block::STONE);
    assert_eq!(g.entities.tnt[1].fuse, 2.0);
    assert_eq!(g.entities.mobs.len(), 2);
    let slime = &g.entities.mobs[1];
    assert_eq!((slime.size, slime.health), (4, 13.));
    for (id, field, value) in
        [("snowball", "Motion[0]", "0.1d"), ("falling_block", "Time", "9"), ("tnt", "explosion_power", "2.0f")]
    {
        let cmd = format!("data get entity @e[type={id},x=8.5,y=80.5,z=13.5,distance=..2,limit=1] {field}");
        let reply = g.server().run(0, OP, &cmd);
        assert!(reply.feedback.join("\n").ends_with(&format!(": {value}")), "{cmd} gave {reply:?}");
    }
    assert_eq!(g.entities.lightning.len(), 1);
}

#[test]
fn displays_and_triggers_copy_to_a_fresh_identity_in_their_saved_pose() {
    use voxelcraft::entity::display::Kind;
    let mut g = Game::new("display-entities");
    for (id, data) in [
        ("marker", "{data:{stage:17}}"),
        ("interaction", "{width:1.25f,response:true}"),
        ("block_display", "{block_state:{id:\"minecraft:diamond_block\"}}"),
        ("item_display", "{item:{id:\"minecraft:apple\"}}"),
        ("text_display", "{Tags:[label],text:\"Lantern\"}"),
    ] {
        let cmd = format!("summon {id} 9.5 80.5 8.5 {data}");
        let reply = g.server().run(0, OP, &cmd);
        assert!(reply.errors.is_empty(), "{:?}", reply.errors);
    }
    // Start a transition from the identity. The template must save the
    // final transform, even on the first frame of the original's move.
    let reply = g.server().run(
        0,
        OP,
        "data merge entity @e[type=text_display,tag=label,limit=1] {start_interpolation:0,interpolation_duration:20,transformation:{translation:[0f,1f,0f]}}",
    );
    assert!(reply.errors.is_empty(), "{:?}", reply.errors);
    let label = g.entities.displays[4].display().unwrap();
    assert_eq!(label.at(0.).transformation.translation, glam::Vec3::ZERO);
    assert_eq!(label.at(20.).transformation.translation, glam::Vec3::Y);
    g.edit(Action::Save, Entity { ignore_entities: false, ..save() });
    g.packs = PackManager::open(Some(&g.root), &DataPackConfig::default());
    let to = P + IVec3::Z * 5;
    g.place(to);
    let d = &g.entities.displays;
    assert_eq!(d.len(), 10);
    for (original, copy) in d[..5].iter().zip(&d[5..]) {
        assert_eq!(copy.kind(), original.kind());
        assert_ne!(copy.uuid, original.uuid);
        assert_eq!(copy.pos, to.as_dvec3() + 0.5);
    }
    assert_eq!(d[5].kind(), Kind::Marker);
    assert!(d[6].interaction().unwrap().response);
    assert_eq!(d[8].slot(), Some(Some(Stack::new(Item::APPLE, 1))));
    assert!(d[9].tags.has("label"));
    assert_eq!(d[9].display().unwrap().at(0.).transformation.translation, glam::Vec3::Y);
    let result = g.server().run(0, OP, "data get entity @e[type=marker,x=8,y=80,z=13,distance=..1,limit=1] data.stage");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn capture_restores_entities_from_chunks_it_has_just_loaded() {
    let mut g = Game::new("stored-entity");
    let (store, _) = RegionStore::open(g.root.join("region"), true).unwrap();
    g.world.attach_regions(store, Some(Default::default()), 0, true);
    g.world.load_test_column(IVec2::X, 64);
    let offset = IVec3::X * 28;
    let at = (P + offset).as_dvec3() + 0.5;
    g.entities.spawn_cart(CartKind::Rideable, at);
    g.entities.sync_chunk_entities(&mut g.world);
    g.world.unload_test_column(IVec2::X);
    g.entities.sync_chunk_entities(&mut g.world);
    assert!(g.entities.minecarts.is_empty());
    let edit = Entity { offset, ignore_entities: false, ..save() };
    assert!(g.edit(Action::Save, edit).unwrap().starts_with("Structure saved"));
    let root = binary::read(&fs::read(g.file()).unwrap()).unwrap();
    assert_eq!(root.list("entities").unwrap().len(), 1);
    assert_eq!(g.entities.minecarts.len(), 1);
    let edit = Entity { mode: Mode::Load, ignore_entities: false, ..save() };
    assert!(g.edit(Action::Load, edit).unwrap().starts_with("Structure loaded"));
    g.entities.sync_chunk_entities(&mut g.world);
    assert_eq!(g.entities.minecarts.len(), 2);
    assert_eq!(g.entities.minecarts[1].pos, (P + IVec3::X).as_dvec3() + 0.5);
}

#[test]
fn boxes_crossing_a_build_limit_save_air_and_place_the_in_range_part() {
    let mut g = Game::new("height");
    for edge in [g.world.min_y(), g.world.max_y() - 1] {
        let first = edge == g.world.min_y();
        let p = P.with_y(edge);
        g.session.player.pos = p.as_dvec3() + DVec3::new(0.5, -1., 3.5);
        g.world.set_block(p, Block::STRUCTURE_BLOCK);
        g.world.set_block(p + IVec3::X, Block::DIRT);
        let offset = if first { IVec3::X - IVec3::Y } else { IVec3::X };
        let edit = Entity { offset, size: IVec3::new(1, 2, 1), ..save() };
        let msg = g.server().edit_structure(0, OP, D, p, Action::Save, edit.clone()).unwrap();
        assert!(msg.starts_with("Structure saved"), "{msg}");
        g.world.set_block(p + IVec3::X, Block::STONE);
        let mut load = Entity { mode: Mode::Load, ..edit };
        let msg = g.server().edit_structure(0, OP, D, p, Action::Load, load.clone()).unwrap();
        assert!(msg.starts_with("Structure loaded"), "{msg}");
        assert_eq!(g.world.get_block(p + IVec3::X), Some(Block::DIRT));
        load.offset.y = if first { 3 } else { -4 };
        let base = p + load.offset;
        let air = if first { base } else { base + IVec3::Y };
        g.world.set_block(air, Block::STONE);
        g.server().edit_structure(0, OP, D, p, Action::Load, load);
        assert_eq!(g.world.get_block(air), Some(Block::AIR));
    }
}

#[test]
fn detect_uses_one_corner_or_the_full_box_of_matching_corners_even_after_eviction() {
    let mut g = Game::new("corners");
    let (store, _) = RegionStore::open(g.root.join("region"), true).unwrap();
    g.world.attach_regions(store, Some(Default::default()), 0, true);
    g.world.load_test_column(IVec2::X, 64);
    let mark = |world: &mut World, at, name: &str| {
        world.set_block(at, Mode::Corner.block());
        world.set_structure_block(at, Entity { mode: Mode::Corner, name: name.into(), ..Entity::default() });
    };
    mark(&mut g.world, P + IVec3::splat(9), "other");
    assert!(g.edit(Action::Scan, save()).unwrap().starts_with("Unable"));
    let hi = P + IVec3::new(27, 8, 7);
    g.world.set_block(hi, Block::STONE);
    g.world.unload_test_column(IVec2::X);
    assert!(g.edit(Action::Scan, save()).unwrap().starts_with("Unable"));
    assert!(!g.world.is_loaded(hi));
    // Reopening an edited region must invalidate the negative result.
    g.world.load_test_column(IVec2::X, 64);
    mark(&mut g.world, hi, NAME);
    g.world.unload_test_column(IVec2::X);
    assert!(g.world.structure_block(hi).is_none());
    assert!(g.edit(Action::Scan, save()).unwrap().starts_with("Size successfully"));
    assert_eq!(g.settings().offset, IVec3::ONE);
    assert_eq!(g.settings().size, IVec3::new(26, 7, 6));
    assert!(!g.world.is_loaded(hi), "scanning a corner must not wake the chunk");
    // After a checkpoint with the corner loaded, the level owns the
    // settings on reopen, even before this column is streamed.
    g.world.load_test_column(IVec2::X, 64);
    g.checkpoint();
    g.reopen();
    g.world.load_test_column(IVec2::ZERO, 64);
    assert!(g.edit(Action::Scan, save()).unwrap().starts_with("Size successfully"));
    assert_eq!(g.settings().size, IVec3::new(26, 7, 6));
    assert!(!g.world.is_loaded(hi));
    mark(&mut g.world, P + IVec3::new(2, 5, 4), NAME);
    g.edit(Action::Scan, g.settings());
    assert_eq!(g.settings().offset, IVec3::new(3, 6, 5));
    assert_eq!(g.settings().size, IVec3::new(24, 2, 2));
    mark(&mut g.world, P + IVec3::new(1, 60, 1), NAME);
    assert!(g.edit(Action::Scan, g.settings()).unwrap().starts_with("Unable"));
    assert_eq!(g.settings().size, IVec3::new(24, 2, 2));
}

#[test]
fn rising_edges_save_only_in_memory_load_immediately_and_evict_to_the_pack() {
    let _guard = common::lock();
    let mut g = Game::new("power");
    let source = P + IVec3::X;
    let at = P + IVec3::Z * 5;
    g.world.set_block(source, Block::STONE);
    g.edit(Action::Save, save());
    let pack = g.root.join("datapacks/test/data/test/structure/stairs");
    common::pack(&g.root, "test", &[]);
    fs::create_dir_all(&pack).unwrap();
    fs::rename(g.file(), pack.join("red.nbt")).unwrap();
    g.packs = common::install(&g.root);
    g.place(at);
    assert_eq!(g.world.get_block(at), Some(Block::STONE));

    g.world.set_block(source, Block::DIRT);
    g.world.set_block(P - IVec3::X, REDSTONE_BLOCK);
    assert!(g.world.has_structure_edges());
    assert!(g.settings().powered);
    g.server().run_command_blocks(0);
    g.world.set_block(source, Block::STONE);
    assert!(!g.world.has_structure_edges(), "no retrigger from neighboring edits while powered");
    g.world.set_block(P - IVec3::X, Block::AIR);
    assert!(!g.settings().powered);
    assert!(!g.file().exists());
    g.edit(Action::Update, Entity { mode: Mode::Load, offset: at - P, size: IVec3::ZERO, ..save() });
    g.pulse();
    assert_eq!(g.world.get_block(at), Some(Block::DIRT));
    assert_eq!(g.settings().size, IVec3::ONE);
    assert_eq!(g.settings().author, "Ada");

    g.edit(Action::Update, Entity { mode: Mode::Data, ..save() });
    g.pulse();
    g.world.set_block(at, Block::AIR);
    g.place(at);
    assert_eq!(g.world.get_block(at), Some(Block::DIRT));
    g.edit(Action::Update, Entity { mode: Mode::Corner, ..save() });
    g.pulse();
    g.place(at);
    assert_eq!(g.world.get_block(at), Some(Block::STONE));

    // Generated files win over a pack. A successful reload forgets even a
    // positive cache entry and picks up changes to the file system.
    g.world.set_block(source, Block::DIRT);
    g.edit(Action::Save, save());
    g.packs = common::install(&g.root);
    g.place(at);
    assert_eq!(g.world.get_block(at), Some(Block::DIRT));
    fs::remove_file(g.file()).unwrap();
    g.place(at);
    assert_eq!(g.world.get_block(at), Some(Block::DIRT));
    let ids = g.packs.config().enabled.clone();
    g.packs.reload_with(&ids).unwrap();
    g.place(at);
    assert_eq!(g.world.get_block(at), Some(Block::STONE));
}

#[test]
fn a_short_pulse_keeps_its_action_and_a_later_edit_and_falling_edge_survive() {
    let mut g = Game::new("short-pulse");
    let target = P + 3 * IVec3::Z;
    let power = P - IVec3::X;
    g.world.set_block(P + IVec3::X, Block::STONE);
    g.edit(Action::Update, save());
    g.world.set_block(power, REDSTONE_BLOCK);
    g.world.set_block(power, Block::AIR);
    let load = Entity { mode: Mode::Load, offset: target - P, size: IVec3::ZERO, ..save() };
    g.edit(Action::Update, load);
    g.server().run_command_blocks(0);
    assert_eq!(g.world.get_block(target), Some(Block::AIR));
    assert_eq!(g.settings().mode, Mode::Load);
    assert!(!g.settings().powered);
    g.world.set_block(P + IVec3::X, Block::DIRT);
    g.world.set_block(power, REDSTONE_BLOCK);
    g.world.set_block(power, Block::AIR);
    g.server().run_command_blocks(0);
    assert_eq!(g.world.get_block(target), Some(Block::STONE));
    assert_eq!(g.settings().size, IVec3::ONE);
    assert!(!g.settings().powered);
    // A queued edge belongs to the individual block.
    g.world.set_block(target, Block::AIR);
    g.world.set_block(power, REDSTONE_BLOCK);
    g.world.set_block(P, Block::AIR);
    g.world.set_block(P, Block::STRUCTURE_BLOCK);
    g.server().run_command_blocks(0);
    assert_eq!(g.world.get_block(target), Some(Block::AIR));
}

#[test]
fn a_saved_pulse_waits_for_its_chunk_and_uses_the_settings_at_the_edge() {
    let mut g = Game::with_disk_template("saved-pulse");
    let target = P + 3 * IVec3::Z;
    g.queue_load(P, target);
    g.edit(Action::Update, Entity { mode: Mode::Data, name: "test:later".into(), ..save() });
    let edited = g.settings();
    let serial = g.world.structure_serial(P).unwrap();
    let far = P + 32 * IVec3::X;
    g.world.load_test_column(IVec2::X, 64);
    g.world.set_block(far, Block::STRUCTURE_BLOCK);
    g.world.set_structure_block(far, Entity { mode: Mode::Load, offset: IVec3::Z, ..save() });
    g.world.set_block(far - IVec3::X, REDSTONE_BLOCK);
    g.checkpoint();
    g.reopen();
    // A pass can run in another part of the level before this column streams in.
    g.world.load_test_column(IVec2::X, 64);
    g.server().run_command_blocks(0);
    assert_eq!(g.world.get_block(P), None);
    assert_eq!(g.world.get_block(far + IVec3::Z), Some(Block::STONE));
    assert!(g.world.structure_block(far).unwrap().powered);
    // Autosaving now moves the waiting pulse from the level to its region.
    g.world.set_block(far + IVec3::Z, Block::AIR);
    g.checkpoint();
    g.reopen();
    g.world.load_test_column(IVec2::X, 64);
    assert!(!g.world.has_structure_edges(), "a saved high latch must not retrigger");
    g.world.load_test_column(IVec2::ZERO, 64);
    assert!(!g.world.structure_serial(P).unwrap().is(serial));
    assert_eq!(g.world.get_block(target), Some(Block::AIR));
    assert!(g.world.has_structure_edges());
    g.server().run_command_blocks(0);
    assert_eq!(g.world.get_block(target), Some(Block::STONE));
    assert_eq!(g.settings(), edited);
    assert!(!g.world.has_structure_edges());
}

#[test]
fn simultaneous_structure_pulses_share_the_missing_chunk_limit_without_partial_loads() {
    let mut g = Game::new("pulse-budget");
    let (store, _) = RegionStore::open(g.root.join("region"), true).unwrap();
    g.world.attach_regions(store, Some(Default::default()), 0, true);
    fs::create_dir_all(g.file().parent().unwrap()).unwrap();
    // One sparse block in each of 3 x 3 x 3 chunks. Only the control
    // column (3 chunks) starts loaded, leaving 24 to load per pulse.
    let mut blocks = Vec::new();
    for x in [0, 16, 47] {
        for y in [0, 16, 47] {
            for z in [0, 16, 47] {
                blocks.push(format!("{{state:0,pos:[{x},{y},{z}]}}"));
            }
        }
    }
    let text =
        format!(r#"{{size:[48,48,48],palette:[{{Name:"minecraft:gold_block"}}],blocks:[{}]}}"#, blocks.join(","));
    let (tag, _) = voxelcraft::nbt::parse_compound_prefix(&text).unwrap();
    fs::write(g.file(), binary::write_compressed(&tag)).unwrap();

    let controller = |i| IVec3::new(8 + i * 96, 208, 8);
    let first = |i| controller(i) + IVec3::new(12, 4, 12);
    let last = |i| first(i) + IVec3::splat(47);
    for i in 0..3 {
        if i > 0 {
            g.world.load_test_column(IVec2::X * (i * 3), 64);
        }
        assert!(g.world.set_block(controller(i), Block::STRUCTURE_BLOCK));
        g.queue_load(controller(i), first(i));
    }
    g.server().run_command_blocks(0);
    for i in 0..2 {
        assert_eq!(g.world.get_block(first(i)), Some(Block::GOLD_BLOCK));
        assert_eq!(g.world.get_block(last(i)), Some(Block::GOLD_BLOCK));
    }
    // Loading the third operation would need 72 chunks this pass. Even
    // its first, already resident block must still be untouched.
    assert_eq!(g.world.get_block(first(2)), Some(Block::AIR));
    assert!(!g.world.is_loaded(last(2)));
    assert_eq!(g.world.structure_block(controller(2)).unwrap().size, IVec3::ONE);
    assert!(g.world.has_structure_edges());
    g.checkpoint();
    g.reopen();
    g.world.load_test_column(IVec2::X * 6, 64);
    g.server().run_command_blocks(0);
    assert_eq!(g.world.get_block(first(2)), Some(Block::GOLD_BLOCK));
    assert_eq!(g.world.get_block(last(2)), Some(Block::GOLD_BLOCK));
    assert!(!g.world.has_structure_edges());
}

#[test]
fn evicted_pulses_rejoin_in_firing_order_and_only_eight_run_per_pass() {
    let mut g = Game::with_disk_template("evicted-pulses");
    g.world.load_test_column(IVec2::X, 64);
    let far = P + 32 * IVec3::X;
    g.world.set_block(far, Block::STRUCTURE_BLOCK);
    let target = |i| P + (i + 2) * IVec3::Z;
    for i in 0..9 {
        g.queue_load(if i % 2 == 0 { far } else { P }, target(i));
    }
    g.world.unload_test_column(IVec2::X);
    g.checkpoint();
    g.reopen();
    g.world.load_test_column(IVec2::ZERO, 64);
    // The next pulse follows the ninth even though it is still on disk.
    g.queue_load(P, target(9));
    g.world.load_test_column(IVec2::X, 64);
    g.server().run_command_blocks(0);
    for i in 0..10 {
        assert_eq!(g.world.get_block(target(i)), Some(if i < 8 { Block::STONE } else { Block::AIR }));
    }
    assert!(g.world.has_structure_edges());
    // Save between passes. Clearing the first target makes a replay visible.
    g.world.set_block(target(0), Block::AIR);
    g.checkpoint();
    g.reopen();
    g.world.load_test_column(IVec2::ZERO, 64);
    g.world.load_test_column(IVec2::X, 64);
    g.server().run_command_blocks(0);
    assert_eq!(g.world.get_block(target(0)), Some(Block::AIR));
    assert_eq!(g.world.get_block(target(8)), Some(Block::STONE));
    assert_eq!(g.world.get_block(target(9)), Some(Block::STONE));
    assert!(!g.world.has_structure_edges());
}

#[test]
fn restored_save_load_and_corner_pulses_run_in_order_with_a_fresh_cache() {
    let mut g = Game::with_disk_template("ordered-pulses");
    let disk = fs::read(g.file()).unwrap();
    let loader = P + 8 * IVec3::X;
    g.world.set_block(loader, Block::STRUCTURE_BLOCK);
    let first = loader + 3 * IVec3::Z;
    let second = loader + 6 * IVec3::Z;

    // Save dirt in memory, load it, forget it, then load stone from disk.
    // Grouping actions by source would run the Corner before both Loads.
    g.world.set_block(P + IVec3::X, Block::DIRT);
    g.queue_pulse(P);
    g.queue_load(loader, first);
    g.edit(Action::Update, Entity { mode: Mode::Corner, ..save() });
    g.queue_pulse(P);
    g.queue_load(loader, second);
    g.checkpoint();
    g.reopen();
    g.world.load_test_column(IVec2::ZERO, 64);
    g.server().run_command_blocks(0);
    assert_eq!(g.world.get_block(first), Some(Block::DIRT));
    assert_eq!(g.world.get_block(second), Some(Block::STONE));
    assert_eq!(fs::read(g.file()).unwrap(), disk);
    assert!(!g.world.has_structure_edges());
}

#[test]
fn recovery_keeps_new_pulses_and_does_not_replay_consumed_or_cancelled_ones() {
    let mut g = Game::with_disk_template("recovered-pulses");
    let cloned = P + 4 * IVec3::X;
    let replaced = P + 8 * IVec3::X;
    let later = P + 12 * IVec3::X;
    let target = |p| p + 3 * IVec3::Z;
    for p in [cloned, replaced, later] {
        g.world.set_block(p, Block::STRUCTURE_BLOCK);
    }
    for p in [P, cloned, replaced] {
        g.queue_load(p, target(p));
    }
    // Consuming this Load won't update the preview or otherwise edit its owner.
    g.edit(Action::Update, Entity { mode: Mode::Data, ..save() });
    g.checkpoint();

    let copy = g.world.contents(cloned);
    g.world.set_contents(cloned, &copy);
    g.world.set_block(replaced, Block::AIR);
    g.world.set_block(replaced, Block::STRUCTURE_BLOCK);
    g.server().run_command_blocks(0);
    assert_eq!(g.world.get_block(target(P)), Some(Block::STONE));
    g.world.set_block(target(P), Block::AIR);
    g.queue_load(later, target(later));
    g.world.unload_test_column(IVec2::ZERO);

    // The newer region record reached disk but the next level file didn't.
    g.reopen();
    g.world.load_test_column(IVec2::ZERO, 64);
    g.server().run_command_blocks(0);
    for p in [P, cloned, replaced] {
        assert_eq!(g.world.get_block(target(p)), Some(Block::AIR));
    }
    assert_eq!(g.world.get_block(target(later)), Some(Block::STONE));
    assert!(!g.world.has_structure_edges());
}

#[test]
fn version_one_latches_and_invalid_snapshots_do_not_invent_pulses() {
    let mut g = Game::new("legacy-pulses");
    let load = Entity { mode: Mode::Load, powered: true, ..save() };
    let p = P.to_array();
    let snbt = load.to_snbt();
    let legacy = serde_json::json!({"version": 1, "blocks": [[p, snbt, 1]]});
    g.world.load_structure_blocks(&legacy.to_string());
    assert_eq!(g.settings(), load);
    assert!(!g.world.has_structure_edges());

    let data = Entity { mode: Mode::Data, ..load.clone() };
    let low = Entity { powered: false, ..load.clone() };
    let invalid = serde_json::json!({"version": 1, "blocks": [[p, snbt, 1, [
        [[1, 1], data.to_snbt()], [[1, 2], low.to_snbt()], [[1, 3], "broken"],
        [[2, 4], snbt], [[1, 0], snbt]
    ]]]});
    g.world.load_structure_blocks(&invalid.to_string());
    assert!(!g.world.has_structure_edges());
    assert_eq!(serde_json::from_str::<serde_json::Value>(&g.world.structure_blocks_to_string()).unwrap(), legacy);
}

#[test]
fn restored_pulses_share_the_level_limit_and_are_cancelled_when_cloned_over() {
    let mut g = Game::new("pulse-limit");
    let other = P + 4 * IVec3::X;
    g.world.set_block(other, Block::STRUCTURE_BLOCK);
    let snbt = Entity { powered: true, mode: Mode::Load, ..save() }.to_snbt();
    let pulses = |start| (start..start + 2050).map(|i| ((1, i), &snbt)).collect::<Vec<_>>();
    for (p, start) in [(P, 1), (other, 2051)] {
        let text = serde_json::json!({"version": 1, "blocks": [[p.to_array(), snbt, 1, pulses(start)]]});
        g.world.load_structure_blocks(&text.to_string());
    }
    let saved: serde_json::Value = serde_json::from_str(&g.world.structure_blocks_to_string()).unwrap();
    let counts: Vec<_> =
        saved["blocks"].as_array().unwrap().iter().map(|row| row[3].as_array().unwrap().len()).collect();
    assert_eq!(counts, [2050, 2046]);
    for p in [P, other] {
        let copy = g.world.contents(p);
        g.world.set_contents(p, &copy);
    }
    assert!(!g.world.has_structure_edges());
}

#[test]
fn a_memory_save_survives_a_full_cache_of_unknown_names() {
    let mut g = Game::new("miss-pressure");
    for i in 0..1024 {
        let reply = g.server().run(0, OP, &format!("place template demo:missing_{i} 8 80 9"));
        assert!(reply.errors.iter().any(|e| e.contains("There is no template")), "{reply:?}");
    }
    g.world.set_block(P + IVec3::X, Block::STONE);
    g.edit(Action::Update, save());
    g.pulse();
    assert!(!g.file().exists());
    g.world.set_block(P + IVec3::X, Block::DIRT);
    g.edit(Action::Update, Entity { mode: Mode::Load, offset: IVec3::Z, ..save() });
    g.pulse();
    assert_eq!(g.world.get_block(P + IVec3::Z), Some(Block::STONE));
}

#[test]
fn a_cached_miss_is_local_to_one_server_and_can_be_evicted_by_a_corner() {
    let mut first = Game::new("miss-one");
    let mut second = Game::new("miss-two");
    let load = Entity { mode: Mode::Load, offset: IVec3::Z, ..save() };
    assert!(second.edit(Action::Load, load.clone()).unwrap().contains("not available"));
    first.world.set_block(P + IVec3::X, Block::STONE);
    first.edit(Action::Save, save());
    fs::create_dir_all(second.file().parent().unwrap()).unwrap();
    fs::copy(first.file(), second.file()).unwrap();
    assert!(second.edit(Action::Load, load.clone()).unwrap().contains("not available"));
    second.edit(Action::Update, Entity { mode: Mode::Corner, ..save() });
    second.pulse();
    assert!(second.edit(Action::Load, load).unwrap().starts_with("Structure loaded"));
    assert_eq!(second.world.get_block(P + IVec3::Z), Some(Block::STONE));
}

#[test]
fn integrity_uses_more_than_the_low_32_bits_and_mirroring_preserves_the_origin() {
    let mut g = Game::new("integrity");
    let size = IVec3::new(8, 1, 8);
    for x in 1..=8 {
        for z in 0..8 {
            g.world.set_block(P + IVec3::new(x, 0, z), Block::STONE);
        }
    }
    g.edit(Action::Save, Entity { size, ..save() });
    let mut sample = |seed, y| {
        let offset = IVec3::Y * y;
        let e = Entity {
            mode: Mode::Load,
            offset,
            size,
            strict: true,
            seed,
            mirror: Mirror::FrontBack,
            integrity: 0.5,
            ..save()
        };
        assert_eq!(e.bounds(P), Some((P + offset - IVec3::X * 7, P + offset + IVec3::Z * 7)));
        assert!(g.edit(Action::Load, e).unwrap().starts_with("Structure loaded"));
        (0..64)
            .map(|i| g.world.get_block(P + offset + IVec3::new(-i / 8, 0, i % 8)) == Some(Block::STONE))
            .collect::<Vec<_>>()
    };
    let first = sample(7, 1);
    assert!(first.contains(&false) && first.contains(&true));
    assert_eq!(first, sample(7, 2));
    assert_ne!(first, sample(7 + (1 << 38), 3));
}

#[test]
fn safe_names_and_bounded_wire_records() {
    for id in [
        "",
        "demo:",
        "..",
        "../root",
        "a:/root",
        "c:/x",
        "a:a/../b",
        "demo:bad./file",
        "con:hi",
        "namespace:foo/lpt1.txt",
        "x:com0",
        "x:foo//bar",
        "x:a\\b",
        "A:path",
        "demo:hi:here",
        "hello\0there",
    ] {
        assert_eq!(template_id(id), None, "{id:?}");
    }
    assert_eq!(template_id("arch/roof").as_deref(), Some("minecraft:arch/roof"));
    assert_eq!(template_id(":arch/roof").as_deref(), Some("minecraft:arch/roof"));
    let packet = Packet::StructureBlock("x".repeat(MAX_STRUCTURE_EDIT));
    let bytes = packet.encode().unwrap();
    assert_eq!(bytes[4], 40);
    assert!(
        matches!(Packet::decode(&bytes[4..]), Ok(Packet::StructureBlock(json)) if json=="x".repeat(MAX_STRUCTURE_EDIT))
    );
    assert!(Packet::StructureBlock(String::new()).encode().is_err());
    assert!(Packet::StructureBlock("x".repeat(MAX_STRUCTURE_EDIT + 1)).encode().is_err());
    assert!(Packet::decode(&[40, 255]).is_err());
    assert!(Packet::decode(&[40; MAX_STRUCTURE_EDIT + 2]).is_err());
}

#[test]
fn rejects_invalid_names_and_untrusted_templates_without_overwriting_the_target() {
    let mut g = Game::new("invalid");
    let target = P + IVec3::Z;
    g.world.set_block(target, Block::STONE);
    for name in ["", "../../../escape", "x:con", "test:a//b"] {
        assert_eq!(
            g.edit(Action::Save, Entity { name: name.to_string(), ..save() }).unwrap(),
            format!("Invalid structure name '{name}'")
        );
    }
    assert!(!g.root.join("generated").exists());
    let name = "x".repeat(129);
    assert!(g.edit(Action::Save, Entity { name, ..save() }).is_none());
    assert!(!g.root.join("generated").exists());
    g.edit(Action::Save, save());
    let mut root = binary::read(&fs::read(g.file()).unwrap()).unwrap();
    let invalid = |g: &mut Game| {
        g.packs = PackManager::open(Some(&g.root), &DataPackConfig::default());
        let load = Entity { mode: Mode::Load, offset: IVec3::Z, ..save() };
        assert_eq!(g.edit(Action::Load, load).unwrap(), format!("Structure '{NAME}' is not available"));
        let reply = g.server().run(0, OP, &format!("place template {NAME} 8 80 9"));
        assert!(!reply.errors.is_empty());
        assert_eq!(g.world.get_block(target), Some(Block::STONE));
    };
    fs::write(g.file(), [0x1f, 0x8b]).unwrap();
    invalid(&mut g);
    root.put("size", Tag::List(vec![Tag::Int(49); 3]));
    fs::write(g.file(), binary::write_compressed(&root)).unwrap();
    invalid(&mut g);
    root.put("size", Tag::List(vec![Tag::Int(1); 3]));
    let mut block = Compound::new();
    block.put("state", Tag::Int(0));
    root.put("blocks", Tag::List(vec![Tag::Compound(block.clone())]));
    fs::write(g.file(), binary::write_compressed(&root)).unwrap();
    invalid(&mut g);
    block.put("pos", Tag::List(vec![Tag::Int(i32::MAX); 3]));
    root.put("blocks", Tag::List(vec![Tag::Compound(block)]));
    fs::write(g.file(), binary::write_compressed(&root)).unwrap();
    invalid(&mut g);
    fs::File::create(g.file()).unwrap().set_len((16 << 20) + 1).unwrap();
    invalid(&mut g);
}

#[test]
fn an_interrupted_write_does_not_block_later_saves_or_clobber_other_files() {
    let mut g = Game::new("interrupted");
    let file = g.file();
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let pid = std::process::id();
    let stale = [format!(".structure-{pid}.tmp"), format!(".structure-{pid}-0.tmp")];
    for name in &stale {
        fs::write(file.with_file_name(name), b"incomplete").unwrap();
    }
    assert!(g.edit(Action::Save, save()).unwrap().starts_with("Structure saved"));
    assert!(binary::read(&fs::read(&file).unwrap()).is_ok());
    for name in stale {
        assert_eq!(fs::read(file.with_file_name(name)).unwrap(), b"incomplete");
    }
    assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 3);
}

#[test]
fn failed_resave_preserves_the_previous_file_and_cache() {
    use voxelcraft::world::command_block::IMPULSE;
    let mut g = Game::new("failed-write");
    let at = P + IVec3::X;
    g.world.set_block(at, Block::DIRT);
    g.edit(Action::Save, save());
    let bytes = fs::read(g.file()).unwrap();
    // The command fits a command block, but not a modified UTF-8 NBT string.
    g.world.set_block(at, IMPULSE);
    g.world.command_block_mut(at).unwrap().base.set_command(&"雪".repeat(30_000));
    assert!(g.edit(Action::Save, save()).unwrap().starts_with("Unable"));
    assert_eq!(fs::read(g.file()).unwrap(), bytes);
    g.place(at);
    assert_eq!(g.world.get_block(at), Some(Block::DIRT));
    g.world.set_block(at, Block::STONE);
    assert!(g.edit(Action::Save, save()).unwrap().starts_with("Structure saved"));
    assert_ne!(fs::read(g.file()).unwrap(), bytes);
    g.place(at + IVec3::Z);
    assert_eq!(g.world.get_block(at + IVec3::Z), Some(Block::STONE));
}

#[test]
fn largest_air_box_with_a_marker_at_the_far_edge_can_be_saved_and_reopened() {
    let mut g = Game::new("max-size");
    for c in [IVec2::X, IVec2::Y, IVec2::ONE] {
        g.world.load_test_column(c, 64);
    }
    let size = IVec3::splat(48);
    let far = P + IVec3::X + size - IVec3::ONE;
    g.world.set_block(far, Block::DIRT);
    assert!(g.edit(Action::Save, Entity { size, ..save() }).unwrap().starts_with("Structure saved"));
    g.world.set_block(far, Block::STONE);
    g.packs = PackManager::open(Some(&g.root), &DataPackConfig::default());
    let load = Entity { mode: Mode::Load, strict: true, size, ..save() };
    assert!(g.edit(Action::Load, load).unwrap().starts_with("Structure loaded"));
    assert_eq!(g.world.get_block(far), Some(Block::DIRT));
}

#[cfg(unix)]
#[test]
fn symbolic_links_cannot_redirect_generated_reads_or_writes() {
    use std::os::unix::fs::symlink;
    let mut g = Game::new("links");
    let outside = g.root.join("unrelated");
    fs::create_dir(&outside).unwrap();
    symlink(&outside, g.root.join("generated")).unwrap();
    assert!(g.edit(Action::Save, save()).unwrap().starts_with("Unable"));
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    fs::remove_file(g.root.join("generated")).unwrap();
    g.edit(Action::Save, save());
    let file = outside.join("other.nbt");
    fs::rename(g.file(), &file).unwrap();
    let before = fs::read(&file).unwrap();
    symlink(&file, g.file()).unwrap();
    g.packs = PackManager::open(Some(&g.root), &DataPackConfig::default());
    assert!(g.packs.generated_templates().is_empty());
    assert!(g.edit(Action::Load, Entity { mode: Mode::Load, ..save() }).unwrap().contains("not available"));
    assert!(g.edit(Action::Save, save()).unwrap().starts_with("Unable"));
    assert_eq!(fs::read(&file).unwrap(), before);
}

#[test]
fn edited_and_replaced_entities_in_a_newer_region_record_supersede_stale_level_data() {
    let root = common::world_dir("structure-block", "recovery");
    let fresh = || World::new_headless(Arc::new(Generator::new(1)), Default::default(), 2);
    let mut world = fresh();
    let (store, _) = RegionStore::open(&root, true).unwrap();
    world.attach_regions(store, Some(Default::default()), 0, true);
    world.load_test_column(IVec2::ZERO, 64);
    assert!(world.set_block(P, Block::STRUCTURE_BLOCK));
    world.set_structure_block(P, save());
    let initial = world.structure_serial(P).unwrap();
    let other = P + 3 * IVec3::X;
    world.set_block(other, Mode::Data.block());
    let other_serial = world.structure_serial(other).unwrap();
    let latched = P + IVec3::Z * 3;
    world.set_block(latched, Mode::Data.block());
    world.save_records(Vec::new());
    let owned = World::parse_region_chunks(&world.region_chunks_to_string());
    let old_level = world.structure_blocks_to_string();
    let generation = world.save_generation();

    assert!(world.set_block(P, Block::AIR));
    assert!(world.set_block(P, Block::STRUCTURE_BLOCK));
    assert!(!world.structure_serial(P).unwrap().is(initial));
    let replacement = Entity {
        mode: Mode::Corner,
        name: "demo:replaced".into(),
        powered: true,
        metadata: "new".into(),
        ..Entity::default()
    };
    world.set_structure_block(P, replacement.clone());
    let edited = Entity { mode: Mode::Data, metadata: "after save".into(), ..Entity::default() };
    world.set_structure_block(other, edited.clone());
    assert!(world.structure_serial(other).unwrap().is(other_serial));
    world.set_block(latched + IVec3::Z, REDSTONE_BLOCK);
    assert!(world.structure_block(latched).unwrap().powered);
    world.unload_test_column(IVec2::ZERO);
    world.flush_regions().unwrap();
    drop(world);

    let (store, damage) = RegionStore::open(&root, true).unwrap();
    assert!(damage.is_empty());
    let mut reopened = fresh();
    reopened.attach_regions(store, Some(owned), generation, true);
    reopened.load_structure_blocks(&old_level);
    reopened.load_test_column(IVec2::ZERO, 64);
    assert_eq!(reopened.structure_block(P), Some(&replacement));
    assert_eq!(reopened.structure_block(other), Some(&edited));
    assert!(reopened.structure_block(latched).unwrap().powered);
    assert!(!reopened.has_structure_edges());
    drop(reopened);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn attached_decor_vehicle_storage_and_projectiles_survive_a_file_round_trip() {
    use voxelcraft::entity::Arrow;
    use voxelcraft::entity::decor::{Decor, Kind};
    use voxelcraft::entity::tnt::PrimedTnt;
    let mut g = Game::new("more-entities");
    let source = P + IVec3::X;
    let at = source.as_dvec3() + 0.5;
    let stack = Stack::new(Item::DIAMOND, 4);
    let mut stand = Decor::dispensed_stand(source, 90.);
    stand.armor[0] = Some(stack);
    g.entities.decor.push(stand);
    assert!(g.entities.place_decor(&g.world, Item::GLOW_ITEM_FRAME, P, IVec3::X, 0., &[]).flatten().is_some());
    let frame = g.entities.decor.last_mut().unwrap();
    frame.item = Some(Stack::new(Item::DIAMOND, 1));
    frame.rotation = 5;
    g.entities.spawn_cart(CartKind::Chest, at);
    g.entities.minecarts[0].slots[4] = Some(stack);
    g.entities.spawn_cart(CartKind::Boat { wood: 0, chest: true }, at);
    g.entities.minecarts[1].slots[3] = Some(stack);
    g.entities.spawn_cart(CartKind::CommandBlock, at);
    g.entities.minecarts[2].command_block.set_command("say from a cart");
    g.entities.tnt.push(PrimedTnt::new(at, DVec3::Y, 2.0));
    g.entities.crystals.spawn(at, None, false, false);
    g.entities.arrows.push(Arrow::dispensed(at, DVec3::Y * 3.));
    assert!(g.edit(Action::Save, Entity { ignore_entities: false, ..save() }).unwrap().starts_with("Structure saved"));
    g.packs = PackManager::open(Some(&g.root), &DataPackConfig::default());
    let offset = IVec3::new(0, 3, 5);
    let dst = P + offset;
    let load = Entity { mode: Mode::Load, ignore_entities: false, offset, rotation: Rotation::Clockwise90, ..save() };
    assert!(g.edit(Action::Load, load).unwrap().starts_with("Structure loaded"));
    assert_eq!(g.entities.minecarts[3].slots[4], Some(stack));
    assert_eq!(g.entities.minecarts[4].slots[3], Some(stack));
    assert_eq!(g.entities.minecarts[5].command_block.command, "say from a cart");
    assert_eq!(g.entities.decor[2].armor[0], Some(stack));
    let frame = &g.entities.decor[3];
    assert_eq!(frame.kind, Kind::Frame { glow: true });
    assert_eq!((frame.cell, frame.facing, frame.rotation), (dst, IVec3::Z, 5));
    assert_eq!(frame.item, Some(Stack::new(Item::DIAMOND, 1)));
    assert_eq!(g.entities.tnt[1].fuse, 2.);
    assert_eq!(g.entities.arrows[1].velocity(), DVec3::Y * 3.);
    assert_eq!(g.entities.crystals.list[1].pos, dst.as_dvec3() + 0.5);
    assert!(!g.entities.crystals.list[1].show_bottom);
}
