//! v1.13 Track 1 (DEF-06): worlds with mod content through saves. A process
//! has one set of mods, so each step here is a process of its own on the
//! same world folder: with the mods, without them, and with others beside
//! them that shift every number. What a world says of itself, in names,
//! must be the same in all of them.

#[path = "mod_content/gems.rs"]
mod gems;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use glam::{DVec3, IVec2, IVec3};
use voxelcraft::content::bundle;
use voxelcraft::entity::{Entities, ItemEntity, Mob, MobKind, PlayerId};
use voxelcraft::inventory::components::Payload;
use voxelcraft::inventory::{Inventory, Stack, stack_to_string};
use voxelcraft::item::Item;
use voxelcraft::mods::content::{self, ContentPack, saved};
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::session::mining::Outcome;
use voxelcraft::world::block::Block;
use voxelcraft::world::region::{REGION_DIR, RegionStore};
use voxelcraft::world::storage::{LevelInfo, Storage};
use voxelcraft::world::terrain::Generator;
use voxelcraft::world::{GENERATION_KEY, REGION_KEY, World, redstone_blocks as r};

const STEP: &str = "VOXELCRAFT_MOD_SAVES_STEP";
const DIR: &str = "VOXELCRAFT_MOD_SAVES_DIR";

/// Where the test builds: in the sky, over two chunks.
const Y: i32 = 146;
const CHEST: IVec3 = IVec3::new(3, Y, 3);
const SECOND: IVec3 = IVec3::new(40, Y, 3);
const PISTON: IVec3 = IVec3::new(4, Y, 20);
/// Whose block the player without the mod digs up.
const DUG: IVec3 = IVec3::new(10, Y, 10);

fn block(id: &str) -> Block {
    Block::from_name(id).unwrap_or_else(|| panic!("no block {id}"))
}

fn item(id: &str) -> Item {
    Item::from_name(id).unwrap_or_else(|| panic!("no item {id}"))
}

struct Game {
    dir: PathBuf,
    world: World,
    entities: Entities,
    inventory: Inventory,
    props: BTreeMap<String, String>,
}

impl Game {
    /// Opens the world as the game does; nothing of it is loaded yet.
    fn open(dir: &Path) -> Self {
        let storage = Storage::new(dir);
        let props = if storage.exists() { storage.load_level().unwrap().props } else { BTreeMap::new() };
        let mut world = World::new_headless(Arc::new(Generator::new(7)), storage.load_chunks().unwrap(), 1);
        let (store, damage) = RegionStore::open(dir.join(REGION_DIR), true).unwrap();
        assert!(damage.is_empty());
        let owned = props.get(REGION_KEY).map(|t| World::parse_region_chunks(t));
        let generation = props.get(GENERATION_KEY).and_then(|g| g.parse().ok()).unwrap_or(0);
        world.attach_regions(store, owned, generation, true);
        let text = |key: &str| props.get(key).map_or("", String::as_str);
        world.load_redstone(text("redstone"));
        world.load_automation(text("automation"));
        world.load_falling_with_motion(text("falling"), text("falling_motion"));
        world.load_furnaces(text("furnaces"));
        world.load_chests(text("chests"));
        let mut entities = Entities::new(7);
        entities.load_props(&props);
        if let Some(t) = props.get("stored_index") {
            entities.load_stored_index(t);
        }
        let inventory = match props.get("inventory") {
            Some(text) => Inventory::deserialize(text).expect("inventory"),
            None => Inventory::default(),
        };
        Self { dir: dir.to_owned(), world, entities, inventory, props }
    }

    fn load(&mut self) {
        for (x, z) in (-1..=2).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            self.world.load_test_column(IVec2::new(x, z), 60);
        }
        self.entities.sync_chunk_entities(&mut self.world);
    }

    /// Saves as the game does, into region files and the level file.
    fn save(mut self) {
        let stored = self.entities.take_stored_batches(&mut self.world);
        self.world.save_records(stored);
        let w = &self.world;
        let mut props = self.props;
        for (key, text) in [
            ("redstone", w.redstone_to_string()),
            ("automation", w.automation_to_string()),
            ("falling", w.falling_to_string()),
            ("falling_motion", w.falling_motion_to_string()),
            ("furnaces", w.furnaces_to_string()),
            ("chests", w.chests_to_string()),
            ("inventory", self.inventory.serialize()),
            (REGION_KEY, w.region_chunks_to_string()),
            (GENERATION_KEY, w.save_generation().to_string()),
            ("stored_index", self.entities.stored_index_to_string()),
        ] {
            props.insert(key.into(), text);
        }
        self.entities.save_props(&mut props);
        let level = LevelInfo { seed: 7, player: None, props };
        let writer = Storage::new(&self.dir);
        w.regions().unwrap().after_writes(move || {
            writer.save_level(&level)?;
            writer.retire_chunks_file()
        });
        self.world.flush_regions().unwrap();
        assert!(self.world.take_region_errors().is_empty());
    }

    fn name_at(&self, p: IVec3) -> String {
        let b = self.world.get_block(p).unwrap();
        let name = self.world.missing_block_name(p, b).or_else(|| saved::state_name(b));
        name.unwrap_or_else(|| b.name().to_owned())
    }

    /// Everything the test put into the world, in names.
    fn describe(&self) -> String {
        let mut out = String::new();
        let mut line = |text: String| {
            out.push_str(&text);
            out.push('\n');
        };
        for (x, z) in (0..64).flat_map(|x| (0..32).map(move |z| (x, z))) {
            for y in Y - 1..Y + 6 {
                let p = IVec3::new(x, y, z);
                if self.world.get_block(p) != Some(Block::AIR) {
                    line(format!("{p} {}", self.name_at(p)));
                }
            }
        }
        for at in [CHEST, SECOND] {
            for (i, s) in self.world.chest(at).expect("a chest").slots.iter().enumerate().filter(|(_, s)| s.is_some()) {
                line(format!("chest {at} {i} {}", stack_to_string(*s)));
            }
        }
        line(self.inventory.serialize());
        let mut items: Vec<String> = self.entities.items.iter().map(|e| stack_to_string(Some(e.stack))).collect();
        items.sort();
        line(format!("dropped {items:?}"));
        for m in self.entities.mobs.iter().filter(|m| m.kind == MobKind::Enderman) {
            line(format!("carried {:?}", m.carried_block.map(saved::block_text)));
        }
        line(self.world.falling_to_string());
        let moving = self.world.redstone_to_string() + &self.world.automation_to_string();
        let parts: Vec<&str> = moving.split(['|', ';', '\n']).filter(|t| t.contains("gems.")).collect();
        line(format!("moving {parts:?}"));
        out
    }

    fn mod_cells(&self) -> Vec<Block> {
        let cells = (0..64).flat_map(|x| (0..32).flat_map(move |z| (Y - 1..Y + 6).map(move |y| IVec3::new(x, y, z))));
        cells.filter_map(|p| self.world.get_block(p)).filter(|b| content::owns_state(b.0)).collect()
    }

    fn stacks(&self) -> Vec<Stack> {
        let chests = [CHEST, SECOND].into_iter().flat_map(|p| self.world.chest(p).unwrap().slots);
        let dropped = self.entities.items.iter().map(|e| Some(e.stack));
        let mut all: Vec<Stack> = chests.chain(self.inventory.slots).chain(dropped).flatten().collect();
        let mut i = 0;
        while i < all.len() {
            if let Some(Payload::Bundle(inside)) = all[i].payload.map(|p| p.get()) {
                all.extend(inside);
            }
            i += 1;
        }
        all
    }
}

/// Fills a new world with one of everything a mod can leave in it.
fn build(dir: &Path) {
    let mut g = Game::open(dir);
    g.load();
    let mut at = IVec3::new(1, Y, 14);
    for ty in content::blocks().iter().filter(|t| t.id.starts_with("gems:") && !t.def.gravity) {
        for b in ty.states() {
            g.world.set_block(at, b);
            at.x += 2;
            if at.x > 60 {
                at = IVec3::new(1, Y, at.z + 2);
            }
        }
    }
    g.world.set_block(DUG, content::with_property(block("gems:lamp"), "lit", "true").unwrap());
    for at in [CHEST, SECOND] {
        g.world.set_block(at, Block::CHEST);
        assert!(g.world.chest(at).is_some());
    }
    let mut worn = Stack::new(item("gems:ruby_pickaxe"), 1);
    worn.damage = 33;
    worn.name = voxelcraft::inventory::StackName::new("Digger").unwrap();
    worn.enchants = worn.enchants.with(voxelcraft::enchant::Enchantment::Efficiency, 3);
    let ruby = Stack::new(item("gems:ruby"), 9);
    let ore = Stack::new(block("gems:ruby_ore"), 5);
    let inner = Stack::new(bundle::BUNDLE, 1).with_payload(Payload::Bundle(vec![ruby, Stack::new(Item::STICK, 2)]));
    let full = Stack::new(bundle::BUNDLE, 1).with_payload(Payload::Bundle(vec![ore, inner, worn]));
    let jam = Stack::new(item("gems:jam"), 16);
    for (i, s) in [worn, ruby, ore, full, jam, Stack::new(Item::DIAMOND, 3)].into_iter().enumerate() {
        assert!(g.world.set_chest_slot(CHEST, i, Some(s)));
        g.inventory.slots[i + 2] = Some(s);
    }
    let mut rng = voxelcraft::entity::Rng::new(3);
    let high = DVec3::new(5.5, 150.0, 5.5);
    g.entities.items.push(ItemEntity::new(ruby, high, DVec3::ZERO, 1.0, &mut rng));
    g.entities.items.push(ItemEntity::new(full, high + DVec3::X * 4.0, DVec3::ZERO, 1.0, &mut rng));
    let mut enderman = Mob::new(MobKind::Enderman, DVec3::new(12.5, Y as f64, 25.5), 0.0);
    enderman.carried_block = Some(content::with_property(block("gems:pillar"), "axis", "x").unwrap());
    enderman.persistent = true;
    g.entities.mobs.push(enderman);
    // Falling, and pushed by a piston that is still moving.
    g.world.set_block(IVec3::new(20, Y + 5, 3), block("gems:ruby_sand"));
    assert_eq!(g.world.falling_blocks().len(), 1);
    g.world.set_block(PISTON, r::piston(2, true, false));
    g.world.set_block(PISTON + IVec3::X, content::with_property(block("gems:lamp"), "colour", "blue").unwrap());
    g.world.set_block(PISTON - IVec3::X, r::REDSTONE_BLOCK);
    g.world.tick_redstone();
    assert_eq!(g.world.get_block(PISTON + IVec3::X * 2), Some(r::MOVING), "saved mid-push");
    let text = g.describe();
    for want in ["gems:lamp[colour=blue,facing=south,lit=true]", "gems.pillar/axis.x", "gems.ruby_sand,", "gems.lamp/"]
    {
        assert!(text.contains(want), "{want}:\n{text}");
    }
    std::fs::write(dir.join("expected.txt"), text).unwrap();
    g.save();
}

fn expected(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("expected.txt")).unwrap()
}

/// Two texts of many lines, compared so that a failure shows the line.
fn same(got: &str, want: &str) {
    for (g, w) in got.lines().zip(want.lines()) {
        assert_eq!(g, w);
    }
    assert_eq!(got.lines().count(), want.lines().count());
}

/// Opens and saves without loading a chunk, so that every block entity and
/// entity goes from the level file to its chunk's record.
fn park(dir: &Path) {
    Game::open(dir).save();
}

/// Plays a while without the mod: everything it left can be seen, dug up and
/// carried about, and none of it changes.
fn play_without(dir: &Path) {
    let mut g = Game::open(dir);
    g.load();
    same(&g.describe(), &expected(dir));
    assert!(g.mod_cells().iter().all(|&b| saved::is_missing(b) && b.is_opaque()));
    let stacks = g.stacks();
    let gone: Vec<&'static str> = stacks.iter().filter_map(Stack::missing).collect();
    assert!(gone.len() >= 10 && gone.iter().all(|id| id.starts_with("gems:")), "{gone:?}");
    assert!(stacks.iter().all(|s| !content::owns_item(s.item.0) || s.missing().is_some()));

    // Dig one up by hand.
    let name = g.name_at(DUG);
    assert_eq!(name, "gems:lamp[colour=red,facing=north,lit=true]");
    let mut player = PlayerSession::new(PlayerId(3), DUG.as_dvec3() + DVec3::new(-1.5, -1.0, 0.5));
    player.player.on_ground = true;
    g.world.drops.clear();
    let mut mined = false;
    for _ in 0..400 {
        let out = player.tick_mining(0, &mut g.world, &mut g.entities, &GameRules::default()).unwrap();
        mined |= matches!(out, Outcome::Broken { cell, .. } if cell == DUG);
        if mined {
            break;
        }
    }
    assert!(mined, "a placeholder can be aimed at and broken");
    let dug: Vec<Stack> = g.world.drops.drain(..).map(|(_, s)| s).collect();
    assert_eq!(dug.iter().map(Stack::missing).collect::<Vec<_>>(), [Some("gems:lamp")]);
    // Into another chest, with what the first one had.
    assert!(g.world.set_chest_slot(SECOND, 7, Some(dug[0])));
    for i in 0..5 {
        let stack = g.world.chest(CHEST).unwrap().slots[i];
        assert!(g.world.set_chest_slot(CHEST, i, None) && g.world.set_chest_slot(SECOND, i, stack));
    }
    // An ordinary edit beside the placeholders.
    g.world.set_block(DUG, Block::GOLD_BLOCK);
    // What the piston pushes arrives, and pistons leave it alone after that.
    for _ in 0..4 {
        g.world.tick_redstone();
    }
    assert_eq!(g.name_at(PISTON + IVec3::X * 2), "gems:lamp[colour=blue,facing=north,lit=false]");
    g.world.set_block(PISTON - IVec3::X, Block::AIR);
    for _ in 0..8 {
        g.world.tick_redstone();
    }
    assert_eq!(g.name_at(PISTON + IVec3::X * 2), "gems:lamp[colour=blue,facing=north,lit=false]", "it stayed");
    std::fs::write(dir.join("expected.txt"), g.describe()).unwrap();
    g.save();
}

/// The mods are back, and all of it is what it was.
fn check_back(dir: &Path) {
    let mut g = Game::open(dir);
    g.load();
    same(&g.describe(), &expected(dir));
    let cells = g.mod_cells();
    assert!(cells.len() > 30 && cells.iter().all(|&b| content::block_type(b).is_some()));
    let stacks = g.stacks();
    assert!(stacks.iter().all(|s| s.item != content::MISSING_ITEM));
    // The dug-up placeholder is a lamp again, and stacks as one.
    let lamp = g.world.chest(SECOND).unwrap().slots[7].unwrap();
    assert_eq!(lamp, Stack::new(block("gems:lamp"), 1));
    let pick = g.world.chest(SECOND).unwrap().slots[0].unwrap();
    assert_eq!((pick.item, pick.damage, pick.display_name()), (item("gems:ruby_pickaxe"), 33, "Digger"));
    // The falling block lands as itself.
    for _ in 0..4000 {
        g.world.tick_falling(0.05);
    }
    assert!(g.world.falling_blocks().is_empty());
    let sand = block("gems:ruby_sand");
    assert!((60..Y + 6).any(|y| g.world.get_block(IVec3::new(20, y, 3)) == Some(sand)));
}

/// A later version of the mod: properties are matched by name and value.
fn check_changed(dir: &Path) {
    let mut g = Game::open(dir);
    g.load();
    assert_eq!(content::mods()[0].version, "2.0.0");
    // `colour` is gone, `power` is new, `lit` changed its default.
    assert_eq!(g.name_at(DUG), "gems:lamp[facing=north,lit=true,power=low]");
    let lamps: Vec<Block> = g.mod_cells().into_iter().filter(|b| b.name() == "gems:lamp").collect();
    for facing in ["north", "south", "west", "east"] {
        for lit in ["true", "false"] {
            let is = |b: &&Block| {
                content::property(**b, "facing") == Some(facing) && content::property(**b, "lit") == Some(lit)
            };
            assert!(lamps.iter().filter(is).count() >= 2, "{facing} {lit}");
        }
    }
    // A block the mod no longer has waits as any missing one does.
    let marker = |b: &Block| saved::is_missing(*b) && saved::block_id(*b) == Some("gems:air_marker");
    assert_eq!(g.mod_cells().iter().filter(|b| marker(b)).count(), 1);
    // Its jam stacks to 2 now; the 16 that were there stay.
    let jam = g.world.chest(CHEST).unwrap().slots[4].unwrap();
    assert_eq!((jam.item, jam.count, jam.item.max_stack()), (item("gems:jam"), 16, 2));
    let mut slots = [Some(jam), None, Some(Stack::new(jam.item, 1))];
    assert_eq!(voxelcraft::inventory::move_into(Stack::new(jam.item, 2), &mut slots, &[0, 1, 2]), None);
    assert_eq!(slots.map(|s| s.unwrap().count), [16, 1, 2]);
    // They can be held like any stack.
    let mut player = PlayerSession::new(PlayerId(3), DUG.as_dvec3() + DVec3::new(-1.5, -1.0, 0.5));
    player.inventory.slots[0] = Some(jam);
    assert!(player.tick_mining(0, &mut g.world, &mut g.entities, &GameRules::default()).is_ok());
    g.save();
}

/// Uses up every placeholder but the ones kept for loose blocks.
fn crowd() {
    let mut n = 0;
    while saved::state_from_name(&format!("far:block_{n}"), saved::Keep::Cell).is_ok() {
        n += 1;
    }
    assert!(n > 1000 && saved::placeholders_ran_out());
}

#[test]
fn worker() {
    let (Ok(step), Ok(dir)) = (std::env::var(STEP), std::env::var(DIR)) else { return };
    let dir = PathBuf::from(dir);
    let load = |packs: &[ContentPack]| {
        gems::load(packs);
    };
    match step.as_str() {
        "build" => {
            load(&[gems::gems()]);
            build(&dir);
        }
        "park" => {
            load(&[gems::gems()]);
            park(&dir);
        }
        "without" => {
            load(&[]);
            play_without(&dir);
        }
        "park_without" => {
            load(&[]);
            park(&dir);
        }
        "crowded" => {
            load(&[]);
            crowd();
            play_without(&dir);
        }
        "shifted" => {
            load(&[gems::gems(), gems::alloys()]);
            assert_ne!(content::find_block("gems:lamp").unwrap().default_state().0, content::FIRST_STATE + 1);
            check_back(&dir);
        }
        "changed" => {
            load(&[gems::gems_changed()]);
            check_changed(&dir);
        }
        "nothing_new" => {
            load(&[gems::gems()]);
            let mut g = Game::open(&dir);
            g.load();
            same(&g.describe(), &expected(&dir));
        }
        other => panic!("{other}"),
    }
}

fn run(name: &str, steps: &[&str]) {
    let dir = std::env::temp_dir().join(format!("voxelcraft-mod-saves-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (i, step) in steps.iter().enumerate() {
        let out = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "worker", "--nocapture"])
            .env(STEP, step)
            .env(DIR, &dir)
            .output()
            .unwrap();
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        assert!(out.status.success(), "step {i} {step}:\n{}\n{}", text(&out.stdout), text(&out.stderr));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_world_survives_a_mod_going_away_and_coming_back_with_other_numbers() {
    run("away", &["build", "without", "shifted"]);
}

/// The same with everything in the chunks' own records in between.
#[test]
fn the_same_holds_for_what_unloaded_chunks_store() {
    run("parked", &["build", "park", "nothing_new", "without", "park_without", "shifted"]);
}

/// With no placeholder left, the names go beside the chunk.
#[test]
fn a_world_survives_having_no_placeholders_left() {
    run("crowded", &["build", "crowded", "shifted"]);
}

#[test]
fn a_changed_block_keeps_the_properties_it_still_has() {
    run("changed", &["build", "changed"]);
}
