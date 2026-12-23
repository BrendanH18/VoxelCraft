//! Custom mob files, good and hostile, and the registry, eggs and textures
//! around them. Each test has a registry of its own (`super::REGISTRY`).

use super::*;
use crate::entity::category::MobCategory;
use crate::item::Item;
use serde_json::{Value, json};

/// docs/mods.md's own example.
const EMBER: &str = r##"{
  "name": "Ember Wolf", "base": "minecraft:wolf",
  "texture": "embers:entity/ember_wolf",
  "health": 30.0, "attack": 6.0, "speed": 0.34, "follow_range": 24.0,
  "loot_table": "embers:entities/ember_wolf",
  "fire_immune": true, "burns_in_daylight": false,
  "spawn": { "biomes": ["#minecraft:is_nether"], "weight": 8, "group": [1, 3] },
  "egg": { "tab": "spawn_eggs", "colors": ["#3a1a10", "#ff8a2a"] }
}"##;

fn parse(v: &Value) -> Result<Definition, String> {
    Definition::parse("embers", "ember_wolf", &v.to_string()).map_err(|e| e.reason)
}

fn with(key: &str, value: Value) -> Result<Definition, String> {
    let mut v: Value = serde_json::from_str(EMBER).unwrap();
    v[key] = value;
    parse(&v)
}

fn without(key: &str) -> Result<Definition, String> {
    let mut v: Value = serde_json::from_str(EMBER).unwrap();
    v.as_object_mut().unwrap().remove(key);
    parse(&v)
}

#[test]
fn the_documented_file_is_read_whole() {
    let d = Definition::parse("embers", "ember_wolf", EMBER).unwrap();
    assert_eq!((d.id.as_str(), d.mod_id(), d.name.as_str()), ("embers:ember_wolf", "embers", "Ember Wolf"));
    assert_eq!(d.base, MobKind::Wolf);
    assert_eq!(d.texture.as_deref(), Some("embers:entity/ember_wolf"));
    assert_eq!((d.health, d.attack, d.speed, d.follow_range), (Some(30.0), Some(6.0), Some(0.34), Some(24.0)));
    assert_eq!(d.loot_table.as_deref(), Some("embers:entities/ember_wolf"));
    assert_eq!((d.fire_immune, d.burns_in_daylight), (Some(true), Some(false)));
    let s = d.spawn.unwrap();
    assert_eq!((s.biomes, s.weight, s.min, s.max), (vec![BiomeRef::Tag("is_nether".into())], 8, 1, 3));
    assert_eq!(d.egg.unwrap(), Egg { tab: "spawn_eggs", colors: Some([[0x3a, 0x1a, 0x10], [0xff, 0x8a, 0x2a]]) });
}

/// Only `name` and `base` are needed; everything else keeps the base's, and
/// a key from a later version is no error.
#[test]
fn a_short_file_keeps_everything_of_the_base() {
    let d = parse(&json!({"name": " Old Wolf ", "base": "wolf", "health": null, "size": 3})).unwrap();
    assert_eq!(d.name, "Old Wolf");
    assert_eq!((d.texture, d.health, d.attack, d.speed), (None, None, None, None));
    assert_eq!((d.follow_range, d.loot_table, d.fire_immune, d.burns_in_daylight), (None, None, None, None));
    assert_eq!((d.spawn, d.egg), (None, None));
    let one = with("spawn", json!({"biomes": ["plains", "minecraft:desert"], "weight": 1})).unwrap().spawn.unwrap();
    assert_eq!((one.min, one.max), (1, 1), "one at a time without `group`");
    assert_eq!(one.biomes, [BiomeRef::Biome("plains"), BiomeRef::Biome("desert")]);
}

/// Every refusal names the field that is wrong.
#[test]
fn a_bad_field_is_named_in_the_error() {
    let long = "x".repeat(definition::MAX_NAME + 1);
    let many: Vec<&str> = vec!["plains"; definition::MAX_BIOMES + 1];
    let spawn =
        |biomes: Value, weight: Value, group: Value| json!({"biomes": biomes, "weight": weight, "group": group});
    let bad = [
        ("name", json!(7)),
        ("name", json!("")),
        ("name", json!("  ")),
        ("name", json!("two\nlines")),
        ("name", json!("\u{a7}cRed")),
        ("name", json!(long)),
        ("base", json!(["minecraft:wolf"])),
        ("base", json!("minecraft:werewolf")),
        ("base", json!("mod:wolf")),
        ("base", json!("minecraft:")),
        ("base", json!("")),
        ("texture", json!("ember_wolf")),
        ("texture", json!("embers:../../etc/passwd")),
        ("texture", json!("..:entity/a")),
        ("texture", json!("embers:entity//a")),
        ("texture", json!("embers:entity/A")),
        ("texture", json!("embers:entity\\a")),
        ("texture", json!(format!("embers:{}", "a".repeat(definition::MAX_ID)))),
        ("texture", json!({})),
        ("health", json!(0)),
        ("health", json!(-3)),
        ("health", json!(1025)),
        ("health", json!("30")),
        ("attack", json!(-1)),
        ("attack", json!(2049)),
        ("speed", json!(-0.1)),
        ("speed", json!(1.5)),
        ("speed", json!([0.3])),
        ("follow_range", json!(0)),
        ("follow_range", json!(4000)),
        ("loot_table", json!("embers:entities/../x")),
        ("loot_table", json!(3)),
        ("fire_immune", json!(1)),
        ("burns_in_daylight", json!("no")),
        ("spawn", json!([])),
        ("spawn", json!({"weight": 3})),
        ("spawn", spawn(json!([]), json!(3), Value::Null)),
        ("spawn", spawn(json!("plains"), json!(3), Value::Null)),
        ("spawn", spawn(json!(many), json!(3), Value::Null)),
        ("spawn", spawn(json!(["minecraft:atlantis"]), json!(3), Value::Null)),
        ("spawn", spawn(json!([4]), json!(3), Value::Null)),
        ("spawn", spawn(json!(["#"]), json!(3), Value::Null)),
        ("spawn", spawn(json!(["#a:../b"]), json!(3), Value::Null)),
        ("spawn", spawn(json!(["plains"]), Value::Null, Value::Null)),
        ("spawn", spawn(json!(["plains"]), json!(0), Value::Null)),
        ("spawn", spawn(json!(["plains"]), json!(1.5), Value::Null)),
        ("spawn", spawn(json!(["plains"]), json!(-1), Value::Null)),
        ("spawn", spawn(json!(["plains"]), json!(u64::MAX), Value::Null)),
        ("spawn", spawn(json!(["plains"]), json!(1), json!([3, 1]))),
        ("spawn", spawn(json!(["plains"]), json!(1), json!([0, 1]))),
        ("spawn", spawn(json!(["plains"]), json!(1), json!([1, 1000]))),
        ("spawn", spawn(json!(["plains"]), json!(1), json!([1]))),
        ("spawn", spawn(json!(["plains"]), json!(1), json!(4))),
        ("egg", json!("yes")),
        ("egg", json!({"tab": "weapons"})),
        ("egg", json!({"tab": 1})),
        ("egg", json!({"colors": ["#000000"]})),
        ("egg", json!({"colors": ["#00000", "#000000"]})),
        ("egg", json!({"colors": ["#+12345", "#000000"]})),
    ];
    for (key, value) in bad {
        let shown = value.to_string();
        let err = with(key, value).expect_err(&shown);
        assert!(err.contains(&format!("`{key}")), "{key} = {shown}: {err}");
        assert!(err.len() < 300 && !err.contains(['\n', '\u{a7}']), "{err}");
    }
    assert!(without("name").unwrap_err().contains("`name` is missing"));
    assert!(without("base").unwrap_err().contains("`base` is missing"));
}

/// Bosses and players can't be a base, and a field a base can't use says so
/// rather than doing nothing. Every other kind can be one.
#[test]
fn bases_that_make_no_sense_are_refused_with_a_reason() {
    for (base, why) in [("ender_dragon", "End fight"), ("wither", "boss fight"), ("player", "not a mob")] {
        let err = with("base", json!(format!("minecraft:{base}"))).unwrap_err();
        assert!(err.contains(base) && err.contains(why), "{err}");
    }
    for kind in MobKind::ALL {
        let id = format!("minecraft:{}", kind.name().replace(' ', "_"));
        let plain = parse(&json!({"name": "A", "base": id}));
        assert_eq!(plain.is_ok(), kind != MobKind::Wither, "{id}: {plain:?}");
        let fast = parse(&json!({"name": "A", "base": id, "speed": 0.2}));
        assert_eq!(fast.is_ok(), kind != MobKind::Wither && !definition::fixed_pace(kind), "{id}: {fast:?}");
        let wild = parse(&json!({"name": "A", "base": id, "spawn": {"biomes": ["plains"], "weight": 1}}));
        assert_eq!(wild.is_ok(), kind != MobKind::Wither && kind.category() != MobCategory::Misc, "{id}: {wild:?}");
    }
}

#[test]
fn ids_and_files_that_are_no_mods_are_refused() {
    for id in ["", "a", "minecraft", "voxelcraft", "mod", "Embers", "1st", "a-b", "a b", "ab/c", &"a".repeat(33)] {
        assert!(!valid_mod_id(id), "{id}");
        assert!(Definition::parse(id, "x", EMBER).is_err(), "{id}");
    }
    assert!(valid_mod_id("ab") && valid_mod_id("a_1") && valid_mod_id(&"a".repeat(32)));
    for name in ["", "Ember", "a.b", "../a", "a/b", "é", &"a".repeat(65)] {
        assert!(Definition::parse("embers", name, EMBER).is_err(), "{name}");
    }
    for file in ["", "[]", "3", "null", "{", "{\"name\": \"a\" \"base\"}", "\u{feff}{}", "{\"health\": 1e999}"] {
        assert!(Definition::parse("embers", "a", file).is_err(), "{file}");
    }
    let deep = format!("{{\"name\": {}1{}}}", "[".repeat(20_000), "]".repeat(20_000));
    assert!(Definition::parse("embers", "a", &deep).is_err());
    let big = format!("{{\"name\": \"A\", \"base\": \"pig\", \"x\": \"{}\"}}", "x".repeat(definition::MAX_FILE));
    assert!(Definition::parse("embers", "a", &big).unwrap_err().reason.contains("64 KiB"));
    // The error itself shows a hostile id short and on one line.
    let e = Definition::parse(&"\n".repeat(500), &"b".repeat(5000), "{}").unwrap_err();
    assert!(e.to_string().len() < 200 && !e.to_string().contains('\n'), "{e}");
}

/// Files broken at random are read or refused, never a panic, and one that
/// is read keeps every number in its range.
#[test]
fn broken_files_never_panic() {
    let mut rng = crate::entity::Rng::new(0x6d6f_6473);
    let scraps: [&[u8]; 14] = [
        b"-",
        b"1e308",
        b"NaN",
        b"null",
        b"[",
        b"}",
        b"\"",
        b":",
        b",",
        b"\\u0000",
        b"0.0",
        b"#",
        b"999999999999",
        b"\\ud800",
    ];
    let mut read = 0;
    for _ in 0..20_000 {
        let mut text = EMBER.as_bytes().to_vec();
        for _ in 0..1 + rng.next_int(3) {
            let at = rng.next_int(text.len().max(1) as u32) as usize;
            match rng.next_int(4) {
                0 if at < text.len() => text[at] = rng.next_int(256) as u8,
                1 => drop(text.drain(at..(at + rng.next_int(12) as usize).min(text.len()))),
                2 => drop(text.splice(at..at, scraps[rng.next_int(scraps.len() as u32) as usize].iter().copied())),
                _ => text.truncate(at.max(1)),
            }
        }
        let text = String::from_utf8_lossy(&text);
        let Ok(d) = Definition::parse("embers", "ember_wolf", &text) else { continue };
        read += 1;
        assert!(d.health.is_none_or(|h| (1.0..=1024.0).contains(&h)));
        assert!(d.attack.is_none_or(|a| (0.0..=2048.0).contains(&a)));
        assert!(d.speed.is_none_or(|s| (0.0..=1.0).contains(&s)));
        assert!(d.follow_range.is_none_or(|r| (1.0..=128.0).contains(&r)));
        assert!(d.spawn.is_none_or(|s| s.weight >= 1 && 1 <= s.min && s.min <= s.max && s.max <= 16));
    }
    assert!(read > 100, "some still read: {read}");
}

#[test]
fn the_registry_takes_each_id_once_and_only_so_many() {
    assert!(!any() && find("embers:ember_wolf").is_none() && all().is_empty());
    let first = register("embers", "ember_wolf", EMBER).unwrap();
    assert!(any() && std::ptr::eq(find("embers:ember_wolf").unwrap(), first));
    assert_eq!(index_of(first), Some(0));
    assert!(register("embers", "ember_wolf", EMBER).unwrap_err().reason.contains("already defined"));
    assert!(register("embers", "broken", "{}").is_err());
    assert!(register("other", "ember_wolf", EMBER).is_ok(), "another mod may use the same name");
    for i in 2..MAX_MOBS {
        register("embers", &format!("n{i}"), EMBER).unwrap();
    }
    assert!(register("embers", "one_more", EMBER).unwrap_err().reason.contains("256"));
    assert_eq!((count(), all().len()), (MAX_MOBS, MAX_MOBS));
}

/// [`definition::TABS`] are the game's own creative tabs, less search and
/// the ones Java gives operators and the inventory.
#[test]
fn an_egg_can_go_on_every_java_tab() {
    let java: Vec<&str> =
        crate::creative::catalogue().tabs.iter().map(|t| t.id.trim_start_matches("minecraft:")).collect();
    for tab in definition::TABS {
        assert!(java.contains(&tab), "{tab} is none of {java:?}");
    }
}

#[test]
fn an_egg_is_offered_to_the_item_table_and_connected_once() {
    assert!(eggs::wanted().is_empty() && eggs::of(Item::STICK).is_none());
    let wolf = register("embers", "ember_wolf", EMBER).unwrap();
    let plain = register("embers", "ash_wolf", r#"{"name": "Ash Wolf", "base": "wolf", "egg": {}}"#).unwrap();
    register("embers", "no_egg", r#"{"name": "No Egg", "base": "wolf"}"#).unwrap();
    let wanted = eggs::wanted();
    assert_eq!(wanted.len(), 2);
    assert_eq!(
        (wanted[0].id.as_str(), wanted[0].name.as_str()),
        ("embers:ember_wolf_spawn_egg", "Ember Wolf Spawn Egg")
    );
    assert_eq!((wanted[0].tab, wanted[0].max_stack), ("spawn_eggs", 64));
    assert_eq!(wanted[0].colors, [[0x3a, 0x1a, 0x10], [0xff, 0x8a, 0x2a]]);
    let own = crate::content::spawn_egg::egg(MobKind::Wolf).and_then(crate::content::spawn_egg::egg_of).unwrap();
    assert_eq!(wanted[1].colors, [own.base, own.spots], "the wolf's own colours");

    let cow_egg = crate::content::spawn_egg::egg(MobKind::Cow).unwrap();
    assert!(!eggs::connect("embers:ember_wolf", cow_egg), "an item that is an egg already");
    assert!(!eggs::connect("embers:no_egg", Item::STICK) && !eggs::connect("embers:nobody", Item::STICK));
    assert!(eggs::connect("embers:ember_wolf", Item::STICK));
    assert!(!eggs::connect("embers:ember_wolf", Item::DIAMOND), "once");
    assert!(!eggs::connect("embers:ash_wolf", Item::STICK), "one mob an item");
    assert_eq!(eggs::of(Item::STICK).map(|d| d.id.as_str()), Some("embers:ember_wolf"));
    assert_eq!((eggs::item(wolf), eggs::item(plain)), (Some(Item::STICK), None));
    assert!(crate::content::spawn_egg::is_spawn_egg(Item::STICK));
}

/// A biome's list holds the mobs of its category that name it, by itself or
/// by a tag, and follows the registry as it grows.
#[test]
fn a_biome_lists_the_custom_mobs_that_name_it() {
    let names = |category, biome| spawning::list(category, biome).iter().map(|d| d.id.clone()).collect::<Vec<_>>();
    register("embers", "ember_wolf", EMBER).unwrap();
    assert_eq!(names(MobCategory::Creature, "nether_wastes"), ["embers:ember_wolf"]);
    assert!(names(MobCategory::Monster, "nether_wastes").is_empty(), "a wolf is a creature");
    assert!(names(MobCategory::Creature, "plains").is_empty());
    let zombie = r#"{"name": "Z", "base": "zombie", "spawn": {"biomes": ["plains"], "weight": 5}}"#;
    register("embers", "z", zombie).unwrap();
    assert_eq!(names(MobCategory::Monster, "plains"), ["embers:z"]);
    let list = spawning::list(MobCategory::Monster, "plains");
    assert_eq!(spawning::total(&list), 5);
    assert_eq!(spawning::at(&list, 4).map(|d| d.id.as_str()), Some("embers:z"));
    assert!(spawning::at(&list, 5).is_none());
}

fn pixels(size: [usize; 2], value: u8) -> Vec<u8> {
    vec![value; size[0] * size[1] * 4]
}

#[test]
fn a_texture_must_fit_its_base() {
    let wolf = register("embers", "ember_wolf", EMBER).unwrap();
    let size = textures::size(MobKind::Wolf, false).unwrap();
    let wrong = textures::supply(wolf, false, [size[0] + 1, size[1]], pixels(size, 1)).unwrap_err();
    assert!(wrong.contains("a wolf") && wrong.contains(&format!("{} by {}", size[0], size[1])), "{wrong}");
    assert!(textures::supply(wolf, false, size, vec![0u8; 5]).is_err());
    assert!(textures::supply(wolf, false, [usize::MAX, usize::MAX], Vec::new()).is_err());
    assert!(textures::origin(wolf, 0).is_none(), "the base's until one is supplied");
    textures::supply(wolf, false, size, pixels(size, 1)).unwrap();
    assert!(textures::supply(wolf, false, size, pixels(size, 1)).is_err(), "once");
    // Every mob has a texture to replace, but not every one a baby.
    assert!(MobKind::ALL.into_iter().all(|k| textures::size(k, false).is_some()));
    let creeper = json!({"name": "Fuse", "base": "creeper"}).to_string();
    let creeper = register("embers", "fuse", &creeper).unwrap();
    let none = textures::supply(creeper, true, [64, 32], pixels([64, 32], 1)).unwrap_err();
    assert_eq!(none, "the game has no baby creeper");
}

/// Textures go under the atlas without touching it or each other, and what
/// the GPU has no room for keeps the base's.
#[test]
fn textures_are_packed_below_the_atlas_and_never_past_the_gpus_limit() {
    use crate::entity::model::skins::{ATLAS_H, ATLAS_W, NO_ORIGIN, atlas_texel, coat};
    assert_eq!(textures::layout(8192).height, ATLAS_H, "nothing added without a texture");
    let mut mobs = Vec::new();
    for (i, kind) in MobKind::ALL.into_iter().enumerate().filter(|(_, k)| *k != MobKind::Wither) {
        let file = json!({"name": "A", "base": kind.name().replace(' ', "_")}).to_string();
        let mob = register("embers", &format!("m{i}"), &file).unwrap();
        for baby in [false, true] {
            if let Some(size) = textures::size(kind, baby) {
                textures::supply(mob, baby, size, pixels(size, 1 + (mobs.len() % 200) as u8)).unwrap();
                mobs.push((mob, baby, size));
            }
        }
    }
    assert!(mobs.len() > 60, "{}", mobs.len());
    let all = textures::layout(ATLAS_H + textures::MAX_ROWS);
    assert_eq!((all.left_out, all.placed.len()), (0, mobs.len()));
    let mut taken = vec![false; ATLAS_W * (all.height - ATLAS_H)];
    for ([x, y], sheet) in &all.placed {
        let [w, h] = sheet.size();
        assert!(*y >= ATLAS_H && x + w <= ATLAS_W && y + h <= all.height);
        for row in y - ATLAS_H..y - ATLAS_H + h {
            for t in &mut taken[row * ATLAS_W + x..row * ATLAS_W + x + w] {
                assert!(!std::mem::replace(t, true), "two textures share a texel");
            }
        }
    }
    for (i, &(mob, baby, _)) in mobs.iter().enumerate() {
        let t = coat(mob.base, baby).unwrap();
        let o = textures::origin(mob, t).unwrap();
        assert_ne!(o, NO_ORIGIN);
        assert_eq!(atlas_texel((o & 0xffff) as i32, (o >> 16) as i32), [1 + (i % 200) as u8; 4]);
    }
    assert_eq!(atlas_texel(0, all.height as i32 + 5), [0; 4]);
    // The smallest limit wgpu allows leaves no room, a middling one a little.
    let none = textures::layout(ATLAS_H);
    assert_eq!((none.height, none.placed.len(), none.left_out), (ATLAS_H, 0, mobs.len()));
    assert!(textures::origin(mobs[0].0, coat(mobs[0].0.base, mobs[0].1).unwrap()).is_none());
    let some = textures::layout(ATLAS_H + 100);
    assert!(some.left_out > 0 && !some.placed.is_empty() && some.height <= ATLAS_H + 100);
}
