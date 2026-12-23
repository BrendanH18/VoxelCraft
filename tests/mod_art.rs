//! v1.13 Track 8: a mod's `assets/` as a resource pack: its pictures on the
//! layers its blocks, items and eggs draw with, its models, its mobs'
//! pictures, names and sounds, and files made to do harm. The mod is
//! `tests/fixtures/mods/gallery`; the harmful ones are written here and lie
//! over it, so what they break must fall back to it or to the missing
//! texture. A process registers its mods once, before it reads a block, so
//! every test starts with [`gallery`].
#![cfg(feature = "client")]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use voxelcraft::entity::model::skins;
use voxelcraft::inventory;
use voxelcraft::item::Item;
use voxelcraft::mods::{Installed, Mod, content, launch, limits, mobs};
use voxelcraft::resource_pack::models::{self, Baked};
use voxelcraft::resource_pack::textures::{Image, Override, Target, decode_png, encode_png};
use voxelcraft::resource_pack::{Repository, Stack, VANILLA, lang, mods, sounds, zip};
use voxelcraft::world::block::{Block, tex};

/// What the log was told, for the tests that ask which file it names. The
/// tests share it and the tables the packs fill, so they take turns.
struct Told(Mutex<Vec<String>>);

static TOLD: Told = Told(Mutex::new(Vec::new()));

impl log::Log for Told {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            self.0.lock().unwrap().push(record.args().to_string());
        }
    }

    fn flush(&self) {}
}

impl Told {
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    TOLD.take();
    turn
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mods/gallery")
}

/// The installed gallery, its content registered and its mobs' pictures
/// supplied, as the game's launch does.
fn gallery() -> &'static [Arc<Mod>] {
    static MODS: OnceLock<Installed> = OnceLock::new();
    MODS.get_or_init(|| {
        log::set_logger(&TOLD).unwrap();
        log::set_max_level(log::LevelFilter::Warn);
        let mut installed = Installed::load(fixture().parent().unwrap());
        launch::register(&mut installed).expect("nothing read the tables before");
        assert_eq!(installed.mods().len(), 1, "{:?}", installed.refused());
        mods::load_mobs(installed.mods());
        mobs::textures::layout(16384);
        installed
    })
    .mods()
}

fn stack(mods: &[Arc<Mod>]) -> Stack {
    let mut repo = Repository::new(None);
    repo.mods = mods.to_vec();
    Stack::open(&repo)
}

/// A folder of the temporary directory, gone when dropped.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("vc-mod-art-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }

    fn write(&self, path: &str, bytes: &[u8]) {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A mod with these assets that registers nothing, over the gallery.
fn over_gallery(folder: &Folder, files: &[(&str, &[u8])]) -> Vec<Arc<Mod>> {
    folder.write("wrecker/mod.json", br#"{"id": "wrecker", "name": "Wrecker", "version": "1.0.0", "api": 1}"#);
    for (path, bytes) in files {
        folder.write(&format!("wrecker/{path}"), bytes);
    }
    let wrecker = Installed::load(&folder.0);
    assert_eq!(wrecker.mods().len(), 1, "{:?}", wrecker.refused());
    gallery().iter().chain(wrecker.mods()).cloned().collect()
}

/// The game's own art, which only the renderer can draw: here a colour that
/// says which layer was asked for, or the egg's own two.
fn own(layer: u16) -> Image {
    let [hi, lo] = layer.to_be_bytes();
    Image { w: 16, h: 16, px: vec![[hi, lo, 77, 255]; 256] }
}

fn own_egg([base, spots]: [[u8; 3]; 2]) -> Image {
    let half = |[r, g, b]: [u8; 3]| [[r, g, b, 255]; 128];
    Image { w: 16, h: 16, px: [half(base), half(spots)].concat() }
}

const OWN: mods::Own<'static> = mods::Own { layer: &own, egg: &own_egg };

/// What lies on each mod texture's layer, by the texture's id.
fn pictures(stack: &Stack) -> HashMap<&'static str, Override> {
    let mut by_target: Vec<_> = mods::load(stack, &OWN);
    let out = content::textures()
        .filter_map(|(layer, id)| {
            let at = by_target.iter().position(|o| o.target == Target::Layer(layer))?;
            Some((id, by_target.swap_remove(at)))
        })
        .collect();
    assert!(by_target.iter().all(|o| matches!(o.target, Target::Entity(_))), "a layer that is no mod's");
    out
}

fn picture(id: &str) -> Image {
    let path = fixture().join("assets/gallery/textures").join(format!("{id}.png"));
    decode_png(&std::fs::read(path).unwrap()).unwrap()
}

fn flat(side: usize, colour: [u8; 4]) -> Image {
    Image { w: side, h: side, px: vec![colour; side * side] }
}

fn item(id: &str) -> Item {
    Item::from_name(id).unwrap_or_else(|| panic!("no item {id}"))
}

#[test]
fn every_layer_shows_the_picture_its_definition_names() {
    let mods = gallery();
    let _turn = turn();
    let stack = stack(mods);
    let shown = pictures(&stack);
    let own_files = ["block/signpost_north", "block/kiln_front", "block/moonbell", "item/tide_shard", "item/glow_tart"];
    for file in own_files {
        let o = &shown[format!("gallery:{file}").as_str()];
        assert_eq!((o.pack.as_str(), &o.image, &o.animation), ("mod/gallery", &picture(file), &None), "{file}");
    }
    // Larger art keeps its texels, as a resource pack's does.
    assert_eq!(shown["gallery:block/gauge"].image, picture("block/gauge"));
    assert_eq!(shown["gallery:block/gauge"].image.w, 32);
    // An animated one has the frames of its strip.
    let vent = &shown["gallery:block/ember_vent"];
    let strip = picture("block/ember_vent");
    let animation = vent.animation.as_ref().expect("its .mcmeta says so");
    assert_eq!(animation.frames, [0, 1, 2, 3].map(|i| strip.crop(0, i * 16, 16, 16)));
    assert_eq!(vent.image, animation.frames[0]);
    // The game's texture, from the game.
    let andesite = &shown["minecraft:block/polished_andesite"].image;
    let layer = u16::from_be_bytes([andesite.px[0][0], andesite.px[0][1]]);
    assert_eq!(layer, tex::POLISHED_ANDESITE);
    // No picture of the egg: one in the colours of the mob's file.
    assert_eq!(shown["gallery:item/tide_pig_spawn_egg"].image, own_egg([[0x38, 0x86, 0x8e], [0xce, 0xf0, 0xe8]]));
    // A file that isn't there: the placeholder stays, and one line says so.
    assert!(!shown.contains_key("gallery:block/nothing_here"));
    assert_eq!(shown.len(), content::textures().count() - 1);
    assert_eq!(
        TOLD.take(),
        ["mods: there is no assets/gallery/textures/block/nothing_here.png, so gallery:block/nothing_here shows the \
          missing texture"]
    );
}

#[test]
fn a_mob_has_its_own_picture_and_its_babys() {
    gallery();
    let _turn = turn();
    for (baby, file) in [(false, "entity/tide_pig"), (true, "entity/tide_pig_baby")] {
        let (_, sheet) = mobs::textures::sheet(0, baby).expect("supplied and placed");
        let i = picture(file);
        assert_eq!((sheet.size(), sheet.pixels()), ([i.w, i.h], &i.px.concat()[..]), "{file}");
    }
}

#[test]
fn a_resource_pack_replaces_a_mods_pictures() {
    let mods = gallery();
    let _turn = turn();
    let f = Folder::new("replaces");
    let red = flat(16, [200, 10, 10, 255]);
    let big = flat(128, [10, 10, 200, 255]);
    let pack = "Red/assets/gallery/textures";
    f.write("Red/pack.mcmeta", br#"{"pack":{"min_format":[104,0],"max_format":[104,0],"description":"Red"}}"#);
    for file in ["block/ember_vent", "block/nothing_here", "item/tide_pig_spawn_egg"] {
        f.write(&format!("{pack}/{file}.png"), &encode_png(&red));
    }
    f.write(&format!("{pack}/entity/tide_pig.png"), &encode_png(&big));
    f.write("Red/assets/minecraft/textures/block/polished_andesite.png", &encode_png(&red));
    let mut repo = Repository::new(Some(f.0.clone()));
    repo.mods = mods.to_vec();
    repo.set_selected(&[VANILLA.into(), "file/Red".into()]);
    let stack = Stack::open(&repo);
    let shown = pictures(&stack);
    for id in [
        "gallery:block/ember_vent",
        "gallery:block/nothing_here",
        "gallery:item/tide_pig_spawn_egg",
        "minecraft:block/polished_andesite",
    ] {
        // The still picture isn't animated by the mod's own .mcmeta.
        assert_eq!((shown[id].pack.as_str(), &shown[id].image), ("file/Red", &red), "{id}");
        assert_eq!(shown[id].animation, None, "{id}");
    }
    assert_eq!(shown["gallery:block/moonbell"].pack, "mod/gallery");
    // The mob's too, at the size its place in the atlas has.
    let all = mods::load(&stack, &OWN);
    let mobs: Vec<_> = all.iter().filter(|o| matches!(o.target, Target::Entity(_))).collect();
    assert_eq!(mobs.len(), 1, "the baby keeps its own");
    assert_eq!(mobs[0].target, Target::Entity(skins::COUNT as u16));
    assert_eq!(mobs[0].image, flat(64, [10, 10, 200, 255]));
    assert_eq!(mods::mob_sheet(skins::COUNT as u16).map(|(_, s)| s.size()), Some([64, 64]));
    assert_eq!(TOLD.take(), Vec::<String>::new());

    // Under the game's own pack it is under the mods too.
    repo.set_selected(&["file/Red".into(), VANILLA.into()]);
    let shown = pictures(&Stack::open(&repo));
    assert_eq!(shown["gallery:block/ember_vent"].pack, "mod/gallery");
    assert!(
        !shown.contains_key("gallery:block/nothing_here") || shown["gallery:block/nothing_here"].pack == "file/Red"
    );
}

/// How many faces each state of the gauge has, and where its glass looks.
fn gauge(baked: &Baked, state: Block) -> (usize, [i16; 2]) {
    let mut all = Vec::new();
    baked.blocks.model(state).expect("taken over").pick([0, 0, 0], |faces, _| all.extend(faces));
    let faces: Vec<_> = all.iter().map(|&i| baked.blocks.faces[i]).collect();
    // The dial's side is 4 pixels in, the other three 2.
    let middle = |axis: usize| {
        let (lo, hi) =
            faces[..6].iter().flat_map(|f| f.pos).fold((i16::MAX, 0), |(lo, hi), p| (lo.min(p[axis]), hi.max(p[axis])));
        (lo + hi) / 2 - 2048
    };
    (faces.len(), [middle(0), middle(2)])
}

#[test]
fn a_mods_models_shape_its_block_and_its_item() {
    let mods = gallery();
    let _turn = turn();
    let baked = models::load(&stack(mods));
    assert_eq!(baked.blocks.ids, ["gallery:gauge"], "the others look as their definitions say");
    assert_eq!(baked.warnings, Vec::<String>::new());
    let state = |facing: &str| {
        let b = content::find_state("gallery:gauge").unwrap();
        content::with_property(b, "facing", facing).unwrap()
    };
    // The body is a pixel nearer its back: south of the middle, turned.
    let px = 4096 / 16;
    for (facing, middle) in [("north", [0, px]), ("east", [-px, 0]), ("south", [0, -px]), ("west", [px, 0])] {
        assert_eq!(gauge(&baked, state(facing)), (11, middle), "{facing}");
    }
    // The model's pictures are on the layers the definitions gave them.
    let layer = |id: &str| content::textures().find(|t| t.1 == id).unwrap().0;
    assert!(baked.blocks.faces.iter().any(|f| f.layer == layer("gallery:block/gauge")));
    assert!(baked.blocks.faces.iter().any(|f| f.layer == layer("gallery:block/ember_vent")), "lit");
    assert!(baked.textures.is_empty(), "nothing needed another layer");
    // Its item is the block's model; the rest draw by their definitions.
    assert!(baked.items.by_item.contains_key(&item("gallery:gauge").0));
    for id in ["gallery:signpost", "gallery:kiln", "gallery:tide_shard", "stone"] {
        assert!(!baked.items.by_item.contains_key(&item(id).0), "{id}");
    }

    // Without mods, or with only pictures from one, nothing is baked.
    assert!(models::load(&stack(&[])).is_empty());
    let f = Folder::new("pictures");
    let all = over_gallery(&f, &[("assets/wrecker/textures/block/x.png", b"x")]);
    assert!(!stack(&all[1..]).has_models());
    assert!(stack(&all).has_models());
}

/// Falling, and moved by a piston, a block is drawn as an item's is.
#[test]
fn a_falling_block_keeps_its_front() {
    gallery();
    let _turn = turn();
    let kiln = content::find_state("gallery:kiln").unwrap();
    assert_eq!(content::property(kiln, "facing"), Some("north"));
    let east = content::with_property(kiln, "facing", "east").unwrap();
    let front = content::textures().find(|t| t.1 == "gallery:block/kiln_front").unwrap().0;
    assert_eq!((east.item_facing(), east.item_facing().info().tex[0]), (east, front));
    assert_eq!(item("gallery:kiln").block().unwrap().item_facing().info().tex[5], front);
}

/// v1.14: a mod's cube has no boxes of its own, and drew nothing while it
/// fell, was pushed or stood in a minecart.
#[test]
fn a_mods_cube_is_whole_on_the_move() {
    use voxelcraft::world::shape::{Box16, placed_boxes};
    gallery();
    let _turn = turn();
    let boxes = |id: &str| placed_boxes(content::find_state(id).unwrap()).as_slice().to_vec();
    for id in ["gallery:kiln", "gallery:tideglass", "gallery:signpost"] {
        assert_eq!(boxes(id), [Box16::FULL], "{id}");
    }
    assert_eq!(boxes("gallery:gauge"), [Box16 { min: [2, 0, 2], max: [14, 14, 14] }]);
}

#[test]
fn an_item_model_of_a_mods_is_its_items() {
    let _turn = {
        gallery();
        turn()
    };
    let f = Folder::new("items");
    let blue = encode_png(&flat(16, [1, 2, 250, 255]));
    let all = over_gallery(
        &f,
        &[
            // By its name alone, by a definition, and for a block's item.
            (
                "assets/gallery/models/item/tide_shard.json",
                br#"{"parent": "item/generated", "textures": {"layer0": "wrecker:item/blue"}}"#,
            ),
            (
                "assets/gallery/items/glow_tart.json",
                br#"{"model": {"type": "minecraft:model", "model": "wrecker:item/tart"}}"#,
            ),
            ("assets/wrecker/models/item/tart.json", br#"{"parent": "gallery:item/tide_shard"}"#),
            ("assets/gallery/models/item/gauge.json", br#"{"parent": "gallery:item/tide_shard"}"#),
            ("assets/wrecker/textures/item/blue.png", &blue),
        ],
    );
    let baked = models::load(&stack(&all));
    let shown = |id: &str| {
        let stack = inventory::Stack::new(item(id), 1);
        baked.items.shown(&stack, models::View::GUI, &Default::default())
    };
    // One layer for the one picture, among those no mod's content has.
    let [blue_layer] = &baked.textures[..] else { panic!("{:?}", baked.textures.len()) };
    let Target::Layer(layer) = blue_layer.target else { panic!() };
    assert!(content::spare_layers().contains(&layer), "{layer}");
    for id in ["gallery:tide_shard", "gallery:glow_tart", "gallery:gauge"] {
        assert!(matches!(shown(id), models::Shown::Flat { layer: l, .. } if l == layer), "{id}: {:?}", shown(id));
    }
    assert!(matches!(shown("gallery:tide_pick"), models::Shown::Own));
    assert_eq!((baked.warnings, TOLD.take()), (vec![], vec![]));
}

#[test]
fn names_are_the_language_files_before_the_definitions() {
    let mods = gallery();
    let _turn = turn();
    let stack = stack(mods);
    let languages = lang::languages(&stack);
    assert!(languages.contains_key("de_de"), "{:?}", languages.keys());
    let title = |s: inventory::Stack| lang::stack_title(&s, s.display_name().to_string());
    let of = |id: &str| title(inventory::Stack::new(item(id), 1));
    let pig = |()| {
        let mut e = voxelcraft::entity::Entities::new(1);
        e.spawn_custom(mobs::find("gallery:tide_pig").unwrap(), glam::DVec3::ZERO);
        e.mobs[0].type_name()
    };
    lang::set(lang::load_selected(&stack, &languages, "de_de").table);
    // German where it is given, else the mod's English, else the definition.
    assert_eq!(of("gallery:kiln"), "Glasurofen");
    assert_eq!(of("gallery:tide_shard"), "Gezeitensplitter");
    assert_eq!(of("gallery:slate_tile"), "Slate Floor Tile");
    assert_eq!(of("gallery:moonbell"), "Moonbell");
    assert_eq!(pig(()), "Gezeitenschwein");
    lang::set(lang::load_selected(&stack, &languages, "en_us").table);
    assert_eq!((of("gallery:kiln"), of("gallery:slate_tile")), ("Glazing Kiln".into(), "Slate Floor Tile".into()));
    lang::set(HashMap::new());
    assert_eq!((of("gallery:slate_tile"), pig(())), ("Slate Tile".into(), "Tide Pig".into()));
}

#[test]
fn a_mods_sound_is_an_event_with_its_file() {
    let mods = gallery();
    let _turn = turn();
    let stack = stack(mods);
    let registry = sounds::load(&stack);
    let Some(sounds::Pick::File(sound)) = registry.pick("gallery:chime", |_| 0) else { panic!("no chime") };
    assert_eq!(sound.volume, 0.8);
    let samples = sounds::decode_ogg(&sounds::file_bytes(&stack, &sound).unwrap(), 48_000, 60.0).unwrap();
    assert!(samples.iter().any(|s| s.abs() > 0.01));
    assert!(sounds::load(&Stack::vanilla()).pick("gallery:chime", |_| 0).is_none());
}

/// Safe Mode, and `--no-mods` in a run that still registered some.
#[test]
fn without_the_mods_assets_only_the_games_art_is_left() {
    gallery();
    let _turn = turn();
    let bare = stack(&[]);
    assert!(!bare.has_packs() && !bare.has_mods() && !bare.has_models());
    let shown = pictures(&bare);
    let mut ids: Vec<_> = shown.keys().copied().collect();
    ids.sort_unstable();
    assert_eq!(ids, ["gallery:item/tide_pig_spawn_egg", "minecraft:block/polished_andesite"]);
    assert_eq!(TOLD.take(), Vec::<String>::new(), "nothing is missing that was looked for");
}

/// A PNG's signature and header, saying it is `w` by `h`.
fn header(w: u32, h: u32) -> Vec<u8> {
    let mut png = encode_png(&flat(1, [0; 4]));
    png[16..20].copy_from_slice(&w.to_be_bytes());
    png[20..24].copy_from_slice(&h.to_be_bytes());
    png
}

#[test]
fn harmful_pictures_are_refused_by_name() {
    let _turn = {
        gallery();
        turn()
    };
    let f = Folder::new("pictures-harm");
    // A true picture past the limit: nearly nothing on disk.
    let wide = Image { w: 4096, h: 1025, px: vec![[9; 4]; 4096 * 1025] };
    // A strip of one-pixel frames that would be ten thousand layers.
    let dust = encode_png(&Image { w: 1, h: 10_000, px: (0..10_000u32).map(|i| i.to_be_bytes()).collect() });
    let good = encode_png(&flat(16, [1, 200, 1, 255]));
    let at = |name: &str| format!("assets/gallery/textures/{name}");
    let files: Vec<(String, Vec<u8>)> = vec![
        (at("block/signpost_north.png"), encode_png(&wide)),
        (at("block/signpost_south.png"), header(u32::MAX, u32::MAX)),
        (at("block/signpost_east.png"), header(0, 0)),
        (at("block/signpost_west.png"), good[..good.len() / 2].to_vec()),
        (at("block/signpost_up.png"), b"not a picture".to_vec()),
        (at("block/signpost_down.png"), Vec::new()),
        (at("block/moonbell.png"), dust),
        (at("block/moonbell.png.mcmeta"), br#"{"animation": {}}"#.to_vec()),
        (at("block/kiln_side.png"), good.clone()),
        (at("block/kiln_side.png.mcmeta"), vec![b'['; 100_000]),
        (at("block/kiln_top.png"), good.clone()),
        (at("block/kiln_top.png.mcmeta"), br#"{"animation": {"frames": [4000000000, -1], "width": 0}}"#.to_vec()),
        (at("item/tide_shard.png"), good),
        (at("item/tide_shard.png.mcmeta"), b"\xff\xfe{".to_vec()),
    ];
    let files: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (p.as_str(), &b[..])).collect();
    let all = over_gallery(&f, &files);
    let start = Instant::now();
    let shown = pictures(&stack(&all));
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
    // Whatever is on a layer is a tile, and few frames.
    for (id, o) in &shown {
        assert!(o.image.w == o.image.h && o.image.w <= 32, "{id}");
        assert!(o.animation.as_ref().is_none_or(|a| a.frames.len() <= 4), "{id}");
    }
    let told = TOLD.take();
    for file in [
        "block/signpost_north",
        "block/signpost_south",
        "block/signpost_east",
        "block/signpost_west",
        "block/signpost_up",
        "block/signpost_down",
        "block/moonbell",
        "block/kiln_side",
        "block/kiln_top",
        "item/tide_shard",
    ] {
        let lines = told.iter().filter(|l| l.contains(&format!("textures/{file}.png"))).count();
        assert_eq!(lines, 1, "{file}: {told:#?}");
        assert!(shown.get(format!("gallery:{file}").as_str()).is_none_or(|o| o.pack == "mod/gallery"), "{file}");
    }
}

#[test]
fn harmful_models_end_and_stay_small() {
    let _turn = {
        gallery();
        turn()
    };
    let f = Folder::new("models-harm");
    let model = |parent: &str| format!(r#"{{"parent": "{parent}"}}"#).into_bytes();
    let variant = |id: &str| format!(r#"{{"variants": {{"": {{"model": "{id}"}}}}}}"#).into_bytes();
    let mut files: Vec<(String, Vec<u8>)> = vec![
        // Its own parent, two that are each other's, and a long chain.
        ("assets/gallery/blockstates/signpost.json".into(), variant("wrecker:self")),
        ("assets/wrecker/models/self.json".into(), model("wrecker:self")),
        ("assets/gallery/models/item/tide_shard.json".into(), model("wrecker:ping")),
        ("assets/wrecker/models/ping.json".into(), model("wrecker:pong")),
        ("assets/wrecker/models/pong.json".into(), model("wrecker:ping")),
        ("assets/gallery/blockstates/kiln.json".into(), variant("wrecker:chain/0")),
        // Names of textures that go round.
        (
            "assets/gallery/models/item/glow_tart.json".into(),
            br##"{"parent": "item/generated", "textures": {"layer0": "#a", "a": "#b", "b": "#a"}}"##.to_vec(),
        ),
        // JSON nested past any parser's depth, and one that is over the limit.
        ("assets/gallery/blockstates/moonbell.json".into(), vec![b'['; 1 << 20]),
        ("assets/gallery/blockstates/tideglass.json".into(), vec![b' '; limits::PACK_TEXT_BYTES + 1]),
        // Of the wrong kinds throughout.
        (
            "assets/gallery/blockstates/ember_vent.json".into(),
            br#"{"variants": [], "multipart": {"when": 3, "apply": []}}"#.to_vec(),
        ),
        ("assets/gallery/items/tide_pick.json".into(), br#"{"model": {"type": "minecraft:select"}}"#.to_vec()),
        ("assets/gallery/blockstates/slate_tile.json".into(), variant("wrecker:crowd")),
    ];
    for i in 0..5_000 {
        files.push((format!("assets/wrecker/models/chain/{i}.json"), model(&format!("wrecker:chain/{}", i + 1))));
    }
    // More faces than the table holds, out of every range a face has.
    let element = r##"{"from": [-1e30, 0, 0], "to": [1e30, 16, 16], "rotation": {"origin": [1e30, 0, 0], "axis": "y",
        "angle": 1e30}, "faces": {"north": {"uv": [-1e9, 1e30, 0, 0], "texture": "#t", "rotation": 91}}}"##;
    let crowd = vec![element; 9_000].join(",");
    let crowd = format!(r#"{{"textures": {{"t": "gallery:block/gauge"}}, "elements": [{crowd}]}}"#);
    files.push(("assets/wrecker/models/crowd.json".into(), crowd.into_bytes()));
    let files: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (p.as_str(), &b[..])).collect();
    let all = over_gallery(&f, &files);
    let start = Instant::now();
    let baked = models::load(&stack(&all));
    assert!(start.elapsed() < Duration::from_secs(30), "{:?}", start.elapsed());
    // The gauge below them all is still drawn by its model.
    assert_eq!(gauge(&baked, content::find_state("gallery:gauge").unwrap()).0, 11);
    let told: Vec<String> = TOLD.take().into_iter().chain(baked.warnings.iter().cloned()).collect();
    for (file, count) in [("blockstates/tideglass.json", 1), ("blockstates/moonbell.json", 1), ("wrecker:self", 1)] {
        assert!(told.iter().filter(|l| l.contains(file)).count() >= count, "{file}: {told:#?}");
    }
    assert!(told.len() < 200, "{}", told.len());
}

/// The bounds count for the mods together, however many files they have.
#[test]
fn many_pictures_stop_at_the_mods_budget() {
    let _turn = {
        gallery();
        turn()
    };
    let f = Folder::new("budget");
    let big = encode_png(&flat(2048, [3; 4]));
    let models = 20;
    let mut files = Vec::new();
    for i in 0..models {
        files.push((format!("assets/wrecker/textures/block/{i}.png"), big.clone()));
    }
    let files: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (p.as_str(), &b[..])).collect();
    let stack = stack(&over_gallery(&f, &files));
    let read = |i: usize| stack.get_bytes("wrecker", &format!("textures/block/{i}.png")).is_some();
    let got = (0..models).filter(|&i| read(i)).count() as u64;
    assert_eq!(got, limits::ASSET_PIXELS / limits::PICTURE_PIXELS);
    let told = TOLD.take();
    assert_eq!(told.len() as u64, models as u64 - got, "{told:#?}");
    assert!(told[0].starts_with("mod wrecker: \"assets/wrecker/textures/block/"), "{}", told[0]);
}

/// A zip of a mod is read as its folder is.
#[test]
fn a_zipped_mod_shows_the_same() {
    let mods = gallery();
    let _turn = turn();
    let f = Folder::new("zip");
    let mut files = Vec::new();
    let mut pending = vec![fixture()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let name = path.strip_prefix(fixture()).unwrap().to_str().unwrap().replace('\\', "/");
                files.push((name, std::fs::read(&path).unwrap()));
            }
        }
    }
    let list: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (n.as_str(), &b[..])).collect();
    std::fs::write(f.0.join("gallery.zip"), zip::write(&list, true)).unwrap();
    let zipped = Installed::load(Path::new(&f.0));
    assert_eq!(zipped.mods().len(), 1, "{:?}", zipped.refused());
    let (a, b) = (stack(mods), stack(zipped.mods()));
    assert_eq!(pictures(&a), pictures(&b));
    assert_eq!(models::load(&a).blocks, models::load(&b).blocks);
}
