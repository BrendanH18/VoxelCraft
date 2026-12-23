//! v1.14: what a resource pack's block textures do to the states blocks
//! gained: open barrels, blocks lying on their side, petals and leaf litter.
//! Each pack here is a folder read as the Resource Packs screen's are.
#![cfg(feature = "client")]

use std::path::PathBuf;

use voxelcraft::resource_pack::textures::{self, Image, Override, Target};
use voxelcraft::resource_pack::{Repository, Stack};
use voxelcraft::world::block::Block;

struct Pack(PathBuf);

impl Drop for Pack {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What a pack of these block textures (and `.mcmeta` files) replaces. Each
/// needs a `name` of its own: the tests run at once.
fn load(name: &str, files: &[(&str, Vec<u8>)]) -> Vec<Override> {
    let dir = std::env::temp_dir().join(format!("voxelcraft-turned-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let pack = Pack(dir);
    let blocks = pack.0.join("art/assets/minecraft/textures/block");
    std::fs::create_dir_all(&blocks).unwrap();
    let meta = r#"{"pack":{"min_format":[104,0],"max_format":[104,0],"description":"art"}}"#;
    std::fs::write(pack.0.join("art/pack.mcmeta"), meta).unwrap();
    for (file, bytes) in files {
        std::fs::write(blocks.join(file), bytes).unwrap();
    }
    let mut repo = Repository::new(Some(pack.0.clone()));
    repo.set_selected(&["vanilla".into(), "file/art".into()]);
    textures::load(&Stack::open(&repo))
}

fn state(text: &str) -> Block {
    voxelcraft::commands::blocks::BlockArg::parse(&mut voxelcraft::commands::reader::Reader::new(text, &[])).unwrap().0
}

/// The pack's picture on `face` of `b`, as the terrain draws it.
fn on(art: &[Override], b: Block, face: usize) -> Option<&Override> {
    let layer = b.info().tex[face];
    let mut found = art.iter().filter(|o| o.target == Target::Layer(layer));
    let first = found.next();
    assert!(found.next().is_none(), "layer {layer} is written twice");
    first
}

fn plain(c: [u8; 4], h: usize) -> Image {
    Image { w: 16, h, px: vec![c; 16 * h] }
}

/// A picture with no two rows or columns alike.
fn grain(seed: u8) -> Image {
    Image { w: 16, h: 16, px: (0..256).map(|i| [(i % 16) as u8 * 16, (i / 16) as u8 * 8, seed, 255]).collect() }
}

fn across(image: &Image) -> Image {
    Image { w: 16, h: 16, px: (0..256).map(|i| image.at(i / 16, i % 16)).collect() }
}

/// The face each way a block faces points out of.
const FACES: [(&str, usize); 6] = [("east", 0), ("west", 1), ("up", 2), ("down", 3), ("south", 4), ("north", 5)];

#[test]
fn an_open_barrel_shows_the_packs_open_top() {
    let png = |c| textures::encode_png(&plain(c, 16));
    let (shut, open) = ([200, 0, 0, 255], [0, 0, 200, 255]);
    let art = load("barrel", &[("barrel_top.png", png(shut)), ("barrel_top_open.png", png(open))]);
    for (facing, face) in FACES {
        for (is_open, colour) in [("false", shut), ("true", open)] {
            let b = state(&format!("barrel[facing={facing},open={is_open}]"));
            let top = on(&art, b, face).unwrap_or_else(|| panic!("{facing} {is_open}: the game's own"));
            assert_eq!(top.image.px[0], colour, "{facing}, open {is_open}");
        }
    }
    // Without an open top of its own, the game's stays, not the shut one.
    let art = load("barrel-shut", &[("barrel_top.png", png(shut))]);
    for (facing, face) in FACES {
        assert!(on(&art, state(&format!("barrel[facing={facing},open=true]")), face).is_none(), "{facing}");
    }
}

/// `cube_column_horizontal`: the grain runs along a block on its side.
#[test]
fn a_block_on_its_side_has_the_packs_grain_along_it() {
    let columns = [
        ("oak_log", "oak_log"),
        ("oak_wood", "oak_log"),
        ("cherry_log", "cherry_log"),
        ("stripped_oak_log", "stripped_oak_log"),
        ("stripped_mangrove_wood", "stripped_mangrove_log"),
        ("quartz_pillar", "quartz_pillar_side"),
        ("deepslate", "deepslate"),
        ("muddy_mangrove_roots", "muddy_mangrove_roots_side"),
    ];
    for (i, (id, texture)) in columns.into_iter().enumerate() {
        let image = grain(i as u8);
        let art = load(id, &[(&format!("{texture}.png"), textures::encode_png(&image))]);
        let picture = |axis: &str, face: usize| {
            let b = state(&format!("{id}[axis={axis}]"));
            &on(&art, b, face).unwrap_or_else(|| panic!("{id} along {axis}: the game's own")).image
        };
        for face in [0, 1, 4, 5] {
            assert_eq!(picture("y", face), &image, "{id} upright");
        }
        for face in 2..6 {
            assert_eq!(picture("x", face), &across(&image), "{id} along x, face {face}");
        }
        for face in 0..2 {
            assert_eq!(picture("z", face), &across(&image), "{id} along z, face {face}");
        }
        for face in 2..4 {
            assert_eq!(picture("z", face), &image, "{id} along z, face {face}");
        }
    }

    // A barrel's sides, and one that plays: each of its frames is turned.
    let (a, b) = (grain(1), grain(2));
    let strip = Image { w: 16, h: 32, px: [a.px.clone(), b.px.clone()].concat() };
    let art = load(
        "barrel-side",
        &[
            ("barrel_side.png", textures::encode_png(&strip)),
            ("barrel_side.png.mcmeta", br#"{"animation":{}}"#.to_vec()),
        ],
    );
    let frames = |o: &Override| o.animation.as_ref().expect("it plays").frames.clone();
    let up = state("barrel[facing=up]");
    assert_eq!(frames(on(&art, up, 0).unwrap()), [a.clone(), b.clone()]);
    for open in ["false", "true"] {
        let east = on(&art, state(&format!("barrel[facing=east,open={open}]")), 2).unwrap();
        assert_eq!(east.image, across(&a));
        assert_eq!(frames(east), [across(&a), across(&b)]);
    }
}

/// A state's properties and the texture its model has.
type Look = (&'static str, &'static str);

/// Of a block with several looks, each state has the texture its own model
/// names, not the first one's.
#[test]
fn each_state_has_the_picture_java_shows_it_with() {
    let looks: [(&str, usize, &[Look]); 9] = [
        ("oak_door", 0, &[("half=lower", "oak_door_bottom"), ("half=upper", "oak_door_top")]),
        ("furnace", 5, &[("facing=north", "furnace_front"), ("facing=north,lit=true", "furnace_front_on")]),
        ("redstone_lamp", 0, &[("lit=false", "redstone_lamp"), ("lit=true", "redstone_lamp_on")]),
        ("wheat", 0, &[("age=0", "wheat_stage0"), ("age=3", "wheat_stage3"), ("age=7", "wheat_stage7")]),
        ("sunflower", 0, &[("half=lower", "sunflower_bottom"), ("half=upper", "sunflower_top")]),
        ("rail", 2, &[("shape=north_south", "rail"), ("shape=south_east", "rail_corner")]),
        ("powered_rail", 2, &[("powered=false", "powered_rail"), ("powered=true", "powered_rail_on")]),
        ("respawn_anchor", 0, &[("charges=0", "respawn_anchor_side0"), ("charges=4", "respawn_anchor_side4")]),
        (
            "creaking_heart",
            0,
            &[
                ("creaking_heart_state=uprooted", "creaking_heart"),
                ("creaking_heart_state=awake", "creaking_heart_awake"),
            ],
        ),
    ];
    let colour = |i: usize| [40 * i as u8, 200, 90, 255];
    for (id, face, looks) in looks {
        let files: Vec<(String, Vec<u8>)> = (0..looks.len())
            .map(|i| (format!("{}.png", looks[i].1), textures::encode_png(&plain(colour(i), 16))))
            .collect();
        let files: Vec<(&str, Vec<u8>)> = files.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
        let art = load(&format!("look-{id}"), &files);
        for (i, (props, texture)) in looks.iter().enumerate() {
            let shown = on(&art, state(&format!("{id}[{props}]")), face).unwrap_or_else(|| panic!("{texture}"));
            assert_eq!(shown.image.px[0], colour(i), "{id}[{props}] has {texture}");
        }
    }
}

/// What has a turned side of its own beside the pillars, and what hangs.
#[test]
fn a_froglight_a_heart_and_a_bud_have_the_packs_picture_turned() {
    let image = grain(3);
    let first = |texture: &str, b: &str, face: usize| {
        let art = load(&format!("turned-{texture}"), &[(&format!("{texture}.png"), textures::encode_png(&image))]);
        on(&art, state(b), face).unwrap_or_else(|| panic!("{b}: the game's own")).image.clone()
    };
    for kind in ["ochre", "verdant", "pearlescent"] {
        let side = format!("{kind}_froglight_side");
        assert_eq!(first(&side, &format!("{kind}_froglight[axis=y]"), 0), image);
        assert_eq!(first(&side, &format!("{kind}_froglight[axis=x]"), 2), across(&image));
    }
    for (of, texture) in [("uprooted", "creaking_heart"), ("dormant", "creaking_heart_dormant")] {
        let heart = |axis: &str| format!("creaking_heart[axis={axis},creaking_heart_state={of}]");
        assert_eq!(first(texture, &heart("y"), 0), image);
        assert_eq!(first(texture, &heart("x"), 2), across(&image));
    }
    let hanging = Image { w: 16, h: 16, px: (0..256).map(|i| image.at(i % 16, 15 - i / 16)).collect() };
    for bud in ["small_amethyst_bud", "medium_amethyst_bud", "large_amethyst_bud", "amethyst_cluster"] {
        assert_eq!(first(bud, &format!("{bud}[facing=up]"), 0), image);
        assert_eq!(first(bud, &format!("{bud}[facing=down]"), 0), hanging);
    }
}

/// The blooms are the pack's as the stems are.
#[test]
fn a_flower_bed_is_all_the_packs() {
    use voxelcraft::world::biome_plants::t as plants;
    use voxelcraft::world::{overworld_blocks::t as ob, turned_blocks::t};
    let names = ["pink_petals", "pink_petals_stem", "wildflowers", "wildflowers_stem", "leaf_litter"];
    let art = names.map(|n| (format!("{n}.png"), textures::encode_png(&plain([90, 160, 70, 255], 16))));
    let art: Vec<(&str, Vec<u8>)> = art.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
    let art = load("beds", &art);
    // The layers `mesh::java_uv` draws the beds with.
    for (what, layer) in [
        ("pink petals", ob::PINK_PETALS),
        ("their stem", t::PINK_PETALS_STEM),
        ("wildflowers", plants::WILDFLOWERS + 3),
        ("their stem", t::WILDFLOWERS_STEM),
        ("leaf litter", plants::LEAF_LITTER + 3),
    ] {
        assert!(art.iter().any(|o| o.target == Target::Layer(layer)), "{what}");
    }
}
