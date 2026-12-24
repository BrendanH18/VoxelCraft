//! v1.14: `/summon` with NBT makes a mob no spawn has touched
//! (`SummonCommand.createEntity` runs `finalizeSpawn` only without any), and
//! a saddle or an animal's armour is reached by its slot like other gear.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{LevelRef, PlayerRef, Reply, Server};
use voxelcraft::entity::equipment::Slot;
use voxelcraft::entity::{Entities, Mob, MobKind, PlayerId};
use voxelcraft::item::Item;
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

/// A host "Ada" in an empty sky.
struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
}

impl Game {
    fn new() -> Self {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let mut world = World::new_headless(Arc::new(Generator::new(1)), saved, 2);
        let loaded = |world: &World| {
            [-1, 0, 1].iter().all(|x| [-1, 0, 1].iter().all(|z| world.is_loaded(IVec3::new(x * 16, 150, z * 16))))
        };
        for _ in 0..10_000 {
            world.update(FEET);
            if loaded(&world) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(loaded(&world));
        let host = PlayerSession::new(PlayerId::HOST, FEET);
        Self { world, entities: Entities::new(1), rules: GameRules::default(), players: vec![("Ada", host)] }
    }

    fn run(&mut self, line: &str) -> Reply {
        self.command(line, false)
    }

    fn command(&mut self, line: &str, peaceful: bool) -> Reply {
        let players =
            self.players.iter_mut().map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let players = players.collect();
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players, Dimension::Overworld, levels, &self.rules, 7);
        server.peaceful = peaceful;
        server.run(0, PermissionLevel::Owners, line)
    }

    /// The feedback of a command that works.
    #[track_caller]
    fn ok(&mut self, line: &str) -> String {
        let reply = self.run(line);
        assert_eq!(reply.errors, Vec::<String>::new(), "{line}");
        reply.feedback.join("\n")
    }

    fn last(&self) -> &Mob {
        self.entities.mobs.last().expect("a mob")
    }
}

#[test]
fn cubes_load_size_before_health_and_keep_damage_when_resized() {
    let mut g = Game::new();
    for (kind, full, small) in [("slime", 25., 4.), ("magma_cube", 25., 4.), ("sulfur_cube", 20., 8.)] {
        g.ok(&format!("summon {kind} ~ ~ ~ {{Size:4}}"));
        assert_eq!((g.last().size, g.last().health), (5, full), "{kind}");
        g.ok(&format!("data merge entity @e[type={kind},limit=1] {{Size:1}}"));
        assert_eq!((g.last().size, g.last().health), (2, small));
        g.ok(&format!("data merge entity @e[type={kind},limit=1] {{Size:3}}"));
        assert_eq!((g.last().size, g.last().health), (4, small));
        g.ok(&format!("summon {kind} ~ ~ ~ {{Size:3,Health:13f}}"));
        assert_eq!((g.last().size, g.last().health), (4, 13.));
    }
}

#[test]
fn giant_summons_use_the_mob_registry_and_select_the_full_box() {
    use voxelcraft::commands::suggestions_with;
    for root in ["/summon gi", "/execute summon gi", "/summon minecraft:gi", "/kill @e[type=gi"] {
        let (at, names) = suggestions_with(root, &[], &Default::default(), PermissionLevel::Owners, false).unwrap();
        assert!(names.iter().any(|name| format!("{}{name}", &root[..at]) == format!("{root}ant")));
    }
    let mut g = Game::new();
    for line in ["summon giant", "execute summon giant run say hello"] {
        assert_eq!(g.command(line, true).errors, ["Monsters cannot be summoned in Peaceful difficulty"]);
    }
    assert!(g.entities.mobs.is_empty());
    assert_eq!(g.ok("summon minecraft:giant"), "Summoned new Giant");
    let m = g.last();
    assert_eq!((m.kind, m.pos, m.health), (MobKind::Giant, FEET, 100.0));
    assert!(!m.persistent && !m.is_baby() && m.equipment.is_empty());
    assert_eq!(m.yaw, std::f32::consts::FRAC_PI_2);
    assert!((m.eye_position().y - FEET.y - 10.44).abs() < 1e-6);
    for (id, value) in [
        ("max_health", "100.0"),
        ("movement_speed", "0.5"),
        ("attack_damage", "50.0"),
        ("camera_distance", "16.0"),
        ("follow_range", "16.0"),
    ] {
        let got = g.ok(&format!("attribute @e[type=minecraft:giant,limit=1] {id} base get"));
        assert!(got.ends_with(&format!(" is {value}")), "{got}");
    }
    // The selector clips the far corner at head height, well above its feet.
    g.ok("tag @e[type=giant,x=10,y=161,z=10,dx=0,dy=0,dz=0] add tall");
    assert!(g.last().tags.has("tall"));
    assert!(!g.run("tag @e[type=giant,x=10,y=162,z=10,dx=0,dy=0,dz=0] add above").errors.is_empty());
    g.ok("execute positioned 2 151 3 summon giant run tag @s add second");
    assert_eq!(g.last().pos, DVec3::new(2.5, 151.0, 3.5));
    assert!(g.last().tags.has("second") && !g.entities.mobs[0].tags.has("second"));
}

#[test]
fn giant_nbt_keeps_its_equipment_and_facing_without_zombie_age() {
    let mut g = Game::new();
    g.ok(concat!(
        "summon giant ~ ~ ~ {Pos:[1d,2d,3d],Rotation:[45f,15f],Age:-100,IsBaby:1b,Health:83f,",
        r#"CustomName:"Atlas",PersistenceRequired:1b,Tags:["guard"],"#,
        r#"equipment:{mainhand:{id:"minecraft:bow"},offhand:{id:"minecraft:apple"}}}"#,
    ));
    let m = g.last();
    assert_eq!((m.pos, m.health, m.shown_name()), (FEET, 83.0, "Atlas".into()));
    assert!(m.persistent && !m.is_baby());
    assert_eq!(m.equipment.get(Slot::MainHand).unwrap().item, Item::BOW);
    assert_eq!(m.equipment.get(Slot::OffHand).unwrap().item, Item::APPLE);
    assert_eq!(m.yaw, 135_f32.to_radians());
    assert_eq!((m.body_yaw, m.head_yaw, m.head_pitch), (m.yaw, 0.0, -15_f32.to_radians()));
    assert_eq!(m.render_pose(0.0)[..3], m.pose_values()[..3]);
    g.ok("tp @e[type=minecraft:giant,name=Atlas,tag=guard] 4 151 4 -45 0");
    let m = g.last();
    assert_eq!(m.yaw, std::f32::consts::FRAC_PI_4);
    assert_eq!((m.body_yaw, m.head_yaw, m.head_pitch), (m.yaw, 0.0, 0.0));
    assert_eq!(m.render_pose(0.0)[..3], m.pose_values()[..3]);
}

/// Coats, horns, strength, gear and age are rolled by the spawn: with NBT
/// each mob is its kind's plain one, whatever the world's random numbers.
#[test]
fn summon_with_nbt_rolls_nothing() {
    let mut g = Game::new();
    let plain = |g: &mut Game, id: &str, check: &dyn Fn(&Mob) -> bool| {
        for i in 0..40 {
            g.ok(&format!("summon {id} ~ ~ ~ {{Tags:[\"t\"]}}"));
            assert!(check(g.last()), "{id}, number {i}");
            g.entities.mobs.clear();
        }
    };
    plain(&mut g, "parrot", &|m| m.animal.as_ref().unwrap().variant == 0);
    plain(&mut g, "rabbit", &|m| m.animal.as_ref().unwrap().variant == 0);
    plain(&mut g, "sheep", &|m| m.wool_color == voxelcraft::color::DyeColor::White);
    plain(&mut g, "goat", &|m| {
        let a = m.animal.as_ref().unwrap();
        a.horns == 2 && !a.screaming
    });
    let mount = |m: &Mob| {
        let s = m.mount.as_ref().unwrap();
        (s.variant, s.marking, m.health, s.max_health, s.speed as f32, s.jump)
    };
    plain(&mut g, "horse", &|m| mount(m) == (0, 0, 53.0, 53.0, 0.225, 0.7));
    plain(&mut g, "llama", &|m| mount(m) == (0, 0, 53.0, 53.0, 0.175, 0.5) && m.mount.as_ref().unwrap().strength == 1);
    for id in ["zombie", "husk", "drowned", "zombie_villager", "skeleton", "stray", "piglin"] {
        plain(&mut g, id, &|m| !m.is_baby() && m.equipment.is_empty() && !m.persistent);
    }
    plain(&mut g, "hoglin", &|m| !m.is_baby());
    plain(&mut g, "slime", &|m| m.size == 1);
    // The NBT still has its say, and an animal still stays.
    g.ok("summon zombie ~ ~ ~ {IsBaby:1b,equipment:{mainhand:{id:\"minecraft:stone_sword\"}}}");
    assert!(g.last().is_baby() && g.last().equipment.get(Slot::MainHand).is_some());
    g.ok("summon cow ~ ~ ~ {Tags:[\"t\"]}");
    assert!(g.last().persistent);
    // Without NBT the spawn's rolls stand.
    g.entities.mobs.clear();
    for _ in 0..40 {
        g.ok("summon parrot ~ ~ ~");
    }
    assert!(g.entities.mobs.iter().any(|m| m.animal.as_ref().unwrap().variant != 0));
    g.ok("summon skeleton ~ ~ ~");
    assert_eq!(g.last().equipment.get(Slot::MainHand).map(|s| s.item), Some(Item::BOW));
}

/// A horse summoned with NBT has Java's 53 health, which its chunk keeps.
#[test]
fn a_horse_of_53_health_is_saved() {
    use voxelcraft::entity::mounts::State;
    let mut g = Game::new();
    g.ok("summon horse ~ ~ ~ {Tags:[\"t\"]}");
    let s = g.last().mount.as_ref().unwrap();
    let kept = State::load(MobKind::Horse, &s.save()).expect("the horse loads");
    assert_eq!((kept.max_health, kept.speed, kept.jump), (s.max_health, s.speed, s.jump));
}

/// `/summon`, `/data` and `/item` put a saddle and body armour where the
/// mob wears, shows and drops it, and read it there.
#[test]
fn saddles_and_animal_armour_are_worn() {
    let mut g = Game::new();
    let own = |m: &Mob| match m.kind {
        MobKind::Wolf => [None, m.wolf_armor.as_ref().unwrap().armor].map(|s| s.map(|s| s.item)),
        _ => [0, 1].map(|i| m.mount.as_ref().unwrap().slots[i].map(|s| s.item)),
    };
    for (id, saddle, body) in [
        ("wolf", None, Some(("wolf_armor", Item::WOLF_ARMOR))),
        ("horse", Some("saddle"), Some(("diamond_horse_armor", Item::DIAMOND_HORSE_ARMOR))),
        (
            "happy_ghast",
            None,
            Some(("red_harness", voxelcraft::content::harness::harness(voxelcraft::color::DyeColor::Red))),
        ),
        ("pig", Some("saddle"), None),
    ] {
        g.entities.mobs.clear();
        let put = |slot: &str, id: &str| format!("{slot}:{{id:\"minecraft:{id}\",count:1}}");
        let gear: Vec<_> =
            saddle.map(|s| put("saddle", s)).into_iter().chain(body.map(|(b, _)| put("body", b))).collect();
        let want = [saddle.map(|_| Item::SADDLE), body.map(|(_, item)| item)];
        g.ok(&format!("summon {id} ~ ~ ~ {{equipment:{{{}}}}}", gear.join(",")));
        assert_eq!(own(g.last()), want, "{id} wears it");
        assert!(g.last().equipment.is_empty(), "{id}: nothing twice");

        // `/data` lists what it wears, however it came by it, and takes it off.
        for (slot, name) in [("saddle", saddle), ("body", body.map(|b| b.0))] {
            let Some(name) = name else { continue };
            let of = format!("entity @e[type={id},limit=1]");
            let said = g.ok(&format!("data get {of} equipment.{slot}.id"));
            assert!(said.ends_with(&format!("\"minecraft:{name}\"")), "{said}");
            let place = if slot == "body" { "armor.body" } else { slot };
            g.ok(&format!("execute if items {of} {place} {name}"));
            g.ok(&format!("data remove {of} equipment.{slot}"));
        }
        assert_eq!(own(g.last()), [None; 2], "{id} is bare");
        for (slot, name) in [("saddle", saddle), ("armor.body", body.map(|b| b.0))] {
            let Some(name) = name else { continue };
            g.ok(&format!("item replace entity @e[type={id},limit=1] {slot} with {name}"));
        }
        assert_eq!(own(g.last()), want, "{id} wears it again");
        let same = g.run(&format!("data merge entity @e[type={id},limit=1] {{equipment:{{}}}}"));
        assert_eq!((same.errors.len(), own(g.last())), (1, want), "an empty merge changes nothing");
    }
    // What the kind can't wear stays with its other equipment, in the slot.
    g.ok("summon wolf ~ ~ ~ {equipment:{body:{id:\"minecraft:diamond_horse_armor\"}},Tags:[\"odd\"]}");
    assert_eq!(own(g.last()), [None; 2]);
    assert!(g.ok("data get entity @e[tag=odd,limit=1] equipment.body.id").ends_with("horse_armor\""));
}
