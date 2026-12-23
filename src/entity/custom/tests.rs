//! Custom mobs in the entity simulation: what a definition changes, what it
//! leaves, natural spawning, saves and a guest's copy. The files themselves
//! are tested in `mods::mobs`, and data packs, the players' own ways to one
//! and a real server in `tests/custom_mobs.rs`.

use glam::{DVec3, IVec3};
use serde_json::json;

use super::*;
use crate::entity::category::{MobCategory, SpawnState};
use crate::entity::monster_spawns::{self, SpawnRules};
use crate::entity::{Ctx, EntityEvent, MobWorld, PlayerId, Rng, Target, leash, nether};
use crate::item::Item;
use crate::physics::BlockSource;
use crate::physics::test_util::Grid;
use crate::simulation::lighting::SpawnLight;
use crate::world::block::Block;
use crate::world::terrain::{Biome, Dimension};

/// Registers a custom mob of the mod `test` for this test's thread.
pub(in crate::entity) fn define(name: &str, json: &str) -> &'static Definition {
    mobs::register("test", name, json).unwrap_or_else(|e| panic!("{e}"))
}

pub(in crate::entity) fn ctx(players: Vec<Target>, daylight: f32) -> Ctx {
    Ctx {
        players,
        daylight,
        spawn_light: if daylight > 0.5 { SpawnLight::DAY } else { SpawnLight::NIGHT },
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

/// Gives every mob the ids a command's look at them would.
pub(in crate::entity) fn name_all(e: &mut Entities) {
    e.ensure_mob_ids();
    for (i, m) in e.mobs.iter_mut().enumerate().filter(|(_, m)| !m.uuid.is_some()) {
        m.uuid = crate::entity::holder::Uuid(0x100 + i as u128);
    }
}

const AT: DVec3 = DVec3::new(0.5, 0.0, 0.5);

fn ember_wolf() -> &'static Definition {
    define(
        "ember_wolf",
        r#"{"name": "Ember Wolf", "base": "minecraft:wolf", "health": 30, "attack": 6, "speed": 0.35,
            "follow_range": 40, "loot_table": "test:entities/ember_wolf", "fire_immune": true}"#,
    )
}

fn reload(e: &Entities) -> Entities {
    let mut back = Entities::new(2);
    back.load_nether_mobs(&e.nether_mobs_to_string());
    back
}

/// The attribute's base as `/attribute` reports it.
fn base(m: &Mob, id: &str) -> f64 {
    m.attribute_holder().default_base(crate::entity::attributes::by_id(id).unwrap()).unwrap()
}

/// Kills mob `i` where it stands and returns what it dropped.
fn drops(e: &mut Entities, i: usize) -> Vec<Item> {
    let (kind, pos) = (e.mobs[i].kind, e.mobs[i].pos);
    e.mobs[i].health = 0.0;
    e.mobs[i].dying = Some(0.0);
    e.items.clear();
    e.drop_loot(kind, pos);
    e.items.iter().map(|i| i.stack.item).collect()
}

#[test]
fn a_definition_replaces_what_it_names_and_leaves_the_rest() {
    let def = ember_wolf();
    let mut e = Entities::new(1);
    e.spawn(MobKind::Wolf, AT);
    let i = e.spawn_custom(def, AT);
    let (wolf, ember) = (&e.mobs[0], &e.mobs[i]);
    assert_eq!((ember.kind, ember.health, ember.max_health()), (MobKind::Wolf, 30.0, 30.0));
    assert_eq!(
        ["movement_speed", "attack_damage", "follow_range", "max_health"].map(|id| base(ember, id)),
        [0.35, 6.0, 40.0, 30.0]
    );
    assert_eq!((ember.type_name(), ember.shown_name()), ("Ember Wolf".into(), "Ember Wolf".into()));
    assert!(ember.fire_immune() && !ember.burns_in_sun());
    // The wolf beside it is the game's.
    assert_eq!((wolf.health, wolf.type_name()), (wolf.max_health(), "Wolf".into()));
    assert!(wolf.max_health() < 30.0 && !wolf.fire_immune() && wolf.custom().is_none());
    assert!(base(wolf, "movement_speed") < 0.35 && base(wolf, "attack_damage") < 6.0);

    // A file that names only a base and a name is its base otherwise.
    let i = e.spawn_custom(define("plain", r#"{"name": "Plain", "base": "zombie"}"#), AT);
    e.spawn(MobKind::Zombie, AT);
    let (plain, zombie) = (&e.mobs[i], &e.mobs[i + 1]);
    for id in ["movement_speed", "attack_damage"] {
        assert_eq!(base(plain, id), base(zombie, id), "{id}");
    }
    assert!(plain.burns_in_sun() && !plain.fire_immune());
    assert_eq!(plain.changed_speed(), 1.0);
}

/// The name a death message gives, and a name tag over it.
#[test]
fn a_custom_mob_is_called_by_its_name() {
    let mut e = Entities::new(1);
    let i = e.spawn_custom(ember_wolf(), AT);
    e.mobs[i].uid = 7;
    assert_eq!(e.attacker(7).unwrap().name, "Ember Wolf");
    e.mobs[i].name = crate::inventory::StackName::new("Rex").unwrap();
    assert_eq!(e.attacker(7).unwrap().name, "Rex");
    // The type's name still names the kind of thing it is.
    assert_eq!(e.mobs[i].type_name(), "Ember Wolf");
}

/// `mob.variant`: another definition of the same base, the base again, and
/// what it refuses.
#[test]
fn a_mob_can_be_made_a_custom_one_and_back() {
    let def = ember_wolf();
    let mut e = Entities::new(1);
    e.spawn(MobKind::Wolf, AT);
    e.spawn(MobKind::Cow, AT);
    name_all(&mut e);
    let (wolf, cow) = (e.mobs[0].uuid, e.mobs[1].uuid);
    let max = e.mobs[0].max_health();
    e.mobs[0].health = max / 2.0;
    assert_eq!(e.set_mob_variant(wolf, Some(&def.id)), Ok(()));
    assert_eq!(e.mobs[0].health, 15.0, "its share of health is kept");
    assert_eq!(e.set_mob_variant(wolf, None), Ok(()));
    assert_eq!((e.mobs[0].health, e.mobs[0].custom()), (max / 2.0, None));
    let refused = e.set_mob_variant(cow, Some(&def.id)).unwrap_err();
    assert_eq!(refused.to_string(), "test:ember_wolf is made from a wolf, and this mob is a cow");
    assert_eq!(e.set_mob_variant(wolf, Some("test:nothing")), Err(VariantError::Unknown("test:nothing".into())));
    assert_eq!(e.set_mob_variant(crate::entity::holder::Uuid::default(), None), Err(VariantError::NoMob));
}

/// A zombie of the custom kind hits for its own damage, and one of the
/// game's beside the same player for the game's.
#[test]
fn it_hits_for_its_own_attack() {
    let brute = define("brute", r#"{"name": "Brute", "base": "zombie", "attack": 9}"#);
    let world = Grid::flat(0);
    let hit = |def: Option<&'static Definition>| {
        let mut e = Entities::new(5);
        match def {
            Some(def) => _ = e.spawn_custom(def, AT),
            None => e.spawn(MobKind::Zombie, AT),
        }
        let c = ctx(vec![Target::new(PlayerId::HOST, DVec3::new(1.7, 0.0, 0.5), true)], 0.0);
        (0..200).find_map(|_| {
            e.update(0.05, &world, &c).iter().find_map(|ev| match ev {
                EntityEvent::PlayerHit { damage, .. } => Some(*damage),
                _ => None,
            })
        })
    };
    let (own, game) = (hit(Some(brute)).expect("a blow"), hit(None).expect("a blow"));
    assert_eq!((own, game), (9.0, 3.0));
}

/// A target it would notice only with its own `follow_range`.
#[test]
fn it_sees_as_far_as_its_follow_range() {
    let hunter = define("hunter", r#"{"name": "Hunter", "base": "zombie", "follow_range": 60}"#);
    let world = Grid::flat(0);
    let c = ctx(vec![Target::new(PlayerId::HOST, DVec3::new(50.5, 0.0, 0.5), true)], 0.0);
    let mut e = Entities::new(5);
    e.spawn(MobKind::Zombie, AT);
    let i = e.spawn_custom(hunter, AT + DVec3::Z * 3.0);
    for m in &mut e.mobs {
        m.persistent = true;
    }
    for _ in 0..200 {
        e.update(0.05, &world, &c);
    }
    assert!(e.mobs[i].pos.x > 8.0, "after the player: {:?}", e.mobs[i].pos);
    assert!(e.mobs[0].hostile_target().is_none());
}

#[test]
fn fire_and_daylight_follow_the_file() {
    let fireproof = define("fireproof", r#"{"name": "A", "base": "zombie", "fire_immune": true}"#);
    let shady = define("shady", r#"{"name": "B", "base": "zombie", "burns_in_daylight": false}"#);
    let vampire = define("vampire", r#"{"name": "C", "base": "cow", "burns_in_daylight": true}"#);
    let wet_blaze = define("wet_blaze", r#"{"name": "D", "base": "blaze", "fire_immune": false}"#);
    let lost = |world: &Grid, spawn: &dyn Fn(&mut Entities)| {
        let mut e = Entities::new(5);
        spawn(&mut e);
        e.mobs[0].persistent = true;
        // Full armor of nothing, no riders, no helmet to hold the sun off.
        e.mobs[0].equipment = Default::default();
        let before = e.mobs[0].health;
        for _ in 0..200 {
            e.update(0.05, world, &ctx(Vec::new(), 1.0));
        }
        before - e.mobs.first().map_or(0.0, |m| m.health.max(0.0))
    };
    let open = Grid::flat(0);
    assert!(lost(&open, &|e| e.spawn(MobKind::Zombie, AT)) > 0.0, "a zombie burns by day");
    assert_eq!(lost(&open, &|e| _ = e.spawn_custom(shady, AT)), 0.0);
    assert_eq!(lost(&open, &|e| e.spawn(MobKind::Cow, AT)), 0.0);
    assert!(lost(&open, &|e| _ = e.spawn_custom(vampire, AT)) > 0.0);
    // Burning by day still hurts nobody fire can't.
    assert_eq!(lost(&open, &|e| _ = e.spawn_custom(fireproof, AT)), 0.0);

    let mut lava = Grid::flat(0);
    for x in -30..=30 {
        for z in -30..=30 {
            for y in 0..12 {
                lava.set(IVec3::new(x, y, z), Block::LAVA);
            }
        }
    }
    assert!(lost(&lava, &|e| e.spawn(MobKind::Zombie, AT)) > 0.0);
    assert_eq!(lost(&lava, &|e| _ = e.spawn_custom(fireproof, AT)), 0.0);
    assert_eq!(lost(&lava, &|e| e.spawn(MobKind::Blaze, AT)), 0.0);
    assert!(lost(&lava, &|e| _ = e.spawn_custom(wet_blaze, AT)) > 0.0);
}

/// `loot_table`: one nothing defines drops nothing, one of the game's own
/// drops what that mob drops, and none leaves the base's drops.
#[test]
fn loot_follows_the_table() {
    let none = define("none", r#"{"name": "A", "base": "cow", "loot_table": "test:entities/missing"}"#);
    let bones = define("bones", r#"{"name": "B", "base": "cow", "loot_table": "minecraft:entities/creeper"}"#);
    let plain = define("plain", r#"{"name": "C", "base": "cow"}"#);
    let mut seen = [const { Vec::new() }; 3];
    let mut e = Entities::new(9);
    for (def, seen) in [none, bones, plain].into_iter().zip(&mut seen) {
        for _ in 0..30 {
            e.mobs.clear();
            let i = e.spawn_custom(def, AT);
            seen.extend(drops(&mut e, i));
        }
        seen.dedup();
    }
    assert_eq!(seen[0], []);
    assert_eq!(seen[1], [Item::GUNPOWDER]);
    assert!(seen[2].contains(&Item::RAW_BEEF) && !seen[2].contains(&Item::GUNPOWDER), "{:?}", seen[2]);
}

/// Saved by its id beside the mob's own data, and back with everything.
#[test]
fn a_custom_mob_survives_a_reload() {
    let mut e = Entities::new(1);
    let i = e.spawn_custom(ember_wolf(), AT);
    e.mobs[i].health = 21.0;
    e.mobs[i].animal.as_mut().unwrap().owner = Some(PlayerId::HOST);
    let saved = nether::save_mob(&e.mobs[i]);
    assert_eq!(saved["identity"]["custom"], "test:ember_wolf");
    assert_eq!(saved["kind"], "wolf");
    let back = reload(&e);
    let m = &back.mobs[0];
    assert_eq!((m.custom_id(), m.health, m.max_health()), (Some("test:ember_wolf"), 21.0, 30.0));
    assert_eq!(m.animal.as_ref().unwrap().owner, Some(PlayerId::HOST));
    // A mob that isn't one adds nothing to the file.
    e.mobs[i].custom = None;
    assert!(nether::save_mob(&e.mobs[i])["identity"].get("custom").is_none());
}

/// Without the mod it is its base, is written back unchanged, and is itself
/// again once the mod is installed.
#[test]
fn a_missing_mod_leaves_the_base_and_the_name() {
    let mut e = Entities::new(1);
    e.spawn(MobKind::Zombie, AT);
    let mut saved = nether::save_mob(&e.mobs[0]);
    saved["identity"]["custom"] = json!("gone:ghoul");
    saved["health"] = json!(20.0);
    let m = nether::load_mob(&saved).unwrap();
    assert_eq!((m.custom_id(), m.custom_def(), m.max_health()), (Some("gone:ghoul"), None, 20.0));
    assert_eq!((m.type_name(), m.changed_speed()), ("Zombie".into(), 1.0));
    assert!(m.burns_in_sun());
    // It plays as a zombie, and is saved as it was found.
    e.mobs = vec![m];
    e.mobs[0].persistent = true;
    for _ in 0..40 {
        e.update(0.05, &Grid::flat(0), &ctx(Vec::new(), 0.0));
    }
    assert_eq!(nether::save_mob(&e.mobs[0])["identity"]["custom"], "gone:ghoul");
    let text = e.nether_mobs_to_string();

    mobs::register("gone", "ghoul", r#"{"name": "Ghoul", "base": "zombie", "health": 60, "attack": 7}"#).unwrap();
    let mut back = Entities::new(2);
    back.load_nether_mobs(&text);
    let m = &back.mobs[0];
    assert_eq!((m.type_name(), m.max_health(), m.health), ("Ghoul".into(), 60.0, 20.0));
}

/// Hostile or damaged save data never makes a custom mob that can't be.
#[test]
fn bad_saved_ids_are_dropped() {
    let mut e = Entities::new(1);
    e.spawn(MobKind::Zombie, AT);
    let good = nether::save_mob(&e.mobs[0]);
    let long = "a".repeat(5000);
    for bad in [json!(7), json!([]), json!(""), json!(":"), json!("a b:c"), json!("A:b"), json!(format!("test:{long}"))]
    {
        let mut v = good.clone();
        v["identity"]["custom"] = bad.clone();
        assert_eq!(nether::load_mob(&v).unwrap().custom(), None, "{bad}");
    }
    // An id whose definition is now made from another kind stays, unused.
    define("ghoul", r#"{"name": "Ghoul", "base": "cow", "health": 60}"#);
    let mut v = good;
    v["identity"]["custom"] = json!("test:ghoul");
    let m = nether::load_mob(&v).unwrap();
    assert_eq!((m.custom_id(), m.custom_def()), (Some("test:ghoul"), None));
    assert_eq!(leash::save(&m)["custom"], "test:ghoul");
}

/// A zombie that drowns becomes Java's drowned.
#[test]
fn a_conversion_ends_it() {
    let def = define("ghoul", r#"{"name": "Ghoul", "base": "zombie", "health": 60}"#);
    let mut water = Grid::flat(0);
    for x in -20..=20 {
        for z in -20..=20 {
            for y in 0..10 {
                water.set(IVec3::new(x, y, z), Block::WATER);
            }
        }
    }
    let mut e = Entities::new(4);
    let i = e.spawn_custom(def, AT);
    e.mobs[i].persistent = true;
    let c = ctx(Vec::new(), 0.0);
    let turned = (0..20 * 80).any(|_| {
        e.update(0.05, &water, &c);
        e.mobs[0].kind == MobKind::Drowned
    });
    assert!(turned, "zombies drown after 45 seconds");
    let m = &e.mobs[0];
    assert_eq!((m.custom(), m.type_name()), (None, "Drowned".into()));
    assert!(m.max_health() < 60.0 && m.health <= m.max_health());
    assert!(leash::save(m).get("custom").is_none());
}

/// A baby is its parents' custom mob only when both are the same one, and
/// growing up keeps it.
#[test]
fn breeding_and_growing_up() {
    let def = ember_wolf();
    let other = define("other", r#"{"name": "Other", "base": "wolf"}"#);
    let litter = |a: Option<&'static Definition>, b: Option<&'static Definition>| {
        let mut e = Entities::new(3);
        for d in [a, b] {
            e.spawn(MobKind::Wolf, AT);
            if let Some(d) = d {
                e.dress_last(d);
            }
            let m = e.mobs.last_mut().unwrap();
            let a = m.animal.as_mut().unwrap();
            (a.owner, a.love) = (Some(PlayerId::HOST), 30.0);
        }
        e.ensure_mob_ids();
        let uid = e.mobs[1].uid;
        e.mobs[0].animal.as_mut().unwrap().breed_now = Some(uid);
        e.resolve_breeding();
        assert_eq!(e.mobs.len(), 3);
        e.mobs.pop().unwrap()
    };
    let pup = litter(Some(def), Some(def));
    assert!(pup.baby);
    assert_eq!((pup.custom_id(), pup.health), (Some("test:ember_wolf"), 30.0));
    for (a, b) in [(Some(def), None), (None, Some(def)), (Some(def), Some(other)), (None, None)] {
        assert_eq!(litter(a, b).custom(), None);
    }
    let mut e = Entities::new(3);
    e.mobs.push(pup);
    e.mobs[0].age = -2;
    for _ in 0..40 {
        e.update(0.05, &Grid::flat(0), &ctx(Vec::new(), 1.0));
    }
    assert!(!e.mobs[0].baby, "grown up");
    assert_eq!(e.mobs[0].custom_id(), Some("test:ember_wolf"));
}

/// Taming a wolf raises its health to 40 in Java; the file's number stands.
#[test]
fn taming_keeps_it_and_its_health() {
    let mut e = Entities::new(3);
    let i = e.spawn_custom(ember_wolf(), AT);
    e.ensure_mob_ids();
    let tamed = (0..200).any(|_| {
        e.use_animal(i, Some(crate::inventory::Stack::new(Item::BONE, 1)), PlayerId::HOST);
        e.mobs[i].animal.as_ref().unwrap().owner.is_some()
    });
    assert!(tamed);
    let m = &e.mobs[i];
    assert_eq!((m.custom_id(), m.max_health(), m.health), (Some("test:ember_wolf"), 30.0, 30.0));
}

/// The pieces of a custom slime are custom, with Java's proportions.
#[test]
fn a_split_slime_stays_custom() {
    let def = define("jelly", r#"{"name": "Jelly", "base": "slime", "health": 64, "attack": 8}"#);
    let mut e = Entities::new(3);
    let i = e.spawn_custom(def, AT);
    e.mobs[i].set_size(4);
    e.mobs[i].health = e.mobs[i].max_health();
    assert_eq!(e.mobs[i].max_health(), 64.0);
    e.mobs[i].health = 0.0;
    e.mobs[i].dying = Some(0.0);
    let c = ctx(Vec::new(), 0.0);
    for _ in 0..40 {
        e.update(0.05, &Grid::flat(0), &c);
    }
    assert!(e.mobs.len() >= 2, "{}", e.mobs.len());
    for m in &e.mobs {
        assert_eq!((m.size, m.custom_id(), m.max_health()), (2, Some("test:jelly"), 16.0));
        assert_eq!(m.attack_base(0.0), 4.0);
    }
}

/// What a LAN guest draws, with the mod and without it.
#[test]
fn a_look_shows_a_guest_the_custom_mob() {
    let def = ember_wolf();
    let mut e = Entities::new(1);
    let i = e.spawn_custom(def, AT);
    let look = e.mobs[i].look();
    assert_eq!(look["custom"], json!({"id": "test:ember_wolf", "name": "Ember Wolf"}));
    let guest = |look: &serde_json::Value| {
        let mut copy = Mob::new(MobKind::Wolf, DVec3::ZERO, 0.0);
        copy.apply_look(look);
        copy
    };
    // With the mod: the definition itself, so its texture too.
    let copy = guest(&look);
    assert!(copy.custom_def().is_some_and(|d| std::ptr::eq(d, def)));
    assert_eq!(copy.max_health(), 30.0);
    // Without: the base, under the right name.
    let mut missing = look.clone();
    missing["custom"] = json!({"id": "far:ash_wolf", "name": "Ash Wolf"});
    let mut copy = guest(&missing);
    assert_eq!((copy.custom_def(), copy.shown_name()), (None, "Ash Wolf".into()));
    assert_eq!(copy.kind, MobKind::Wolf);
    // The mob turned back into its base.
    let mut plain = look;
    plain.as_object_mut().unwrap().remove("custom");
    copy.apply_look(&plain);
    assert_eq!((copy.custom(), copy.shown_name()), (None, "Wolf".into()));
    // A host can't put control characters, a wall of text or a non-id here.
    for bad in [
        json!({"id": "a:b", "name": "x\u{0007}"}),
        json!({"id": "a:b", "name": "§kx"}),
        json!({"id": "a:b", "name": "x".repeat(65)}),
        json!({"id": "not an id", "name": "x"}),
        json!({"id": 3, "name": "x"}),
        json!("a:b"),
        json!(null),
    ] {
        missing["custom"] = bad.clone();
        assert_eq!(guest(&missing).shown_name(), "Wolf", "{bad}");
    }
    // A plain mob's look says nothing of custom mobs.
    let wolf = Mob::new(MobKind::Wolf, DVec3::ZERO, 0.0);
    assert!(wolf.look().get("custom").is_none());
}

/// Open ground by night or day, every column in one biome.
struct Land {
    grid: Grid,
    biome: Biome,
    lamp: u8,
}

impl Land {
    fn new(biome: Biome) -> Self {
        let mut grid = Grid::flat(64);
        for x in -150..=150 {
            for z in -150..=150 {
                grid.set(IVec3::new(x, 63, z), Block::GRASS);
            }
        }
        Self { grid, biome, lamp: 0 }
    }
}

impl BlockSource for Land {
    fn block(&self, p: IVec3) -> Option<Block> {
        self.grid.block(p)
    }
}

impl MobWorld for Land {
    fn loaded(&self, _: IVec3) -> bool {
        true
    }
    fn surface(&self, _: i32, _: i32) -> Option<i32> {
        Some(63)
    }
    fn exposed(&self, p: IVec3) -> bool {
        p.y >= 64
    }
    fn block_light(&self, _: IVec3) -> u8 {
        self.lamp
    }
    fn biome(&self, _: i32, _: i32) -> Biome {
        self.biome
    }
}

/// Natural spawning around a player for `ticks`: how many of the category
/// came, and how many of them are `def`.
fn spawned(world: &Land, def: &'static Definition, daylight: f32, ticks: u32) -> (usize, usize) {
    let mut e = Entities::new(77);
    let c =
        Ctx { spawning: true, ..ctx(vec![Target::new(PlayerId::HOST, DVec3::new(0.5, 64.0, 0.5), false)], daylight) };
    for _ in 0..ticks {
        e.update(0.05, world, &c);
    }
    let category = def.base.category();
    let all = e.mobs.iter().filter(|m| m.kind.category() == category && m.riding.is_none());
    (all.clone().count(), all.filter(|m| m.custom_def().is_some_and(|d| std::ptr::eq(d, def))).count())
}

#[test]
fn monsters_spawn_in_their_biomes_within_the_cap_and_in_the_dark() {
    let def = define(
        "ghoul",
        r#"{"name": "Ghoul", "base": "zombie", "spawn": {"biomes": ["desert", "minecraft:savanna"], "weight": 1000, "group": [2, 4]}}"#,
    );
    let desert = Land::new(Biome::Desert);
    let (all, ours) = spawned(&desert, def, 0.0, 400);
    assert!(ours > 10 && ours * 2 > all, "{ours} of {all}: 1000 against the desert's own list");
    // The cap of 70 is read before a chunk's packs, which may bring four
    // (`getMaxSpawnClusterSize`), and a jockey comes with its mount.
    assert!(all <= 73, "{all} monsters: Java's cap for one player");
    assert_eq!(spawned(&Land::new(Biome::Plains), def, 0.0, 400).1, 0, "not in the plains");
    assert_eq!(spawned(&desert, def, 1.0, 200).1, 0, "not by day under the sky");
    let lit = Land { lamp: 12, ..Land::new(Biome::Desert) };
    assert_eq!(spawned(&lit, def, 0.0, 200).1, 0, "not in torchlight");
}

#[test]
fn animals_join_the_creature_list_and_new_chunks() {
    let def = define(
        "moss_cow",
        r##"{"name": "Moss Cow", "base": "cow", "spawn": {"biomes": ["#minecraft:is_forest"], "weight": 1000, "group": [3, 3]}}"##,
    );
    let forest = Land::new(Biome::Forest);
    // Creatures spawn on every 400th tick, ten to a player.
    let (all, ours) = spawned(&forest, def, 1.0, 1300);
    assert!(ours >= 3 && all <= 14, "{ours} of {all}");
    assert_eq!(spawned(&Land::new(Biome::Desert), def, 1.0, 1300).1, 0);
    // The herds of new chunks, which no cap holds.
    let herds = |world: &Land| {
        let mut e = Entities::new(3);
        for x in 0..12 {
            for z in 0..12 {
                e.spawn_mobs_for_chunk_generation(world, glam::IVec2::new(x - 6, z - 6));
            }
        }
        e.mobs.iter().filter(|m| m.custom().is_some()).count()
    };
    assert!(herds(&forest) >= 3);
    assert_eq!(herds(&Land::new(Biome::Plains)), 0);
}

/// Naming an ocean for a land mob puts none in the water, and light and
/// ground are asked for wherever it is.
#[test]
fn a_spot_must_suit_the_base() {
    let def = define("drip", r#"{"name": "Drip", "base": "zombie", "spawn": {"biomes": ["ocean"], "weight": 1000}}"#);
    let mut sea = Land::new(Biome::Ocean);
    sea.grid.set(IVec3::new(1, 64, 0), Block::WATER);
    sea.grid.set(IVec3::new(2, 65, 0), Block::STONE);
    let ok = |world: &Land, x: i32, y: i32, light: SpawnLight| {
        let rules = SpawnRules { dimension: Dimension::Overworld, light, moon: 1.0 };
        let mut rng = Rng::new(4);
        (0..60).any(|_| spawning::spot_ok(world, def, IVec3::new(x, y, 0), rules, &mut rng))
    };
    assert!(ok(&sea, 0, 64, SpawnLight::NIGHT), "dry ground by night");
    assert!(!ok(&sea, 1, 64, SpawnLight::NIGHT), "water");
    assert!(!ok(&sea, 2, 64, SpawnLight::NIGHT), "no room for its head");
    assert!(!ok(&sea, 0, 66, SpawnLight::NIGHT), "nothing to stand on");
    assert!(!ok(&sea, 0, 64, SpawnLight::DAY));
}

/// A group is as large as the file says, and never larger.
#[test]
fn packs_keep_to_their_group_size() {
    let def = define(
        "trio",
        r#"{"name": "Trio", "base": "creeper", "spawn": {"biomes": ["mushroom_fields"], "weight": 1, "group": [3, 3]}}"#,
    );
    // No monster of Java's spawns on mushroom fields, so the list is ours.
    let world = Land::new(Biome::MushroomFields);
    let mut e = Entities::new(21);
    let rules = SpawnRules { dimension: Dimension::Overworld, light: SpawnLight::NIGHT, moon: 1.0 };
    let c = ctx(vec![Target::new(PlayerId::HOST, DVec3::new(0.5, 64.0, 60.5), false)], 0.0);
    let mut most = 0;
    for _ in 0..200 {
        e.mobs.clear();
        let mut state = SpawnState::new(&[c.players[0].pos], &e.mobs, |_| true);
        e.monster_packs(&world, &c, IVec3::new(4, 64, 4), rules, &mut state);
        assert!(e.mobs.iter().all(|m| m.custom_def().is_some_and(|d| std::ptr::eq(d, def))));
        most = most.max(e.mobs.len());
    }
    // Three packs walk from one start (`spawnCategoryForPosition`), up to
    // four creepers together (`getMaxSpawnClusterSize`).
    assert!((3..=4).contains(&most), "{most}");
}

/// With no custom mob registered, spawning draws the same rolls as before
/// they existed: the lists are Java's and nothing else is asked.
#[test]
fn nothing_registered_changes_no_roll() {
    let world = Land::new(Biome::Plains);
    let mut a = Rng::new(9);
    let mut b = Rng::new(9);
    let java = monster_spawns::monster_list(Biome::Plains);
    assert!(spawning::list(MobCategory::Monster, || unreachable!("asked for a biome")).is_none());
    for _ in 0..500 {
        let ours = spawning::pick(java, None, &mut a).and_then(spawning::Entry::kind);
        assert_eq!(ours, monster_spawns::pick(java, &mut b).and_then(|e| e.mob.kind()));
    }
    assert_eq!(world.biome_id(IVec3::ZERO), "plains");
}
