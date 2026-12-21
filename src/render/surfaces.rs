//! Checks on `shaders/surface.wgsl`, the Enhanced wind and materials, and
//! `shaders/surface_common.wgsl`, which terrain, actors and block models
//! share.
//!
//! - **The table of surfaces** (`surface_kind`): for each block texture
//!   layer, a family for relief, highlights and rain, and how wind or
//!   water moves it. This works it out from the block registry and checks
//!   the shader's copy, so a new leaf or metal block can't be forgotten.
//! - **Leaves never crack.** `leaf_sway`, mirrored in `f32` (the mirror is
//!   checked against the shader's text), keeps merged faces closed.

use super::{CHUNK_WGSL, ENTITY_WGSL, MODEL_WGSL, tex};
use crate::world::block::{Block, RenderKind, STATE_CAPACITY};
use glam::{IVec3, Vec2, Vec3};
use std::f32::consts::TAU;

const SHADER: &str = include_str!("shaders/surface.wgsl");
const COMMON: &str = include_str!("shaders/surface_common.wgsl");

/// A constant of the shaders'.
fn number(name: &str) -> u16 {
    let at = format!("const {name}: u32 = ");
    let text = [SHADER, COMMON]
        .into_iter()
        .find_map(|shader| shader.split(&at).nth(1))
        .unwrap_or_else(|| panic!("surface.wgsl and surface_common.wgsl have no {name}"));
    text.split("u;").next().unwrap().parse().unwrap()
}

fn kind(family: &str, motion: &str) -> u16 {
    let motion = if motion.is_empty() { 0 } else { number(&format!("SWAY_{motion}")) };
    number(family) | motion << 4
}

/// The family of a block that isn't a plant, by its name. The first rule
/// that fits wins.
fn family(name: &str) -> &'static str {
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    let dull_copper = has(&["oxidized", "weathered"]);
    if name.starts_with("potted") || has(&["command block"]) {
        "MATTE"
    } else if has(&["leaf litter", "wool", "carpet", "snow", "hay", "moss block", "pale moss", "sponge", "wart block"])
        || has(&["mushroom", "bed", "sculk", "cobweb", "banner", "target", "cake", "honeycomb", "kelp", "candle"])
            && !has(&["bedrock"])
    {
        "SOFT"
    } else if has(&["glowstone", "shroomlight", "froglight", "lamp", "lava", "fire", "torch", "portal", "gateway"]) {
        "MATTE"
    } else if has(&["raw "]) || name.ends_with(" ore") && !has(&["nether", "coal"]) {
        "ORE"
    } else if name.ends_with(" ore") {
        "GROUND"
    } else if has(&["iron", "gold", "netherite block", "block of netherite", "copper", "anvil", "heavy core", "chain"])
        || has(&["cauldron", "hopper", "lightning rod", "lantern", "bell"]) && !has(&["jack o"])
    {
        if has(&["sea lantern"]) {
            "CERAMIC"
        } else if has(&["gilded"]) {
            "GROUND"
        } else if dull_copper {
            "POLISHED"
        } else {
            "METAL"
        }
    } else if has(&["packed ice", "blue ice", "frosted ice", "brittle ice", "icicle", "ice crystal"]) || name == "ice" {
        "ICY"
    } else if has(&["diamond", "emerald", "lapis", "amethyst", "obsidian", "beacon", "block of coal", "coal block"]) {
        "GEM"
    } else if has(&["glazed", "prismarine", "glass", "decorated pot", "shulker"]) {
        "CERAMIC"
    } else if has(&["concrete powder"]) {
        "GROUND"
    } else if has(&["polished", "smooth", "quartz", "concrete", "purpur", "deepslate tile", "chiseled calcite"]) {
        "POLISHED"
    } else if has(&["grass", "podzol", "mycelium", "nylium", "farmland"]) {
        "TURF"
    } else if has(&["planks", " log", "wood", "stem", "hyphae", "bookshelf", "barrel", "chest", "table", "loom"])
        || has(&["door", "ladder", "fence", "sign", "lectern", "composter", "bamboo", "scaffolding", "beehive"])
        || has(&["bee nest", "jukebox", "note block", "roots", "shelf", "pumpkin", "melon", "jack o"])
    {
        "WOODEN"
    } else if has(&["stone", "dirt", "sand", "gravel", "andesite", "diorite", "granite", "tuff", "deepslate", "brick"])
        || has(&["basalt", "netherrack", "mud", "clay", "soul soil", "terracotta", "calcite", "bedrock", "path"])
        || has(&["ore", "soulshale", "ancient debris", "magma"])
    {
        "GROUND"
    } else {
        "MATTE"
    }
}

/// Layers of plants: first, count, movement.
fn plants() -> Vec<(u16, u16, &'static str)> {
    use crate::world::{biome_plants::t as b, eyeblossom, overworld_blocks::t as o, sniffer_plants::t as s};
    use voxelcraft::content::{item_models, model_art as a};
    vec![
        (tex::TALL_GRASS, 1, "GRASS"),
        (tex::FERN, 1, "GRASS"),
        (tex::DANDELION, 2, "FLOWER"),
        (tex::DEAD_BUSH, 1, "BUSH"),
        (tex::WHEAT_0, 8, "FLOWER"),
        (tex::OAK_SAPLING, 2, "BUSH"),
        (tex::BIRCH_SAPLING, 3, "BUSH"),
        (tex::BLUE_ORCHID, 1, "FLOWER"),
        (tex::SUGAR_CANE, 1, "STALK"),
        (tex::CARROT_0, 16, "FLOWER"),
        (tex::CRIMSON_ROOTS, 3, "FLOWER"),
        (tex::NETHER_VINES, 4, "TRAILING"),
        (o::CAVE_VINES, 4, "TRAILING"),
        (o::HANGING_ROOTS, 1, "HANGING"),
        (o::SMALL_DRIPLEAF, 1, "LOWER"),
        (o::SMALL_DRIPLEAF_TOP, 1, "UPPER"),
        (o::KELP, 2, "KELP"),
        (o::SEAGRASS, 1, "SEAGRASS"),
        (o::TALL_SEAGRASS_BOTTOM, 1, "SEA_LOWER"),
        (o::TALL_SEAGRASS_TOP, 1, "SEA_UPPER"),
        (o::DARK_OAK_SAPLING, 4, "BUSH"),
        (o::BAMBOO, 3, "STALK"),
        (o::BAMBOO_SAPLING, 1, "BUSH"),
        (o::PALE_HANGING_MOSS_TIP, 2, "TRAILING"),
        (o::FLOWERS, 9, "FLOWER"),
        (o::VINE, 1, "VINE"),
        (o::BERRY_BUSH, 4, "BUSH"),
        (b::BUSH, 2, "BUSH"),
        (b::SHORT_DRY_GRASS, 1, "GRASS"),
        (b::TALL_DRY_GRASS, 1, "LOWER"),
        (b::TALL_DRY_GRASS_TOP, 1, "UPPER"),
        (s::FLOWER, 1, "LOWER"),
        (s::FLOWER + 1, 1, "UPPER"),
        (s::TORCH, 3, "FLOWER"),
        (eyeblossom::TEX, 2, "FLOWER"),
        (a::STEM, 8, "FLOWER"),
        (a::SMALL_DRIPLEAF_STEM_TOP, 1, "UPPER"),
        (a::SMALL_DRIPLEAF_STEM_BOTTOM, 1, "LOWER"),
        (a::SMALL_DRIPLEAF_SIDE, 2, "UPPER"),
        (a::PROPAGULE_HANGING, 1, "HANGING"),
        (item_models::BLOSSOM_PETAL, 4, ""),
    ]
}

/// Every layer's kind.
fn kinds() -> Vec<u16> {
    let mut out: Vec<Option<u16>> = vec![None; tex::COUNT as usize];
    let blocks = || (0..STATE_CAPACITY as u16).map(Block).filter(|b| b.kind() != RenderKind::Invisible);
    // Plants first: a plain cross that nothing below names stands still.
    for (first, count, motion) in plants() {
        for layer in first..first + count {
            out[usize::from(layer)] = Some(kind("PLANT", motion));
        }
    }
    for (i, motion) in (0..12).map(|i| (i, if i % 2 == 0 { "LOWER" } else { "UPPER" })) {
        let layer = crate::world::overworld_blocks::t::DOUBLE + i;
        out[usize::from(layer)] = Some(kind("PLANT", motion));
    }
    for b in blocks().filter(|b| b.is_leaves()) {
        for layer in b.info().tex {
            out[usize::from(layer)] = Some(kind("LEAF", "LEAVES"));
        }
    }
    // Whole cubes before the shapes that borrow their art.
    for cubes in [true, false] {
        for b in blocks().filter(|b| (b.kind() == RenderKind::Opaque) == cubes) {
            let family = match b.name() {
                "beetroots" | "wither rose" | "golden dandelion" => kind("PLANT", "FLOWER"),
                "poplar sapling" | "red shrub" => kind("PLANT", "BUSH"),
                "icicle" | "ice crystal" => kind("ICY", ""),
                name if name.contains("amethyst") => kind("GEM", ""),
                _ if b.kind() == RenderKind::Cross => kind("PLANT", ""),
                name => kind(family(name), ""),
            };
            for layer in b.info().tex {
                out[usize::from(layer)].get_or_insert(family);
            }
        }
    }
    // Foliage copies move as the layer they were tinted from.
    for layer in 0..tex::COUNT as u16 {
        if let Some((plain, _)) = tex::untinted(layer) {
            out[usize::from(layer)] = out[usize::from(plain)];
        }
    }
    out.into_iter().map(Option::unwrap_or_default).collect()
}

/// The table as the shader holds it.
fn table() -> String {
    let mut runs: Vec<(usize, u16)> = Vec::new();
    for (layer, kind) in kinds().into_iter().enumerate() {
        if runs.last().is_none_or(|&(_, last)| last != kind) {
            runs.push((layer, kind));
        }
    }
    assert!(runs.len() < 512, "the shader's search takes nine steps");
    let lines: Vec<String> = runs
        .chunks(10)
        .map(|row| {
            let row: Vec<String> = row.iter().map(|(layer, kind)| format!("0x{layer:04X}{kind:02X}u")).collect();
            format!("    {}", row.join(", "))
        })
        .collect();
    format!(
        "const SURFACE_RUN_COUNT: u32 = {n}u;\nconst SURFACE_RUNS = array<u32, SURFACE_RUN_COUNT>(\n{});\n",
        lines.join(",\n"),
        n = runs.len()
    )
}

#[test]
fn the_shader_knows_every_layer() {
    let copy = COMMON.split("// SURFACE_KINDS begin\n").nth(1).unwrap().split("// SURFACE_KINDS end").next().unwrap();
    let table = table();
    assert!(copy == table, "put this between the SURFACE_KINDS marks in surface_common.wgsl:\n{table}");
    assert!(CHUNK_WGSL.contains(SHADER));
    for shader in [CHUNK_WGSL, ENTITY_WGSL, MODEL_WGSL] {
        assert!(shader.contains(COMMON));
    }
}

#[test]
#[ignore = "lists the families for a person to read"]
fn list_families() {
    let kinds = kinds();
    let mut seen = std::collections::BTreeMap::<u16, std::collections::BTreeSet<&str>>::new();
    for b in (0..STATE_CAPACITY as u16).map(Block).filter(|b| b.kind() != RenderKind::Invisible) {
        for layer in b.info().tex {
            seen.entry(kinds[usize::from(layer)]).or_default().insert(b.name());
        }
    }
    for (kind, names) in seen {
        println!("{:x}: {}", kind, names.into_iter().collect::<Vec<_>>().join(", "));
    }
}

const WIND: Vec2 = Vec2::new(0.928, 0.371);
const TEXEL: f32 = 1.0 / 16.0;

/// The shader's `gust`.
fn gust(column: Vec2, t: f32) -> f32 {
    let along = column.dot(WIND);
    let across = column.dot(Vec2::new(-WIND.y, WIND.x));
    0.5 + 0.3 * (TAU * (along / 96.0 - t / 12.0)).sin() + 0.2 * (TAU * (along / 61.0 + across / 140.0 - t / 7.5)).sin()
}

/// The shader's `lattice_phase`.
fn lattice_phase(a: i32, b: i32) -> Vec2 {
    let mut h = (a as u32).wrapping_mul(2654435769) ^ (b as u32).wrapping_mul(3266489917);
    h = (h ^ (h >> 15)).wrapping_mul(2246822519);
    h ^= h >> 13;
    Vec2::new((h & 0xFFFF) as f32, (h >> 16) as f32) / 32767.5 - 1.0
}

/// The shader's `leaf_sway`, at wind strength `strength`.
fn leaf_sway(origin: IVec3, local: Vec3, t: f32, strength: f32) -> Vec3 {
    let f = local / 32.0;
    let far = origin + 32;
    let lerp = |a: f32, b: f32, t: f32| a * (1.0 - t) + b * t;
    let gusts = |x: i32, z: i32| gust(Vec2::new(x as f32, z as f32), t);
    let swing = |force: f32| 0.25 + 0.5 * force;
    let by_x = [origin.z, far.z].map(|z| lerp(gusts(origin.x, z), gusts(far.x, z), f.x));
    let by_z = [origin.x, far.x].map(|x| lerp(gusts(x, origin.z), gusts(x, far.z), f.z));
    let force = lerp(by_x[0], by_x[1], f.z);
    let across = |ends: [i32; 2], forces: [f32; 2], along: f32| {
        let end = |i: usize| {
            let phase = lattice_phase(origin.y, ends[i]) * (1.0 - f.y) + lattice_phase(far.y, ends[i]) * f.y;
            phase * swing(forces[i])
        };
        end(0) * (1.0 - along) + end(1) * along
    };
    let p = (origin & IVec3::splat(127)).as_vec3() + local;
    let clock = (t / Vec3::new(3.0, 2.4, 3.6)).fract_gl();
    let a = TAU * (p / Vec3::new(8.0, 4.0, 8.0) - clock).fract_gl();
    let flutter = Vec3::new(
        Vec2::new(a.x.sin(), a.x.cos()).dot(across([origin.z, far.z], by_x, f.z)),
        0.45 * a.y.sin() * swing(force),
        Vec2::new(a.z.sin(), a.z.cos()).dot(across([!origin.x, !far.x], by_z, f.x)),
    );
    let lean = Vec3::new(WIND.x, 0.0, WIND.y) * (0.75 * force);
    (lean + flutter) * ((0.6 + 0.6 * strength) * TEXEL)
}

/// Chunks near the origin, across it and far out, at several times.
fn chunks() -> impl Iterator<Item = (IVec3, f32)> {
    [IVec3::ZERO, IVec3::new(-32, 64, -32), IVec3::new(96, 32, -160), IVec3::new(40_000, 96, -2_000_032)]
        .into_iter()
        .flat_map(|o| [0.0, 7.3, 1234.5, 3599.9].map(|t| (o, t)))
}

/// A merged leaf quad's edge runs straight between its two moved ends. A
/// smaller neighbour's corner in the middle of it must land on that line:
/// the two movements across the edge are linear along it. The one along it
/// slides the corner, which leaves the line by under a hundredth of a texel.
#[test]
fn a_leaf_corner_stays_on_the_edge_it_touches() {
    for (origin, t) in chunks() {
        for axis in 0..3 {
            for (u, v) in [(0.0, 0.0), (5.0, 17.0), (32.0, 9.0), (31.0, 32.0)] {
                for (from, at, to) in [(0.0, 1.0, 32.0), (3.0, 7.0, 12.0), (8.0, 9.0, 10.0), (20.0, 31.0, 32.0)] {
                    let point = |along: f32| {
                        let mut p = Vec3::ZERO;
                        (p[axis], p[(axis + 1) % 3], p[(axis + 2) % 3]) = (along, u, v);
                        leaf_sway(origin, p, t, 1.0)
                    };
                    let (a, b, c) = (point(from), point(to), point(at));
                    let line = a.lerp(b, (at - from) / (to - from));
                    for across in [(axis + 1) % 3, (axis + 2) % 3] {
                        let gap = (line[across] - c[across]).abs();
                        assert!(gap < 1e-6, "{origin} axis {axis} at {at}: a gap of {gap} blocks");
                    }
                    let edge = b - a + Vec3::AXES[axis] * (to - from);
                    let corner = c - a + Vec3::AXES[axis] * (at - from);
                    let gap = corner.reject_from(edge).length();
                    assert!(gap < 0.01 * TEXEL, "{origin} axis {axis} at {at}: {gap} blocks off the edge");
                }
            }
        }
    }
}

/// Both chunks beside a border move the corners they share alike, and no
/// leaf leaves its shadow: under a texel and a half in a storm.
#[test]
fn leaves_agree_across_chunks_and_stay_close() {
    let mut most = [0.0f32; 2];
    for (origin, t) in chunks() {
        for (u, v) in [(0.0, 0.0), (5.0, 17.0), (32.0, 9.0), (31.0, 32.0)] {
            for axis in 0..3 {
                let mut p = Vec3::ZERO;
                (p[axis], p[(axis + 1) % 3], p[(axis + 2) % 3]) = (32.0, u, v);
                let mut next = origin;
                next[axis] += 32;
                let mut q = p;
                q[axis] = 0.0;
                let gap = (leaf_sway(origin, p, t, 1.0) - leaf_sway(next, q, t, 1.0)).abs().max_element();
                assert!(gap < 1e-5, "{origin} axis {axis}: {gap}");
            }
        }
        for i in 0..4096 {
            let p = Vec3::new((i % 16) as f32 * 2.0, (i / 16 % 16) as f32 * 2.0, (i / 256) as f32 * 2.0);
            for (most, strength) in most.iter_mut().zip([0.35, 1.0]) {
                *most = most.max(leaf_sway(origin, p, t, strength).abs().max_element());
            }
        }
    }
    assert!(most[0] < 1.3 * TEXEL && most[1] < 2.0 * TEXEL, "{most:?} blocks");
    assert!(most[0] > 0.5 * TEXEL, "too little to see: {most:?} blocks");
}

/// The mirror above is the shader's text, and every period of the wind
/// divides the hour after which the clock wraps.
#[test]
fn the_wind_mirror_and_its_periods_hold() {
    for line in [
        "0.5 + 0.3 * sin(WIND_TAU * (along / 96.0 - t / 12.0)) + 0.2 * sin(WIND_TAU * (along / 61.0 + across / 140.0 - t / 7.5));",
        "var h = bitcast<u32>(a) * 2654435769u ^ bitcast<u32>(b) * 3266489917u;",
        "h = (h ^ (h >> 15u)) * 2246822519u;",
        "let a = WIND_TAU * fract(p / vec3<f32>(8.0, 4.0, 8.0) - fract(t / vec3<f32>(3.0, 2.4, 3.6)));",
        "0.45 * sin(a.y) * (0.25 + 0.5 * force),",
        "let swing_x = 0.25 + 0.5 * by_x;",
        "lattice_phase(far.y, origin.z), f.y) * swing_x.x,",
        "let lean = vec3<f32>(g.wind.x, 0.0, g.wind.y) * (0.75 * force);",
        "return (lean + flutter) * ((0.6 + 0.6 * g.wind.z) * TEXEL);",
        // A tall plant's halves meet.
        "case SWAY_LOWER: { reach = 0.7 * h; }",
        "case SWAY_UPPER: { reach = 0.7 + 1.1 * h; }",
        "if motion == SWAY_SEA_LOWER { reach = 0.9 * h; }",
        "if motion == SWAY_SEA_UPPER { reach = 0.9 + 1.6 * h; }",
    ] {
        assert!(SHADER.contains(line), "surface.wgsl no longer has: {line}");
    }
    let mut periods = vec![3.0, 2.4, 3.6, 1.2];
    for text in SHADER.split("t / ").skip(1) {
        let number: String = text.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        periods.extend(number.parse::<f64>().ok());
    }
    assert!(periods.len() > 12);
    for period in periods {
        let turns = 3600.0 / period;
        assert!((turns - turns.round()).abs() < 1e-9, "{period} s doesn't divide the clock's hour");
    }
}

/// entity.wgsl's highlight constants.
fn sheen(name: &str) -> u32 {
    let entity = include_str!("shaders/entity.wgsl");
    let at = format!("const {name}: u32 = ");
    let text = entity.split(&at).nth(1).unwrap_or_else(|| panic!("entity.wgsl has no {name}"));
    text.split("u;").next().unwrap().parse().unwrap()
}

/// Each armour sheet's highlight, by its material (`entity::armor`):
/// leather and its overlay none, trims a dull polish.
fn armour_sheen() -> String {
    use crate::entity::armor::{self, ArmorKind};
    assert_eq!(armor::ARRAY_LAYERS, 64);
    let of = |kind: ArmorKind| match kind {
        ArmorKind::Leather => sheen("SHEEN_NONE"),
        ArmorKind::Chain | ArmorKind::Iron => sheen("SHEEN_IRON"),
        ArmorKind::Gold => sheen("SHEEN_GOLD"),
        ArmorKind::Diamond => sheen("SHEEN_DIAMOND"),
        ArmorKind::Netherite => sheen("SHEEN_NETHERITE"),
        ArmorKind::Turtle => sheen("SHEEN_SHELL"),
        ArmorKind::Copper => sheen("SHEEN_COPPER"),
    };
    let mut codes = [sheen("SHEEN_POLISH"); 64];
    // Layer 0 is the player's skin.
    codes[0] = sheen("SHEEN_NONE");
    for kind in ArmorKind::ALL {
        for inner in [false, true] {
            codes[usize::from(armor::layer(kind, inner))] = of(kind);
            codes[usize::from(armor::leather_overlay(inner))] = sheen("SHEEN_NONE");
        }
        codes[usize::from(armor::baby_layer(kind))] = of(kind);
    }
    codes[usize::from(armor::baby_leather_overlay())] = sheen("SHEEN_NONE");
    let words: Vec<String> = codes
        .chunks(8)
        .map(|c| format!("0x{:08X}u", c.iter().enumerate().fold(0, |w, (i, &k)| w | k << (4 * i))))
        .collect();
    format!("const ARMOUR_SHEEN = array<u32, 8>({});\n", words.join(", "))
}

/// Armour shines by its material and the golems by theirs, and both
/// shaders that draw them share the weather and highlights.
#[test]
fn actors_shine_by_their_material() {
    let entity = include_str!("shaders/entity.wgsl");
    let copy = entity.split("// ARMOUR_SHEEN begin\n").nth(1).unwrap().split("// ARMOUR_SHEEN end").next().unwrap();
    let table = armour_sheen();
    assert!(copy == table, "put this between the ARMOUR_SHEEN marks in entity.wgsl:\n{table}");
    use crate::entity::model::{SHEEN_COPPER, SHEEN_IRON, SHEEN_POLISH};
    for (name, value) in [("SHEEN_IRON", SHEEN_IRON), ("SHEEN_COPPER", SHEEN_COPPER), ("SHEEN_POLISH", SHEEN_POLISH)] {
        assert_eq!(sheen(name), u32::from(value), "{name}");
    }
    assert!(sheen("SHEEN_POLISH") < 15, "a code fits its four bits");
    for shader in [ENTITY_WGSL, MODEL_WGSL] {
        assert!(shader.contains("c = actor_surface("));
    }
}
