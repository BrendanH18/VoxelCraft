//! v1.8 Track 3 (DEF-05): the second round of pack models, with packs held
//! in memory over Java's own files: blockstate files that read the
//! connection properties the game derives, `tintindex`, `light_emission`
//! and the ambient occlusion flag, and item definitions evaluated for the
//! stack, its holder and the place it is drawn.

use glam::{IVec3, Vec3};
use serde_json::{Value, json};

use super::tests::{MemoryPack, cuboid, fence_pack};
use super::*;
use crate::inventory::Stack;
use crate::item::Item;
use crate::world::block::Facing;

// --------------------------------------------------------------------------
// Blocks

/// The faces `model` draws at the origin.
fn faces_of<'a>(baked: &'a Baked, model: &StateModel) -> Vec<&'a BlockFace> {
    let mut out = Vec::new();
    model.pick([0, 0, 0], |r, _| out.extend(&baked.blocks.faces[r]));
    out
}

#[test]
fn piston_heads_keep_both_arm_lengths_for_motion() {
    let pack = MemoryPack::default()
        .with(
            "minecraft/blockstates/piston_head.json",
            json!({"variants": {
                "short=false": {"model": "example:block/long"},
                "short=true": {"model": "example:block/short"}
            }}),
        )
        .with("example/models/block/long.json", cuboid([0; 3], [16; 3], "minecraft:block/stone"))
        .with("example/models/block/short.json", cuboid([0; 3], [12; 3], "minecraft:block/stone"));
    let baked = bake_all(&pack);
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    let head = crate::world::redstone_blocks::piston_head(2, true);
    let long = baked.blocks.loose_model(head, false).unwrap();
    let short = baked.blocks.loose_model(head, true).unwrap();
    assert_eq!(Some(long), baked.blocks.model_at(head, &|_| Block::AIR));
    let reach = |m| faces_of(&baked, m).iter().flat_map(|f| f.pos.map(|p| p[0])).max().unwrap();
    assert_eq!((reach(long), reach(short)), (16 * 256, 12 * 256));
}

#[test]
fn a_fence_draws_the_arms_its_neighbours_give_it() {
    let baked = bake_all(&fence_pack());
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    assert_eq!(baked.blocks.ids, ["oak_fence"]);
    let fence = Block::OAK_FENCE;
    assert_ne!(baked.blocks.state[usize::from(fence.0)] & STATE_DERIVED, 0);
    // No model without its neighbours.
    assert!(baked.blocks.model(fence).is_none());
    // Alone: the post. Every combination of arms has its model.
    assert_eq!(baked.blocks.model_combo(fence, 0).unwrap().parts.len(), 1);
    for combo in 0..Derived::Fence.combos() {
        let parts = baked.blocks.model_combo(fence, combo).unwrap().parts.len();
        assert_eq!(parts, 1 + combo.count_ones() as usize, "combination {combo}");
    }
    // Among neighbours: a fence to the east and a solid block to the
    // south join; leaves to the north don't (`isExceptionForConnection`).
    let at = |d: IVec3| {
        if d == Facing::East.offset() {
            fence
        } else if d == Facing::South.offset() {
            Block::STONE
        } else if d == Facing::North.offset() {
            Block::LEAVES
        } else {
            Block::AIR
        }
    };
    let m = baked.blocks.model_at(fence, &at).unwrap();
    assert_eq!(m.parts.len(), 3);
    let faces = faces_of(&baked, m);
    assert_eq!(faces.len(), 18, "the post and two rails");
    // The rails reach east and south: the pack's model turned by `y`.
    let reach = |axis: usize| faces.iter().flat_map(|f| f.pos.iter().map(move |p| p[axis])).max().unwrap();
    assert_eq!((reach(0), reach(2)), (4096, 4096));
    let low = |axis: usize| faces.iter().flat_map(|f| f.pos.iter().map(move |p| p[axis])).min().unwrap();
    assert_eq!((low(0), low(2)), (7 * 256, 7 * 256), "nothing reaches west or north");
}

#[test]
fn note_models_use_the_same_substrate_and_head_as_playback() {
    use crate::world::{copper, gadgets, skulls};
    let pack = MemoryPack::default()
        .with(
            "minecraft/blockstates/note_block.json",
            json!({"multipart": [
                {"apply": {"model":"example:block/base"}},
                {"when": {"instrument":"trumpet_exposed"}, "apply": {"model":"example:block/copper"}},
                {"when": {"instrument":"creeper"}, "apply": {"model":"example:block/head"}}
            ]}),
        )
        .with("example/models/block/base.json", cuboid([0, 0, 0], [16, 8, 16], "minecraft:block/stone"))
        .with("example/models/block/copper.json", cuboid([0, 8, 0], [16, 12, 16], "minecraft:block/stone"))
        .with("example/models/block/head.json", cuboid([0, 8, 0], [16, 16, 16], "minecraft:block/stone"));
    let baked = bake_all(&pack);
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    let copper = copper::block(copper::Family::Block, copper::Stage::Exposed, 0);
    let head = skulls::item_block(skulls::Kind::Creeper);
    for (below, above, height) in [(Block::AIR, Block::AIR, 8), (copper, Block::AIR, 12), (copper, head, 16)] {
        let model = baked.blocks.model_at(gadgets::NOTE, &|d| if d.y == 1 { above } else { below }).unwrap();
        let top = faces_of(&baked, model).iter().flat_map(|f| f.pos.map(|p| p[1])).max().unwrap();
        assert_eq!(top, height * 256);
    }
}

#[test]
fn walls_panes_and_wire_read_their_sides() {
    let side = |facing: &str, value: &str, model: &str, y: u32| json!({"when": {facing: value}, "apply": {"model": model, "y": y}});
    let pack = MemoryPack::default()
        .with(
            "minecraft/blockstates/cobblestone_wall.json",
            json!({"multipart": [
                {"when": {"up": "true"}, "apply": {"model": "example:block/post"}},
                side("north", "low", "example:block/low", 0), side("east", "low", "example:block/low", 90),
                side("south", "low", "example:block/low", 180), side("west", "low", "example:block/low", 270),
                side("north", "tall", "example:block/tall", 0), side("east", "tall", "example:block/tall", 90),
                side("south", "tall", "example:block/tall", 180), side("west", "tall", "example:block/tall", 270)
            ]}),
        )
        .with("example/models/block/post.json", cuboid([4, 0, 4], [12, 16, 12], "minecraft:block/cobblestone"))
        .with("example/models/block/low.json", cuboid([5, 0, 0], [11, 14, 8], "minecraft:block/cobblestone"))
        .with("example/models/block/tall.json", cuboid([5, 0, 0], [11, 16, 8], "minecraft:block/stone"))
        // Java's own blockstate files, which name these models.
        .with("minecraft/models/block/glass_pane_side.json", cuboid([7, 0, 0], [9, 16, 7], "minecraft:block/glass"))
        .with("minecraft/models/block/redstone_dust_dot.json", cuboid([6, 0, 6], [10, 1, 10], "minecraft:block/stone"));
    let baked = bake_all(&pack);
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    for id in ["cobblestone_wall", "glass_pane", "redstone_wire"] {
        assert!(baked.blocks.ids.iter().any(|i| i == id), "{id} in {:?}", baked.blocks.ids);
    }
    // A wall between two walls runs low, and needs no post; with a block
    // on top its sides are tall.
    let wall = Block::COBBLESTONE_WALL;
    let row = |above: Block| {
        move |d: IVec3| {
            if d == Facing::East.offset() || d == Facing::West.offset() {
                wall
            } else if d == IVec3::Y {
                above
            } else {
                Block::AIR
            }
        }
    };
    let stone = Layers::game_layer("block/stone", true).unwrap();
    let low = faces_of(&baked, baked.blocks.model_at(wall, &row(Block::AIR)).unwrap());
    // The default state stores `up`, which the game keeps up to date as
    // its neighbours change (`WallBlock.updateShape`): the post stays.
    assert_eq!(low.len(), 18, "two low sides and the post");
    assert!(low.iter().all(|f| f.layer != stone));
    let tall = faces_of(&baked, baked.blocks.model_at(wall, &row(Block::STONE)).unwrap());
    assert!(tall.iter().filter(|f| f.layer == stone).count() == 12, "two tall sides");
    // Alone it is the post.
    assert_eq!(faces_of(&baked, baked.blocks.model_at(wall, &|_| Block::AIR).unwrap()).len(), 6);

    // A pane beside a pane: Java's own blockstate file, the pack's side.
    let pane = Block::GLASS_PANE;
    let glass = Layers::game_layer("block/glass", true).unwrap();
    let joined = |d: IVec3| if d == Facing::North.offset() { pane } else { Block::AIR };
    let sides = |at: &dyn Fn(IVec3) -> Block| {
        let m = baked.blocks.model_at(pane, at).expect("the pane is the pack's");
        faces_of(&baked, m).iter().filter(|f| f.layer == glass && f.pos.iter().any(|p| p[1] == 0)).count()
    };
    assert!(sides(&joined) > sides(&|_| Block::AIR), "the joined side is the pack's box");

    // Wire: a lone dot takes the pack's model of it.
    let wire = crate::world::redstone_blocks::WIRE;
    let dot = faces_of(&baked, baked.blocks.model_at(wire, &|_| Block::AIR).unwrap());
    assert!(dot.iter().any(|f| f.layer == stone), "{dot:?}");
}

#[test]
fn tintindex_picks_the_blocks_tint_source() {
    // Grass has one source (the grass colour): index 0 takes it, index 1
    // is past the list (white), and a face without an index is untinted.
    let pack = MemoryPack::default().with(
        "minecraft/models/block/grass_block.json",
        json!({"textures": {"t": "minecraft:block/grass_block_top", "particle": "#t"},
            "elements": [{"from": [0, 0, 0], "to": [16, 16, 16], "faces": {
                "up": {"texture": "#t", "tintindex": 0},
                "north": {"texture": "#t", "tintindex": 1},
                "south": {"texture": "#t"}}}]}),
    );
    let baked = bake_all(&pack);
    let m = baked.blocks.model(Block::GRASS).expect("grass is the pack's");
    let faces = faces_of(&baked, m);
    let face = |dir: u8| faces.iter().find(|f| f.dir == dir).unwrap();
    let grass = crate::world::biome_tint::TintKind::Grass as u32;
    assert_eq!((face(2).tint, face(2).flags & FLAG_TINTED), (grass, FLAG_TINTED));
    assert_eq!((face(5).tint, face(5).flags & FLAG_TINTED), (0, 0));
    assert_eq!((face(4).tint, face(4).flags & FLAG_TINTED), (0, 0));

    // Pink petals: index 0 is blank, index 1 the grass colour.
    let petals = tint_sources("pink_petals", Block::AIR);
    assert_eq!(petals, [TintSource::Blank, TintSource::Biome(crate::world::biome_tint::TintKind::Grass)]);
    // Redstone wire's colour follows its power; stems their age.
    assert_eq!(redstone_colour(0), 0x4C_0000);
    // `ARGB.colorFromFloat` floors: `1f * 1f * 0.7f - 0.5f` is a little under 0.2.
    assert_eq!(redstone_colour(15), 0xFF_3200);
    assert_eq!(tint_sources("birch_leaves", Block::AIR), [TintSource::Constant(0x80_A755)]);
    assert_eq!(tint_sources("lily_pad", Block::AIR), [TintSource::Constant(0x20_8030)]);
    assert!(tint_sources("stone", Block::STONE).is_empty());
}

/// A fixed colour reaches the face when the pack paints the texture (the
/// game's own art already has it).
#[cfg(feature = "client")]
#[test]
fn a_fixed_tint_colours_a_packs_own_texture() {
    use crate::resource_pack::textures::{Image, encode_png};
    let grey = encode_png(&Image { w: 16, h: 16, px: vec![[200, 200, 200, 255]; 256] });
    let mut pack = MemoryPack::default().with(
        "minecraft/models/block/birch_leaves.json",
        json!({"textures": {"t": "example:block/leaf", "particle": "#t"},
            "elements": [{"from": [0, 0, 0], "to": [16, 16, 16], "faces": {
                "up": {"texture": "#t", "tintindex": 0}, "down": {"texture": "#t"}}}]}),
    );
    pack.0.insert("example/textures/block/leaf.png".into(), grey);
    let baked = bake_all(&pack);
    let birch = (1..crate::world::block::STATE_CAPACITY as u16)
        .map(Block)
        .find(|&b| crate::commands::blocks::java_id(b) == "birch_leaves")
        .unwrap();
    let faces = faces_of(&baked, baked.blocks.model(birch).expect("birch leaves are the pack's"));
    let up = faces.iter().find(|f| f.dir == 2).unwrap();
    let down = faces.iter().find(|f| f.dir == 3).unwrap();
    assert_eq!(up.tint, TINT_CONSTANT | 0x80_A755);
    assert_eq!(down.tint, 0);
    // The tinted face has its own layer (painted for the palette), the
    // plain one another; both are the pack's reserved layers.
    assert_ne!(up.layer, down.layer);
    assert!((TEX..TEX_END).contains(&up.layer) && (TEX..TEX_END).contains(&down.layer));
}

#[test]
fn emission_and_the_ambient_occlusion_flag_are_baked() {
    let glow = json!({"ambientocclusion": false, "textures": {"t": "minecraft:block/glowstone", "particle": "#t"},
        "elements": [
            {"from": [0, 0, 0], "to": [16, 8, 16], "light_emission": 11, "faces": {"up": {"texture": "#t"}}},
            {"from": [0, 8, 0], "to": [16, 16, 16], "faces": {"up": {"texture": "#t"}}}]});
    let pack = MemoryPack::default()
        .with("minecraft/models/block/stone.json", glow)
        .with(
            "minecraft/blockstates/dirt.json",
            json!({"multipart": [
                {"apply": {"model": "minecraft:block/cobblestone"}},
                {"apply": {"model": "minecraft:block/stone"}}]}),
        )
        .with(
            "minecraft/blockstates/cobblestone.json",
            json!({"multipart": [
                {"apply": {"model": "minecraft:block/stone"}},
                {"apply": {"model": "minecraft:block/dirt"}}]}),
        );
    let baked = bake_all(&pack);
    let stone = baked.blocks.model(Block::STONE).unwrap();
    let faces = faces_of(&baked, stone);
    assert_eq!(faces.iter().map(|f| f.emission).collect::<Vec<_>>(), [11, 0]);
    assert!(faces.iter().all(|f| f.flags & FLAG_NO_AO != 0));
    assert!(!stone.parts[0].choices[0].ao);
    // `ModelBlockRenderer.tesselateBlock`: the first part's model says
    // whether the whole block is lit with ambient occlusion.
    let ao = |b: Block| {
        let mut flags = Vec::new();
        baked.blocks.model(b).unwrap().pick([0, 0, 0], |_, ao| flags.push(ao));
        flags
    };
    assert_eq!(ao(Block::DIRT), [true, true], "cobblestone first: smooth, the glowing part too");
    assert_eq!(ao(Block::COBBLESTONE), [false, false], "the pack's model first: flat, dirt too");
}

// --------------------------------------------------------------------------
// Items

fn item(id: &str) -> Item {
    let names = crate::java_registry::registry_names();
    let english =
        names["items"][id].as_str().or_else(|| names["blocks"][id].as_str()).unwrap_or_else(|| panic!("{id}"));
    crate::java_registry::item(id, english).unwrap_or_else(|| panic!("{id}"))
}

fn icon(id: &str) -> u16 {
    item(id).icon_layer().unwrap_or_else(|| panic!("{id} has no icon"))
}

/// Java's own flat model of item `id`.
fn sprite(id: &str) -> Value {
    json!({"type": "minecraft:model", "model": format!("minecraft:item/{id}")})
}

fn one(id: &str) -> Stack {
    Stack::new(item(id), 1)
}

fn given(text: &str) -> Stack {
    crate::agent::item_argument::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

const THING: View = View::new(DisplayContext::Ground, Holder::Thing);
const MOB: View = View::new(DisplayContext::ThirdPersonRightHand, Holder::Living);

/// The sprite `stack` shows as in `view`.
fn flat(baked: &Baked, stack: &Stack, view: View, scene: &Scene) -> Option<u16> {
    match baked.items.shown(stack, view, scene) {
        Shown::Flat { layer, .. } => Some(layer),
        _ => None,
    }
}

fn tint(baked: &Baked, stack: &Stack, view: View, scene: &Scene) -> Option<[u8; 3]> {
    match baked.items.shown(stack, view, scene) {
        Shown::Flat { tint, .. } => tint,
        other => panic!("{other:?}"),
    }
}

fn dial(yaw: f32, dimension: crate::world::terrain::Dimension) -> crate::item::Dial {
    crate::item::Dial {
        yaw,
        x: 0.0,
        z: 0.0,
        spawn_x: 10.0,
        spawn_z: 0.0,
        spawn_dimension: crate::world::terrain::Dimension::Overworld,
        dimension,
        lodestone: None,
        day_time: 0.0,
        spin: 0.0,
        clock_spin: 0.0,
        death: None,
    }
}

#[test]
fn an_empty_model_draws_nothing() {
    let pack = MemoryPack::default()
        .with("minecraft/items/apple.json", json!({"model": {"type": "minecraft:empty"}}))
        .with(
            "minecraft/items/stick.json",
            json!({"model": {"type": "minecraft:select", "property": "minecraft:display_context",
                "cases": [{"when": ["gui", "ground"], "model": {"type": "minecraft:empty"}}],
                "fallback": sprite("stick")}}),
        )
        .with(
            "minecraft/items/stone.json",
            json!({"model": {"type": "minecraft:composite", "models": [
                {"type": "minecraft:empty"},
                {"type": "minecraft:condition", "property": "minecraft:damaged",
                    "on_true": sprite("stick"), "on_false": {"type": "minecraft:empty"}}]}}),
        )
        // A model with neither elements nor `item/generated` has no geometry.
        .with(
            "minecraft/items/diamond.json",
            json!({"model": {"type": "minecraft:model", "model": "example:item/bare"}}),
        )
        .with("example/models/item/bare.json", json!({"textures": {"particle": "minecraft:item/diamond"}}));
    let baked = bake_all(&pack);
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    let scene = Scene::default();
    for context in DisplayContext::ALL {
        for holder in [Holder::None, Holder::Thing, Holder::Player, Holder::Living] {
            let view = View::new(context, holder);
            assert_eq!(baked.items.kind(&one("apple"), view, &scene), Kind::Nothing, "{context:?}");
            assert!(matches!(baked.items.shown(&one("apple"), view, &scene), Shown::Nothing));
            assert_eq!(baked.items.kind(&one("stone"), view, &scene), Kind::Nothing);
            assert_eq!(baked.items.kind(&one("diamond"), view, &scene), Kind::Nothing);
            let stick = baked.items.kind(&one("stick"), view, &scene);
            let hidden = matches!(context, DisplayContext::Gui | DisplayContext::Ground);
            assert_eq!(stick, if hidden { Kind::Nothing } else { Kind::Flat }, "{context:?}");
        }
    }
}

#[test]
fn definitions_see_where_the_stack_is_drawn() {
    let sprites =
        ["apple", "golden_apple", "stick", "diamond", "emerald", "gold_ingot", "iron_ingot", "coal", "bone", "feather"];
    let cases: Vec<Value> = DisplayContext::ALL
        .iter()
        .zip(sprites)
        .skip(1)
        .map(|(c, s)| json!({"when": c.name(), "model": sprite(s)}))
        .collect();
    let pack = MemoryPack::default().with(
        "minecraft/items/apple.json",
        json!({"model": {"type": "minecraft:select", "property": "minecraft:display_context",
            "cases": cases, "fallback": sprite("apple")}}),
    );
    let baked = bake_all(&pack);
    let scene = Scene::default();
    for (context, sprite) in DisplayContext::ALL.into_iter().zip(sprites) {
        let got = flat(&baked, &one("apple"), View::new(context, Holder::Thing), &scene);
        assert_eq!(got, Some(icon(sprite)), "{context:?}");
    }
    // A slot is `gui`, drawn for the local player.
    assert_eq!((View::GUI.context, View::GUI.holder), (DisplayContext::Gui, Holder::Player));
    // The view is the thread's until its guard drops.
    assert_eq!(view().context, DisplayContext::Gui);
    {
        let _hand = enter(View::new(DisplayContext::Head, Holder::Living));
        assert_eq!((view().context, view().holder), (DisplayContext::Head, Holder::Living));
        {
            let _inner = enter(THING);
            assert_eq!(view().context, DisplayContext::Ground);
        }
        assert_eq!(view().context, DisplayContext::Head);
    }
    assert_eq!(view().context, DisplayContext::Gui);
}

#[test]
fn custom_model_data_drives_every_kind_of_dispatch() {
    let pack = MemoryPack::default()
        .with(
            "minecraft/items/diamond.json",
            json!({"model": {"type": "minecraft:range_dispatch", "property": "minecraft:custom_model_data",
                "index": 1, "scale": 2.0,
                "entries": [{"threshold": 2, "model": sprite("gold_ingot")}, {"threshold": 1, "model": sprite("emerald")}],
                "fallback": sprite("diamond")}}),
        )
        .with(
            "minecraft/items/emerald.json",
            json!({"model": {"type": "minecraft:condition", "property": "minecraft:custom_model_data",
                "on_true": sprite("coal"), "on_false": sprite("emerald")}}),
        )
        .with(
            "minecraft/items/coal.json",
            json!({"model": {"type": "minecraft:select", "property": "minecraft:custom_model_data",
                "cases": [{"when": "wand", "model": sprite("stick")}, {"when": ["a", "b"], "model": sprite("bone")}],
                "fallback": sprite("coal")}}),
        )
        .with(
            "minecraft/items/bone.json",
            json!({"model": {"type": "minecraft:model", "model": "minecraft:item/bone",
                "tints": [{"type": "minecraft:custom_model_data", "index": 1, "default": 0x11_2233}]}}),
        );
    let baked = bake_all(&pack);
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    let scene = Scene::default();
    let shows = |text: &str| flat(&baked, &given(text), View::GUI, &scene);
    // Floats, scaled: no value is 0 (below every threshold: the fallback).
    assert_eq!(shows("diamond"), Some(icon("diamond")));
    assert_eq!(shows("diamond[custom_model_data={floats:[9.0f]}]"), Some(icon("diamond")));
    assert_eq!(shows("diamond[custom_model_data={floats:[0f,0.5f]}]"), Some(icon("emerald")));
    assert_eq!(shows("diamond[custom_model_data={floats:[0f,0.99f]}]"), Some(icon("emerald")));
    assert_eq!(shows("diamond[custom_model_data={floats:[0f,1.2f]}]"), Some(icon("gold_ingot")));
    // Flags.
    assert_eq!(shows("emerald"), Some(icon("emerald")));
    assert_eq!(shows("emerald[custom_model_data={flags:[true]}]"), Some(icon("coal")));
    assert_eq!(shows("emerald[custom_model_data={flags:[false,true]}]"), Some(icon("emerald")));
    // Strings.
    assert_eq!(shows("coal[custom_model_data={strings:[\"wand\"]}]"), Some(icon("stick")));
    assert_eq!(shows("coal[custom_model_data={strings:[\"b\"]}]"), Some(icon("bone")));
    assert_eq!(shows("coal[custom_model_data={strings:[\"c\"]}]"), Some(icon("coal")));
    assert_eq!(shows("coal"), Some(icon("coal")));
    // Colours.
    assert_eq!(tint(&baked, &one("bone"), View::GUI, &scene), Some([0x11, 0x22, 0x33]));
    let orange = given("bone[custom_model_data={colors:[0,16744448]}]");
    assert_eq!(tint(&baked, &orange, View::GUI, &scene), Some([255, 128, 0]));
}

#[test]
fn the_stack_itself_is_read() {
    let range = |property: &str, extra: Value, entries: &[(f64, &str)], fallback: &str| {
        let mut v = json!({"type": "minecraft:range_dispatch", "property": property, "fallback": sprite(fallback),
            "entries": entries.iter().map(|(t, s)| json!({"threshold": t, "model": sprite(s)})).collect::<Vec<_>>()});
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        json!({"model": v})
    };
    let pack = MemoryPack::default()
        // Normalized damage (the default): 0 to 1 of the durability.
        .with(
            "minecraft/items/iron_sword.json",
            range("minecraft:damage", json!({}), &[(0.0, "iron_sword"), (0.5, "stick"), (0.9, "bone")], "coal"),
        )
        // Plain damage and the conditions on it.
        .with(
            "minecraft/items/iron_pickaxe.json",
            json!({"model": {"type": "minecraft:condition", "property": "minecraft:broken", "on_true": sprite("bone"),
                "on_false": {"type": "minecraft:condition", "property": "minecraft:damaged",
                    "on_true": range("minecraft:damage", json!({"normalize": false}),
                        &[(100.0, "stick")], "coal")["model"].clone(),
                    "on_false": sprite("iron_pickaxe")}}}),
        )
        .with(
            "minecraft/items/apple.json",
            range("minecraft:count", json!({"normalize": false}), &[(2.0, "golden_apple"), (33.0, "diamond")], "apple"),
        )
        .with(
            "minecraft/items/arrow.json",
            range("minecraft:count", json!({}), &[(0.5, "stick"), (1.0, "bone")], "arrow"),
        )
        .with(
            "minecraft/items/bundle.json",
            range("minecraft:bundle/fullness", json!({}), &[(0.0001, "stick")], "coal"),
        )
        .with(
            "minecraft/items/iron_chestplate.json",
            json!({"model": {"type": "minecraft:select", "property": "minecraft:trim_material",
                "cases": [{"when": "minecraft:gold", "model": sprite("gold_ingot")},
                    {"when": ["iron", "copper"], "model": sprite("iron_ingot")}],
                "fallback": sprite("emerald")}}),
        )
        .with(
            "minecraft/items/crossbow.json",
            json!({"model": {"type": "minecraft:select", "property": "minecraft:charge_type",
                "cases": [{"when": "arrow", "model": sprite("arrow")}, {"when": "rocket", "model": sprite("feather")}],
                "fallback": sprite("emerald")}}),
        )
        .with(
            "minecraft/items/stick.json",
            json!({"model": {"type": "minecraft:condition", "property": "minecraft:has_component",
                "component": "minecraft:custom_name", "on_true": sprite("blaze_rod"), "on_false": sprite("stick")}}),
        )
        .with(
            "minecraft/items/bone.json",
            json!({"model": {"type": "minecraft:select", "property": "minecraft:component",
                "component": "minecraft:custom_name",
                "cases": [{"when": "Wand", "model": sprite("blaze_rod")}], "fallback": sprite("bone")}}),
        )
        .with(
            "minecraft/items/iron_axe.json",
            json!({"model": {"type": "minecraft:condition", "property": "minecraft:component",
                "predicate": "minecraft:damage", "value": {"damage": {"min": 5}},
                "on_true": sprite("stick"), "on_false": sprite("diamond")}}),
        );
    let baked = bake_all(&pack);
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    let scene = Scene::default();
    let shows = |s: Stack| flat(&baked, &s, View::GUI, &scene);
    let worn = |id: &str, damage: u16| Stack { damage, ..one(id) };
    assert_eq!(item("iron_sword").durability(), Some(250));
    assert_eq!(shows(worn("iron_sword", 0)), Some(icon("iron_sword")));
    assert_eq!(shows(worn("iron_sword", 124)), Some(icon("iron_sword")));
    assert_eq!(shows(worn("iron_sword", 125)), Some(icon("stick")));
    assert_eq!(shows(worn("iron_sword", 240)), Some(icon("bone")));
    assert_eq!(shows(worn("iron_pickaxe", 0)), Some(icon("iron_pickaxe")));
    assert_eq!(shows(worn("iron_pickaxe", 99)), Some(icon("coal")));
    assert_eq!(shows(worn("iron_pickaxe", 100)), Some(icon("stick")));
    assert_eq!(shows(worn("iron_pickaxe", 249)), Some(icon("bone")), "the next use breaks it");
    let count = |id: &str, count: u8| Stack { count, ..one(id) };
    assert_eq!(shows(count("apple", 1)), Some(icon("apple")));
    assert_eq!(shows(count("apple", 2)), Some(icon("golden_apple")));
    assert_eq!(shows(count("apple", 64)), Some(icon("diamond")));
    assert_eq!(shows(count("arrow", 31)), Some(icon("arrow")));
    assert_eq!(shows(count("arrow", 32)), Some(icon("stick")));
    assert_eq!(shows(count("arrow", 64)), Some(icon("bone")));
    assert_eq!(shows(one("bundle")), Some(icon("coal")), "an empty bundle");
    let trimmed = |material| Stack {
        trim: Some(crate::inventory::components::Trim {
            pattern: crate::inventory::components::TrimPattern::Coast,
            material,
        }),
        ..one("iron_chestplate")
    };
    use crate::inventory::components::TrimMaterial;
    assert_eq!(shows(one("iron_chestplate")), Some(icon("emerald")));
    assert_eq!(shows(trimmed(TrimMaterial::Gold)), Some(icon("gold_ingot")));
    assert_eq!(shows(trimmed(TrimMaterial::Iron)), Some(icon("iron_ingot")));
    assert_eq!(shows(trimmed(TrimMaterial::Diamond)), Some(icon("emerald")));
    // A loaded crossbow is Java's `crossbow` with charged projectiles.
    assert_eq!(shows(Stack::new(Item::CROSSBOW, 1)), Some(icon("emerald")));
    let loaded = Stack::new(Item::CHARGED_CROSSBOW, 1);
    assert_eq!(shows(loaded), Some(icon("arrow")));
    let rocket = Stack { entity_data: crate::session::ranged::FIREWORK_BOLT, ..loaded };
    assert_eq!(shows(rocket), Some(icon("feather")));
    // Components.
    assert_eq!(shows(one("stick")), Some(icon("stick")));
    assert_eq!(shows(given("stick[custom_name=\"Wand\"]")), Some(icon("blaze_rod")));
    assert_eq!(shows(given("bone[custom_name=\"Wand\"]")), Some(icon("blaze_rod")));
    assert_eq!(shows(given("bone[custom_name=\"Club\"]")), Some(icon("bone")));
    assert_eq!(shows(worn("iron_axe", 4)), Some(icon("diamond")));
    assert_eq!(shows(worn("iron_axe", 5)), Some(icon("stick")));
}

#[test]
fn the_holder_and_the_world_are_read() {
    let cond = |property: &str, on_true: &str, on_false: &str| {
        json!({"model": {"type": "minecraft:condition", "property": property,
            "on_true": sprite(on_true), "on_false": sprite(on_false)}})
    };
    let select = |property: &str, cases: &[(&str, &str)], fallback: &str| {
        json!({"model": {"type": "minecraft:select", "property": property, "fallback": sprite(fallback),
            "cases": cases.iter().map(|(w, s)| json!({"when": w, "model": sprite(s)})).collect::<Vec<_>>()}})
    };
    let pack = MemoryPack::default()
        .with(
            "minecraft/items/bow.json",
            json!({"model": {"type": "minecraft:condition", "property": "minecraft:using_item",
                "on_false": sprite("gold_ingot"),
                "on_true": {"type": "minecraft:range_dispatch", "property": "minecraft:use_duration", "scale": 0.05,
                    "entries": [{"threshold": 0.65, "model": sprite("stick")}, {"threshold": 0.9, "model": sprite("bone")}],
                    "fallback": sprite("arrow")}}}),
        )
        .with(
            "minecraft/items/shield.json",
            json!({"model": {"type": "minecraft:range_dispatch", "property": "minecraft:use_duration", "remaining": true,
                "entries": [{"threshold": 100, "model": sprite("stick")}], "fallback": sprite("coal")}}),
        )
        .with(
            "minecraft/items/brush.json",
            json!({"model": {"type": "minecraft:range_dispatch", "property": "minecraft:use_cycle", "period": 10,
                "entries": [{"threshold": 5, "model": sprite("stick")}], "fallback": sprite("iron_ingot")}}),
        )
        .with("minecraft/items/stick.json", select("minecraft:main_hand", &[("left", "bone"), ("right", "stick")], "coal"))
        .with("minecraft/items/apple.json", cond("minecraft:selected", "golden_apple", "apple"))
        .with("minecraft/items/diamond.json", cond("minecraft:carried", "emerald", "diamond"))
        .with("minecraft/items/emerald.json", cond("minecraft:extended_view", "diamond", "emerald"))
        .with("minecraft/items/coal.json", cond("minecraft:view_entity", "diamond", "coal"))
        .with("minecraft/items/fishing_rod.json", cond("minecraft:fishing_rod/cast", "stick", "feather"))
        .with(
            "minecraft/items/bone.json",
            select("minecraft:context_entity_type", &[("minecraft:fox", "feather"), ("player", "stick")], "bone"),
        )
        .with(
            "minecraft/items/feather.json",
            select("minecraft:context_dimension", &[("minecraft:the_nether", "coal"), ("overworld", "stick")], "feather"),
        )
        .with(
            "minecraft/items/crossbow.json",
            json!({"model": {"type": "minecraft:range_dispatch", "property": "minecraft:crossbow/pull",
                "entries": [{"threshold": 0.58, "model": sprite("stick")}, {"threshold": 1.0, "model": sprite("bone")}],
                "fallback": sprite("emerald")}}),
        );
    let baked = bake_all(&pack);
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    let idle = Scene::default();
    let hand = View::new(DisplayContext::FirstPersonRightHand, Holder::Player);
    let using = |stack: Stack, used: u32, remaining: u32| Scene {
        using: Some(Using { stack, used, remaining }),
        ..Scene::default()
    };

    // The local player's use is the scene's, and only of this very stack.
    let bow = one("bow");
    assert_eq!(flat(&baked, &bow, hand, &idle), Some(icon("gold_ingot")));
    assert_eq!(flat(&baked, &bow, hand, &using(bow, 5, 71_995)), Some(icon("arrow")));
    assert_eq!(flat(&baked, &bow, hand, &using(bow, 13, 71_987)), Some(icon("stick")));
    assert_eq!(flat(&baked, &bow, hand, &using(bow, 18, 71_982)), Some(icon("bone")));
    assert_eq!(flat(&baked, &bow, hand, &using(one("shield"), 18, 71_982)), Some(icon("gold_ingot")));
    // Another living holder's is the view's; a thing uses nothing.
    let drawing = View { using: Some((20, 71_980)), ..MOB };
    assert_eq!(flat(&baked, &bow, drawing, &idle), Some(icon("bone")));
    assert_eq!(flat(&baked, &bow, MOB, &using(bow, 20, 71_980)), Some(icon("gold_ingot")));
    assert_eq!(flat(&baked, &bow, THING, &using(bow, 20, 71_980)), Some(icon("gold_ingot")));
    // Ticks left, and the cycle of them.
    let shield = one("shield");
    assert_eq!(flat(&baked, &shield, hand, &using(shield, 1, 150)), Some(icon("stick")));
    assert_eq!(flat(&baked, &shield, hand, &using(shield, 1, 99)), Some(icon("coal")));
    assert_eq!(flat(&baked, &shield, hand, &idle), Some(icon("coal")));
    let brush = one("brush");
    assert_eq!(flat(&baked, &brush, hand, &using(brush, 3, 197)), Some(icon("stick")));
    assert_eq!(flat(&baked, &brush, hand, &using(brush, 9, 191)), Some(icon("iron_ingot")));

    // The main arm.
    let stick = one("stick");
    let lefty = Scene { left_handed: true, ..Scene::default() };
    assert_eq!(flat(&baked, &stick, hand, &idle), Some(icon("stick")));
    assert_eq!(flat(&baked, &stick, hand, &lefty), Some(icon("bone")));
    assert_eq!(flat(&baked, &stick, View { left_handed: true, ..MOB }, &idle), Some(icon("bone")));
    assert_eq!(flat(&baked, &stick, MOB, &lefty), Some(icon("stick")));
    assert_eq!(flat(&baked, &stick, THING, &lefty), Some(icon("coal")), "an item frame has no arm");

    // What the player has selected and carries.
    let apple = one("apple");
    let holding = Scene { selected: Some(apple), carried: Some(one("diamond")), shift: true, ..Scene::default() };
    assert_eq!(flat(&baked, &apple, View::GUI, &holding), Some(icon("golden_apple")));
    assert_eq!(flat(&baked, &Stack { count: 2, ..apple }, View::GUI, &holding), Some(icon("apple")));
    assert_eq!(flat(&baked, &apple, THING, &holding), Some(icon("apple")));
    assert_eq!(flat(&baked, &one("diamond"), View::GUI, &holding), Some(icon("emerald")));
    assert_eq!(flat(&baked, &one("diamond"), View::GUI, &idle), Some(icon("diamond")));
    // Shift held, in a slot only.
    assert_eq!(flat(&baked, &one("emerald"), View::GUI, &holding), Some(icon("diamond")));
    assert_eq!(flat(&baked, &one("emerald"), hand, &holding), Some(icon("emerald")));
    assert_eq!(flat(&baked, &one("emerald"), View::GUI, &idle), Some(icon("emerald")));
    // The camera's entity is the local player.
    assert_eq!(flat(&baked, &one("coal"), hand, &idle), Some(icon("diamond")));
    assert_eq!(flat(&baked, &one("coal"), MOB, &idle), Some(icon("coal")));
    // A cast rod.
    let rod = one("fishing_rod");
    let cast = Scene { fishing: true, selected: Some(rod), ..Scene::default() };
    assert_eq!(flat(&baked, &rod, hand, &cast), Some(icon("stick")));
    assert_eq!(flat(&baked, &rod, hand, &Scene { fishing: false, ..cast.clone() }), Some(icon("feather")));
    assert_eq!(flat(&baked, &rod, MOB, &cast), Some(icon("feather")));

    // Who holds it and where.
    let bone = one("bone");
    assert_eq!(flat(&baked, &bone, MOB.of("fox"), &idle), Some(icon("feather")));
    assert_eq!(flat(&baked, &bone, hand, &idle), Some(icon("stick")));
    assert_eq!(flat(&baked, &bone, MOB.of("allay"), &idle), Some(icon("bone")));
    assert_eq!(flat(&baked, &bone, View::new(DisplayContext::Gui, Holder::None), &idle), Some(icon("bone")));
    use crate::world::terrain::Dimension;
    let feather = one("feather");
    let at = |d: Dimension| Scene { dial: Some(dial(0.0, d)), ..Scene::default() };
    assert_eq!(flat(&baked, &feather, hand, &at(Dimension::Overworld)), Some(icon("stick")));
    assert_eq!(flat(&baked, &feather, hand, &at(Dimension::Nether)), Some(icon("coal")));
    assert_eq!(flat(&baked, &feather, hand, &at(Dimension::End)), Some(icon("feather")));
    assert_eq!(flat(&baked, &feather, THING.at(dial(0.0, Dimension::Nether)), &idle), Some(icon("coal")));

    // A crossbow's pull: the ticks used over its charge time (25).
    let crossbow = Stack::new(Item::CROSSBOW, 1);
    assert_eq!(flat(&baked, &crossbow, hand, &using(crossbow, 10, 18)), Some(icon("emerald")));
    assert_eq!(flat(&baked, &crossbow, hand, &using(crossbow, 15, 13)), Some(icon("stick")));
    assert_eq!(flat(&baked, &crossbow, hand, &using(crossbow, 25, 3)), Some(icon("bone")));
    assert_eq!(flat(&baked, &crossbow, THING, &using(crossbow, 25, 3)), Some(icon("emerald")));
    assert_eq!(flat(&baked, &Stack::new(Item::CHARGED_CROSSBOW, 1), hand, &idle), Some(icon("emerald")));
}

#[test]
fn clocks_and_compasses_turn() {
    let dispatch = |property: &str, extra: Value| {
        let mut v = json!({"type": "minecraft:range_dispatch", "property": property, "wobble": false,
            "entries": [{"threshold": 0.2, "model": sprite("stick")}, {"threshold": 0.4, "model": sprite("bone")},
                {"threshold": 0.7, "model": sprite("coal")}],
            "fallback": sprite("apple")});
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        json!({"model": v})
    };
    let pack = MemoryPack::default()
        .with("minecraft/items/clock.json", dispatch("minecraft:time", json!({"source": "daytime"})))
        .with("minecraft/items/apple.json", dispatch("minecraft:time", json!({"source": "moon_phase"})))
        // A compass's turn of 0 (its target dead ahead) is its own model.
        .with(
            "minecraft/items/compass.json",
            dispatch(
                "minecraft:compass",
                json!({"target": "spawn", "entries": [
                {"threshold": 0.0, "model": sprite("gold_ingot")}, {"threshold": 0.2, "model": sprite("stick")},
                {"threshold": 0.4, "model": sprite("bone")}, {"threshold": 0.7, "model": sprite("coal")}]}),
            ),
        )
        .with("minecraft/items/recovery_compass.json", dispatch("minecraft:compass", json!({"target": "recovery"})));
    let baked = bake_all(&pack);
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    use crate::world::terrain::Dimension;
    let hand = View::new(DisplayContext::FirstPersonRightHand, Holder::Player);
    // Java's yaw 0 (south) is the game's quarter turn.
    let south = std::f32::consts::FRAC_PI_2;
    let scene = |sun_angle: f32, moon_phase: u8| Scene {
        sun_angle,
        moon_phase,
        dial: Some(dial(south, Dimension::Overworld)),
        ..Scene::default()
    };
    let clock = one("clock");
    // The sun's angle over a full turn; the moon's phase over eight.
    assert_eq!(flat(&baked, &clock, hand, &scene(36.0, 0)), Some(icon("apple")));
    assert_eq!(flat(&baked, &clock, hand, &scene(90.0, 0)), Some(icon("stick")));
    assert_eq!(flat(&baked, &clock, hand, &scene(180.0, 0)), Some(icon("bone")));
    assert_eq!(flat(&baked, &clock, hand, &scene(300.0, 0)), Some(icon("coal")));
    assert_eq!(flat(&baked, &one("apple"), hand, &scene(0.0, 4)), Some(icon("bone")));
    assert_eq!(flat(&baked, &one("apple"), hand, &scene(0.0, 1)), Some(icon("apple")));
    // Nobody holds it: 0.
    let nobody = View::new(DisplayContext::Gui, Holder::None);
    assert_eq!(flat(&baked, &clock, nobody, &scene(180.0, 0)), Some(icon("apple")));

    // The spawn is ten blocks east; facing south it is a quarter turn off:
    // `0.5 - (yaw - 0.25 - angle)` with yaw 0 and angle 0 is 0.75.
    let compass = one("compass");
    let frame = View::new(DisplayContext::Fixed, Holder::Thing);
    assert_eq!(
        flat(&baked, &compass, frame.at(dial(south, Dimension::Overworld)), &Scene::default()),
        Some(icon("coal"))
    );
    // Facing east (Java's yaw -90) it is dead ahead: 0.
    assert_eq!(
        flat(&baked, &compass, frame.at(dial(0.0, Dimension::Overworld)), &Scene::default()),
        Some(icon("gold_ingot"))
    );
    // The local player's needle settles on the same turn (no wobble asked).
    let facing = |yaw: f32| Scene { dial: Some(dial(yaw, Dimension::Overworld)), tick: 5, ..Scene::default() };
    assert_eq!(flat(&baked, &compass, hand, &facing(south)), Some(icon("coal")));
    assert_eq!(flat(&baked, &compass, hand, &facing(0.0)), Some(icon("gold_ingot")));
    // A recovery compass points to its holder's last death.
    let died = crate::item::Dial {
        death: Some((IVec3::new(9, 64, -1), Dimension::Overworld)),
        ..dial(0.0, Dimension::Overworld)
    };
    // Its centre is 9.5 east and 0.5 north: a hair left of dead ahead,
    // a turn of 0.99.
    let recovery = one("recovery_compass");
    assert_eq!(flat(&baked, &recovery, hand, &Scene { dial: Some(died), ..Scene::default() }), Some(icon("coal")));
    assert_eq!(flat(&baked, &recovery, hand, &Scene::default()), Some(icon("apple")), "no death: the fallback");
}

#[test]
fn tint_sources_colour_their_layers() {
    let tinted = |sprite: &str, tints: Value| json!({"model": {"type": "minecraft:model", "model": format!("minecraft:item/{sprite}"), "tints": tints}});
    let pack = MemoryPack::default()
        .with(
            "minecraft/items/leather_helmet.json",
            tinted("stick", json!([{"type": "minecraft:dye", "default": 0xA0_6540}])),
        )
        .with(
            "minecraft/items/stick.json",
            tinted("stick", json!([{"type": "minecraft:constant", "value": [1.0, 0.5, 0.0]}])),
        )
        .with(
            "minecraft/items/apple.json",
            tinted("apple", json!([{"type": "minecraft:constant", "value": 0x12_3456}])),
        )
        .with(
            "minecraft/items/potion.json",
            tinted("stick", json!([{"type": "minecraft:potion", "default": 0x01_0203}])),
        )
        .with("minecraft/items/bone.json", tinted("bone", json!([{"type": "minecraft:potion", "default": 0x01_0203}])))
        .with("minecraft/items/firework_star.json", tinted("stick", json!([{"type": "minecraft:firework"}])))
        .with("minecraft/items/coal.json", tinted("coal", json!([{"type": "minecraft:team", "default": 0x0A_0B0C}])))
        .with("minecraft/items/fern.json", tinted("stick", json!([{"type": "minecraft:grass"}])))
        .with(
            "minecraft/items/diamond.json",
            tinted("diamond", json!([{"type": "minecraft:grass", "temperature": 0.5, "downfall": 1.0}])),
        )
        .with("minecraft/items/emerald.json", tinted("emerald", json!([])))
        .with("minecraft/items/feather.json", tinted("feather", json!([{"type": "example:unknown"}])));
    let baked = bake_all(&pack);
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    let scene = Scene::default();
    let of = |s: Stack| tint(&baked, &s, View::GUI, &scene);
    let helmet = one("leather_helmet");
    assert_eq!(of(helmet), Some([0xA0, 0x65, 0x40]));
    let red = crate::inventory::components::with_dyed_color(helmet, Some([200, 10, 20]));
    assert_eq!(of(red), Some([200, 10, 20]));
    assert_eq!(of(one("stick")), Some([255, 127, 0]));
    assert_eq!(of(one("apple")), Some([0x12, 0x34, 0x56]));
    // Every potion is Java's `potion` item.
    let swift = (0..crate::potion::Potion::COUNT as u8)
        .map(crate::potion::Potion)
        .find(|p| p.effects().next().is_some())
        .expect("a potion with an effect");
    assert_eq!(of(Stack::new(Item::potion(swift), 1)), Some(swift.colour()));
    assert_eq!(of(one("bone")), Some([1, 2, 3]), "no potion contents: the default");
    assert_eq!(of(one("firework_star")), Some([0x8A, 0x8A, 0x8A]));
    assert_eq!(of(one("coal")), Some([0x0A, 0x0B, 0x0C]));
    let team = Scene { team: Some(0x55_FF55), ..Scene::default() };
    assert_eq!(tint(&baked, &one("coal"), View::GUI, &team), Some([0x55, 0xFF, 0x55]));
    assert_eq!(tint(&baked, &one("coal"), THING, &team), Some([0x0A, 0x0B, 0x0C]));
    // `GrassColor.get(0.5, 1.0)`, the colour of every grass item.
    assert_eq!(of(one("fern")), Some([0x7C, 0xBD, 0x6B]));
    assert_eq!(of(one("diamond")), Some([0x7C, 0xBD, 0x6B]));
    assert_eq!(of(one("emerald")), None);
    assert_eq!(of(one("feather")), None);
}

#[test]
fn every_layer_of_a_generated_model_is_drawn() {
    let layered = |n: usize| {
        let sprites = ["apple", "stick", "bone", "coal", "feather", "diamond"];
        let textures: serde_json::Map<String, Value> =
            (0..n).map(|i| (format!("layer{i}"), json!(format!("minecraft:item/{}", sprites[i])))).collect();
        json!({"parent": "minecraft:item/generated", "textures": textures})
    };
    let pack = MemoryPack::default()
        .with(
            "minecraft/items/apple.json",
            json!({"model": {"type": "minecraft:model", "model": "example:item/two",
                "tints": [{"type": "minecraft:constant", "value": 0xFF_0000}, {"type": "minecraft:constant", "value": 0x00_00FF}]}}),
        )
        .with("example/models/item/two.json", layered(2))
        .with("minecraft/items/stick.json", json!({"model": {"type": "minecraft:model", "model": "example:item/six"}}))
        .with("example/models/item/six.json", layered(6))
        // A composite draws each of its models.
        .with(
            "minecraft/items/bone.json",
            json!({"model": {"type": "minecraft:composite", "models": [sprite("bone"), sprite("coal")]}}),
        );
    let baked = bake_all(&pack);
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    let scene = Scene::default();
    let Shown::Mesh(two) = baked.items.shown(&one("apple"), View::GUI, &scene) else { panic!("two layers are a mesh") };
    // The game's own sprites have no pack pixels to cut the edges from:
    // a front and a back each.
    assert_eq!(two.quads.len(), 4);
    let layers: Vec<u16> = two.quads.iter().map(|q| q.layer).collect();
    assert_eq!(layers, [icon("apple"), icon("apple"), icon("stick"), icon("stick")]);
    let tints: Vec<_> = two.quads.iter().map(|q| q.tint).collect();
    assert_eq!(tints, [Some([255, 0, 0, 255]), Some([255, 0, 0, 255]), Some([0, 0, 255, 255]), Some([0, 0, 255, 255])]);
    // The second layer lies over the first on both sides.
    let z = |i: usize| two.quads[i].corners[0].z;
    assert!(z(2) > z(0) && z(3) < z(1), "{} {} {} {}", z(0), z(1), z(2), z(3));
    assert_eq!(two.quads[0].normal, Vec3::Z);
    // `layer0` to `layer4`: a sixth isn't a layer.
    let Shown::Mesh(six) = baked.items.shown(&one("stick"), View::GUI, &scene) else { panic!() };
    assert_eq!(six.quads.len(), 10);
    assert!(six.quads.iter().all(|q| q.layer != icon("diamond")));
    let Shown::Mesh(both) = baked.items.shown(&one("bone"), View::GUI, &scene) else { panic!() };
    let layers: Vec<u16> = both.quads.iter().map(|q| q.layer).collect();
    assert_eq!(layers, [icon("bone"), icon("bone"), icon("coal"), icon("coal")]);
    // One layer is the game's flat item.
    assert_eq!(baked.items.kind(&one("coal"), View::GUI, &scene), Kind::Own);
}

#[test]
fn a_block_item_can_be_a_flat_sprite_and_an_item_a_block() {
    let pack = MemoryPack::default()
        .with(
            "minecraft/items/stone.json",
            json!({"model": {"type": "minecraft:model", "model": "example:item/flat_stone"}}),
        )
        .with(
            "example/models/item/flat_stone.json",
            json!({"parent": "minecraft:item/generated", "textures": {"layer0": "minecraft:block/stone"}}),
        )
        .with(
            "minecraft/items/stick.json",
            json!({"model": {"type": "minecraft:model", "model": "minecraft:block/stone"}}),
        );
    let baked = bake_all(&pack);
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    let scene = Scene::default();
    let stone = Stack::new(Item::from_block(Block::STONE), 1);
    let layer = Layers::game_layer("block/stone", false).unwrap();
    assert_eq!(flat(&baked, &stone, View::GUI, &scene), Some(layer));
    assert_eq!(baked.items.kind(&stone, THING, &scene), Kind::Flat);
    // Its transforms are `item/generated`'s, not a block's.
    let Shown::Flat { display, .. } = baked.items.shown(&stone, View::GUI, &scene) else { panic!() };
    assert_eq!(display.gui, crate::content::item_display::GENERATED.gui);
    assert_eq!(display.ground, crate::content::item_display::GENERATED.ground);
    // And a stick drawn as the stone cube, placed as blocks are.
    let Shown::Mesh(cube) = baked.items.shown(&one("stick"), View::GUI, &scene) else { panic!() };
    assert_eq!(cube.quads.len(), 6);
    assert_eq!(cube.display.gui.rotation, [30.0, 225.0, 0.0]);
    assert_eq!(cube.display.gui.scale, [0.625; 3]);
}

#[test]
fn display_transforms_keep_each_axis_and_each_hand() {
    let pack = MemoryPack::default()
        .with("minecraft/items/stick.json", json!({"model": {"type": "minecraft:model", "model": "example:item/rod"}}))
        .with(
            "example/models/item/rod.json",
            json!({"textures": {"t": "minecraft:block/oak_planks"}, "gui_light": "front",
                "elements": [{"from": [7, 0, 7], "to": [9, 16, 9], "faces": {"north": {"texture": "#t"}}}],
                "display": {
                    "gui": {"rotation": [10, 20, 30], "translation": [1, 2, 3], "scale": [1, 2, 3]},
                    "ground": {"scale": [0.5, 0.25, 0.125]},
                    "fixed": {"translation": [0, 0, 100], "scale": [9, 1, 1]},
                    "head": {"scale": [2, 2, 2]},
                    "on_shelf": {"rotation": [0, 90, 0]},
                    "thirdperson_righthand": {"rotation": [0, 0, 45], "scale": [1, 1, 0.5]},
                    "firstperson_righthand": {"translation": [4, 0, 0]},
                    "firstperson_lefthand": {"translation": [0, 5, 0], "scale": [1, 3, 1]}}}),
        );
    let baked = bake_all(&pack);
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    let scene = Scene::default();
    let display = |context| match baked.items.shown(&one("stick"), View::new(context, Holder::Living), &scene) {
        Shown::Mesh(m) => m.display,
        other => panic!("{other:?}"),
    };
    let d = display(DisplayContext::Gui);
    assert!(d.front_light);
    assert_eq!(
        (d.gui.rotation, d.gui.translation, d.gui.scale),
        ([10.0, 20.0, 30.0], [1.0, 2.0, 3.0], [1.0, 2.0, 3.0])
    );
    assert_eq!(d.ground.scale, [0.5, 0.25, 0.125]);
    // `ItemTransform.Deserializer`: a translation is clamped to 80, a scale to 4.
    assert_eq!((d.fixed.translation, d.fixed.scale), ([0.0, 0.0, 80.0], [4.0, 1.0, 1.0]));
    assert_eq!(d.on_shelf.rotation, [0.0, 90.0, 0.0]);
    assert_eq!((d.third_person.rotation, d.third_person.scale), ([0.0, 0.0, 45.0], [1.0, 1.0, 0.5]));
    assert_eq!(d.first_person.translation, [4.0, 0.0, 0.0]);
    // A left hand takes the file's own left transform, or its right one
    // (mirrored by the renderer) where the file gives none.
    let left = display(DisplayContext::FirstPersonLeftHand);
    assert_eq!((left.first_person.translation, left.first_person.scale), ([0.0, 5.0, 0.0], [1.0, 3.0, 1.0]));
    assert_eq!(left.third_person.rotation, [0.0, 0.0, 45.0]);
    assert_eq!(display(DisplayContext::ThirdPersonLeftHand).third_person.scale, [1.0, 1.0, 0.5]);
    // Worn on a head, the head's transform.
    assert_eq!(display(DisplayContext::Head).third_person.scale, [2.0; 3]);
    // The matrix scales each axis by its own factor.
    let m = d.gui.matrix();
    let lengths = [m.x_axis.truncate().length(), m.y_axis.truncate().length(), m.z_axis.truncate().length()];
    assert!((lengths[0] - 1.0).abs() < 1e-5 && (lengths[1] - 2.0).abs() < 1e-5 && (lengths[2] - 3.0).abs() < 1e-5);
}

#[test]
fn transformations_fallbacks_and_missing_models() {
    let pack = MemoryPack::default()
        // A model moved one block up by its `transformation`.
        .with(
            "minecraft/items/stick.json",
            json!({"model": {"type": "minecraft:model", "model": "minecraft:block/stone",
                "transformation": {"translation": [0, 1, 0]}}}),
        )
        // No case matches and there is no fallback: Java's missing model.
        .with(
            "minecraft/items/bone.json",
            json!({"model": {"type": "minecraft:select", "property": "minecraft:display_context",
                "cases": [{"when": "gui", "model": sprite("bone")}]}}),
        )
        // A model that doesn't exist is the missing model too.
        .with("minecraft/items/coal.json", json!({"model": {"type": "minecraft:model", "model": "example:item/nowhere"}}))
        // A model type the game draws itself keeps the game's drawing.
        .with(
            "minecraft/items/apple.json",
            json!({"model": {"type": "minecraft:condition", "property": "minecraft:damaged",
                "on_true": sprite("stick"), "on_false": {"type": "minecraft:special", "model": {"type": "minecraft:banner"}}}}),
        );
    let baked = bake_all(&pack);
    let scene = Scene::default();
    let Shown::Mesh(moved) = baked.items.shown(&one("stick"), View::GUI, &scene) else { panic!() };
    let (low, high) =
        moved.quads.iter().flat_map(|q| q.corners).fold((f32::MAX, f32::MIN), |(lo, hi), c| (lo.min(c.y), hi.max(c.y)));
    assert_eq!((low, high), (1.0, 2.0));
    assert_eq!(flat(&baked, &one("bone"), View::GUI, &scene), Some(icon("bone")));
    for stack in [one("bone"), one("coal")] {
        let Shown::Mesh(missing) = baked.items.shown(&stack, THING, &scene) else { panic!("the missing model") };
        assert_eq!(missing.quads.len(), 6);
        assert!(missing.quads.iter().all(|q| q.layer == MISSING));
    }
    assert_eq!(baked.items.kind(&one("apple"), View::GUI, &scene), Kind::Own);
}

#[test]
fn the_item_model_component_names_the_definition() {
    let pack = MemoryPack::default()
        .with("example/items/wand.json", json!({"model": sprite("blaze_rod")}))
        .with("minecraft/items/apple.json", json!({"model": sprite("golden_apple")}));
    let baked = bake_all(&pack);
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    let scene = Scene::default();
    let shows = |text: &str| flat(&baked, &given(text), View::GUI, &scene);
    assert_eq!(shows("stick[item_model=\"example:wand\"]"), Some(icon("blaze_rod")));
    assert_eq!(shows("stick[minecraft:item_model=\"minecraft:apple\"]"), Some(icon("golden_apple")));
    assert_eq!(shows("stick[item_model=\"apple\"]"), Some(icon("golden_apple")));
    // A definition no pack changes: the game's own drawing of the stack.
    assert_eq!(baked.items.kind(&given("stick[item_model=\"minecraft:diamond\"]"), View::GUI, &scene), Kind::Own);
    assert_eq!(baked.items.kind(&one("stick"), View::GUI, &scene), Kind::Own);

    // Both components are kept on the stack and saved with it.
    let stack = given(
        "stick[item_model=\"example:wand\",custom_model_data={floats:[1.5f],flags:[true,false],strings:[\"a\"],colors:[255]}]",
    );
    let extra = stack.extra.unwrap().get();
    assert_eq!(extra.item_model.as_deref(), Some("example:wand"));
    let data = extra.custom_model_data.as_ref().unwrap();
    assert_eq!(data.floats, [1.5f32.to_bits()]);
    assert_eq!(
        (data.flags.as_slice(), data.strings.as_slice(), data.colors.as_slice()),
        (&[true, false][..], &["a".to_string()][..], &[255][..])
    );
    let saved = stack.extra.unwrap().field();
    let loaded = crate::inventory::extra::StackExtra::from_field(saved).unwrap();
    assert_eq!(loaded, stack.extra);
    // A stack without them differs, so it doesn't stack with one that has.
    assert_ne!(one("stick"), stack);
    assert!(crate::agent::item_argument::parse("stick[item_model=\"Not An Id\"]").is_err());
}

#[test]
fn nothing_is_read_while_no_pack_changes_an_item() {
    let none = bake_all(&MemoryPack::default());
    assert!(none.items.is_empty());
    let scene = Scene::default();
    assert_eq!(none.items.kind(&one("apple"), View::GUI, &scene), Kind::Own);
    // The stone slab pack changes blocks and the items that draw them.
    let slab = bake_all(&super::tests::stone_slab_pack());
    assert!(!slab.items.is_empty());
    assert_eq!(slab.items.kind(&one("apple"), View::GUI, &scene), Kind::Own);
}
