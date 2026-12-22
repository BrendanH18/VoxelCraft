//! The mods the v1.13 Track 1 tests load.
#![allow(dead_code)]

use voxelcraft::mods::content::{ContentPack, Report, register};

fn pack(id: &str, version: &str, blocks: &[(&str, &str)], items: &[(&str, &str)]) -> ContentPack {
    let own = |list: &[(&str, &str)]| list.iter().map(|(n, j)| (n.to_string(), j.to_string())).collect();
    ContentPack { id: id.into(), version: version.into(), blocks: own(blocks), items: own(items) }
}

/// One of everything a definition can say.
pub fn gems() -> ContentPack {
    pack(
        "gems",
        "1.0.0",
        &[
            (
                "ruby_ore",
                r#"{"name": "Ruby Ore", "textures": {"all": "gems:block/ruby_ore"}, "hardness": 3, "resistance": 5,
                    "tool": "pickaxe", "level": "iron", "requires_tool": true, "sound": "deepslate"}"#,
            ),
            (
                "lamp",
                r#"{"textures": {"all": "gems:block/lamp"}, "light": 12, "facing": "horizontal",
                    "properties": {"lit": ["false", "true"], "colour": ["red", "blue"]}, "sound": "glass"}"#,
            ),
            (
                "pillar",
                r#"{"textures": {"side": "gems:block/pillar", "end": "gems:block/pillar_top"}, "facing": "axis"}"#,
            ),
            ("nozzle", r#"{"facing": "all", "flammable": true}"#),
            (
                "ruby_glass",
                r#"{"textures": {"all": "gems:block/ruby_glass"}, "render": "translucent", "sound": "glass"}"#,
            ),
            (
                "sprout",
                r#"{"textures": {"cross": "gems:block/sprout"}, "shape": "cross", "render": "cutout", "hardness": 0}"#,
            ),
            ("slab", r#"{"textures": {"all": "gems:block/lamp"}, "shape": [[0, 0, 0, 16, 8, 16]], "opacity": 0}"#),
            ("post", r#"{"shape": [[6, 0, 0, 10, 16, 4]], "facing": "horizontal", "drops": "none"}"#),
            ("air_marker", r#"{"shape": "none", "drops": "none"}"#),
            ("ruby_sand", r#"{"gravity": true, "sound": "sand", "tool": "shovel", "hardness": 0.5}"#),
            ("crystal", r#"{"random_ticks": true, "drops": "loot", "hardness": -1, "item": {"max_stack": 16}}"#),
        ],
        &[
            (
                "ruby",
                r#"{"name": "Ruby", "texture": "gems:item/ruby", "rarity": "rare", "glint": true, "lore": ["Shiny"]}"#,
            ),
            (
                "ruby_pickaxe",
                r#"{"texture": "gems:item/ruby_pickaxe", "durability": 700,
                    "tool": {"kind": "pickaxe", "level": "diamond", "speed": 12, "damage": 7, "attack_speed": 1.5}}"#,
            ),
            ("plain_axe", r#"{"tool": {"kind": "axe", "level": "iron"}}"#),
            ("jam", r#"{"food": {"nutrition": 5, "saturation": 3.5, "can_always_eat": true}, "max_stack": 16}"#),
            ("ember", r#"{"fuel_ticks": 2400}"#),
        ],
    )
}

/// `gems` a version later: the lamp has lost `colour`, turned `lit` round
/// and gained `power`, and the marker is gone.
pub fn gems_changed() -> ContentPack {
    let mut gems = gems();
    gems.version = "2.0.0".into();
    gems.blocks.retain(|(name, _)| name != "air_marker");
    for (name, json) in &mut gems.blocks {
        if name == "lamp" {
            *json = r#"{"facing": "horizontal", "properties": {"lit": ["true", "false"], "power": ["low", "high"]}}"#
                .to_owned();
        }
    }
    for (name, json) in &mut gems.items {
        if name == "jam" {
            *json = r#"{"max_stack": 2}"#.to_owned();
        }
    }
    gems
}

/// A mod whose id sorts before `gems`, so it takes the first numbers.
pub fn alloys() -> ContentPack {
    pack(
        "alloys",
        "0.1.0",
        &[("bronze", "{}"), ("pipe", r#"{"facing": "all", "properties": {"wet": ["false", "true"]}}"#)],
        &[("tin", "{}"), ("zinc", "{}")],
    )
}

/// Registers `packs` and refuses to go on when one was refused.
pub fn load(packs: &[ContentPack]) -> Report {
    let report = register(packs).unwrap_or_else(|e| panic!("{e}"));
    for m in &report.mods {
        let problems: Vec<String> = m.problems.iter().map(|p| p.to_string()).collect();
        assert!(problems.is_empty(), "{}: {problems:?}", m.id);
        assert!(m.warnings.is_empty(), "{}: {:?}", m.id, m.warnings);
    }
    report
}
