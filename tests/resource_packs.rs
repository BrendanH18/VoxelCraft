//! v1.6 Track 4 (DEF-05): resource packs as Java 26.3 reads them, with
//! packs built here in a temporary data folder: discovery of folders and
//! zips, `pack.mcmeta` checks, the selection's order and its options, and
//! texture, sound, language and splash overrides resolving to the top-most
//! pack (or to the built-in pack when it is moved above).

use std::path::PathBuf;

use voxelcraft::resource_pack::meta::{self, Compatibility, PackFormat};
use voxelcraft::resource_pack::repository::{self, read_list, write_list};
use voxelcraft::resource_pack::stack::Found;
use voxelcraft::resource_pack::{PackOptions, Repository, SelectionModel, Stack, VANILLA, lang, sounds, splash};

/// A fresh `resourcepacks` folder.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("voxelcraft-packs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }

    /// A folder pack holding `files`.
    fn folder(&self, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let root = self.0.join(name);
        for (path, bytes) in files {
            let p = root.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, bytes).unwrap();
        }
        root
    }

    /// A zip pack holding `files`.
    fn zip(&self, name: &str, files: &[(&str, &[u8])], deflate: bool) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, voxelcraft::resource_pack::zip::write(files, deflate)).unwrap();
        path
    }

    fn repo(&self) -> Repository {
        Repository::new(Some(self.0.clone()))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn mcmeta(format: &str, description: &str) -> Vec<u8> {
    format!(r#"{{"pack":{{{format},"description":"{description}"}}}}"#).into_bytes()
}

fn current() -> Vec<u8> {
    mcmeta(r#""min_format":[104,0],"max_format":[104,0]"#, "A test pack")
}

fn ids(repo: &Repository) -> Vec<&str> {
    repo.available.keys().map(String::as_str).collect()
}

#[test]
fn packs_are_found_as_java_finds_them() {
    let f = Folder::new("discovery");
    let meta = current();
    f.folder("Folder Pack", &[("pack.mcmeta", &meta)]);
    f.zip("zipped.zip", &[("pack.mcmeta", &meta), ("assets/minecraft/texts/splashes.txt", b"Hi")], true);
    f.zip("stored.zip", &[("pack.mcmeta", &meta)], false);
    // Not packs: a folder without pack.mcmeta, a file that isn't a zip, a
    // zip without pack.mcmeta and one whose pack.mcmeta has no description.
    f.folder("not a pack", &[("readme.txt", b"hello")]);
    std::fs::write(f.0.join("notes.txt"), b"x").unwrap();
    f.zip("empty.zip", &[("readme.txt", b"x")], true);
    f.zip("broken.zip", &[("pack.mcmeta", br#"{"pack":{"pack_format":104}}"#)], true);
    // Old and new formats are listed, marked incompatible.
    f.folder("old", &[("pack.mcmeta", &mcmeta(r#""pack_format":15"#, "Old"))]);
    f.folder("new", &[("pack.mcmeta", &mcmeta(r#""min_format":120,"max_format":121"#, "New"))]);

    let repo = f.repo();
    assert_eq!(
        ids(&repo),
        ["file/Folder Pack", "file/new", "file/old", "file/stored.zip", "file/zipped.zip", VANILLA],
        "Java's TreeMap order of ids"
    );
    let pack = repo.pack("file/zipped.zip").unwrap();
    assert_eq!((pack.title.as_str(), pack.description.as_str()), ("zipped.zip", "A test pack"));
    assert_eq!(pack.compatibility, Compatibility::Compatible);
    assert_eq!(repo.pack("file/old").unwrap().compatibility, Compatibility::TooOld);
    assert_eq!(repo.pack("file/new").unwrap().compatibility, Compatibility::TooNew);
    let vanilla = repo.pack(VANILLA).unwrap();
    assert_eq!(vanilla.title, "Default");
    assert!(vanilla.required && !vanilla.fixed);
    assert_eq!(repo.selected, [VANILLA], "only the built-in pack is selected at first");
}

#[test]
fn rich_descriptions_survive_discovery_selection_and_reopening() {
    let f = Folder::new("components");
    let folder = br#"{"pack":{"min_format":104,"max_format":104,"description":[
        {"text":"For ","extra":[{"selector":"@a","separator":", "}]},
        {"score":{"name":"*","objective":"points"},"extra":["!"]}
    ]}}"#;
    let zip = br#"{"pack":{"min_format":104,"max_format":104,"description":{
        "nbt":"Items[0].id","source":"block","block":"~ ~ ~","extra":[
            {"object":"atlas","sprite":"demo:badge","fallback":["\u00a7aBadge",{"text":" pack"}]}
        ]
    }}}"#;
    f.folder("folder", &[("pack.mcmeta", folder)]);
    f.zip("icons.zip", &[("pack.mcmeta", zip), ("assets/demo/texts/splashes.txt", b"Badge")], true);
    // No format declaration: the description-only fallback still lists a
    // correctly formed component even when it produces no visible text.
    let silent = br#"{"pack":{"description":{"score":{"name":"*","objective":"points"}}}}"#;
    f.folder("silent", &[("pack.mcmeta", silent)]);
    f.folder("broken", &[("pack.mcmeta", br#"{"pack":{"description":{"score":{"name":"*"}}}}"#)]);
    let mut repo = f.repo();
    assert_eq!(ids(&repo), ["file/folder", "file/icons.zip", "file/silent", VANILLA]);
    assert_eq!(repo.pack("file/silent").unwrap().compatibility, Compatibility::Unknown);
    let mut model = SelectionModel::new(&repo);
    model.select(&repo, "file/folder");
    model.select(&repo, "file/icons.zip");
    model.select(&repo, "file/silent");
    model.commit(&mut repo);
    let mut saved = PackOptions::default();
    repo.update_options(&mut saved);
    assert_eq!(saved.resource_packs, [VANILLA, "file/folder", "file/icons.zip", "file/silent"]);
    assert_eq!(saved.incompatible, ["file/silent"]);

    let mut fresh = f.repo();
    let mut options = PackOptions {
        resource_packs: read_list(&write_list(&saved.resource_packs)),
        incompatible: read_list(&write_list(&saved.incompatible)),
    };
    fresh.load_selected(&mut options);
    fresh.reload();
    assert_eq!(fresh.selected, saved.resource_packs);
    assert_eq!(fresh.pack("file/folder").unwrap().extended_description(), "For @a!");
    assert_eq!(fresh.pack("file/icons.zip").unwrap().extended_description(), "Badge pack");
    assert_eq!(fresh.pack("file/silent").unwrap().extended_description(), "");
    assert_eq!(Stack::open(&fresh).get_bytes("demo", "texts/splashes.txt").unwrap(), b"Badge");
}

#[test]
fn pack_mcmeta_formats_are_checked_as_java_checks_them() {
    let compat = |json: &str| meta::read(json.as_bytes()).map(|m| m.compatibility);
    assert_eq!(meta::FORMAT, PackFormat::of(104, 0));
    assert_eq!(
        compat(r#"{"pack":{"description":"x","min_format":[104,0],"max_format":104}}"#),
        Ok(Compatibility::Compatible)
    );
    assert_eq!(
        compat(r#"{"pack":{"description":"x","min_format":90,"max_format":110}}"#),
        Ok(Compatibility::Compatible)
    );
    // Before format 65 only `pack_format` (with `supported_formats`) counts.
    assert_eq!(compat(r#"{"pack":{"description":"x","pack_format":34}}"#), Ok(Compatibility::TooOld));
    assert_eq!(compat(r#"{"pack":{"description":"x","min_format":105,"max_format":105}}"#), Ok(Compatibility::TooNew));
    // Formats that don't parse read as "broken or incompatible".
    assert_eq!(compat(r#"{"pack":{"description":"x","min_format":"one"}}"#), Ok(Compatibility::Unknown));
    // A pack.mcmeta without a description leaves the pack out.
    assert!(compat(r#"{"pack":{"pack_format":104}}"#).is_err());
    assert!(compat("not json").is_err());
    // Text components: translated keys fall back, formatting codes go.
    let m = meta::read(
        r#"{"pack":{"min_format":104,"max_format":104,"description":[{"text":"\u00a7aGreen"}," pack"]}}"#.as_bytes(),
    )
    .unwrap();
    assert_eq!(m.description, "Green pack");
}

#[test]
fn selection_order_and_options_round_trip() {
    let f = Folder::new("order");
    let meta = current();
    for name in ["a", "b", "c"] {
        f.folder(name, &[("pack.mcmeta", &meta)]);
    }
    f.folder("old", &[("pack.mcmeta", &mcmeta(r#""pack_format":15"#, "Old"))]);
    let mut repo = f.repo();

    // `loadSelectedResourcePacks`: bare names are looked up as `file/`,
    // missing packs and newly incompatible ones are dropped.
    let mut options = PackOptions {
        resource_packs: vec!["vanilla".into(), "a".into(), "file/gone".into(), "file/old".into(), "file/c".into()],
        incompatible: Vec::new(),
    };
    repo.load_selected(&mut options);
    assert_eq!(repo.selected, ["vanilla", "file/a", "file/c"]);
    assert_eq!(options.resource_packs, ["vanilla", "a", "file/c"]);

    // The screen's lists: Selected top first; a newly selected pack goes on top.
    let mut model = SelectionModel::new(&repo);
    assert_eq!(model.selected, ["file/c", "file/a", "vanilla"]);
    assert_eq!(model.unselected, ["file/b", "file/old"]);
    model.select(&repo, "file/b");
    assert_eq!(model.selected, ["file/b", "file/c", "file/a", "vanilla"]);
    assert!(!model.can_move_up(&repo, "file/b"));
    model.move_down(&repo, "file/b");
    assert_eq!(model.selected, ["file/c", "file/b", "file/a", "vanilla"]);
    // The built-in pack can move but never leave the Selected list.
    assert!(!model.can_unselect(&repo, VANILLA));
    model.unselect(&repo, VANILLA);
    model.move_up(&repo, VANILLA);
    assert_eq!(model.selected, ["file/c", "file/b", "vanilla", "file/a"]);
    model.unselect(&repo, "file/a");
    // An incompatible pack the player confirmed selecting is kept, and
    // listed as incompatible.
    model.select(&repo, "file/old");
    model.commit(&mut repo);
    assert_eq!(repo.selected, ["vanilla", "file/b", "file/c", "file/old"], "bottom first");

    let mut options = PackOptions::default();
    assert!(repo.update_options(&mut options));
    assert_eq!(options.resource_packs, ["vanilla", "file/b", "file/c", "file/old"]);
    assert_eq!(options.incompatible, ["file/old"]);
    assert!(!repo.update_options(&mut options), "unchanged: no reload");

    // `options.txt` holds them as JSON lists, and they load back.
    let line = write_list(&options.resource_packs);
    assert_eq!(line, r#"["vanilla","file/b","file/c","file/old"]"#);
    let mut again = PackOptions { resource_packs: read_list(&line), incompatible: read_list(r#"["file/old"]"#) };
    let mut fresh = f.repo();
    fresh.load_selected(&mut again);
    assert_eq!(fresh.selected, repo.selected);
    assert_eq!(read_list("garbage"), Vec::<String>::new());

    // A pack that disappears leaves the lists when the folder is read again.
    std::fs::remove_dir_all(f.0.join("c")).unwrap();
    let mut model = SelectionModel::new(&fresh);
    model.find_new_packs(&mut fresh);
    assert_eq!(model.selected, ["file/old", "file/b", "vanilla"]);
    assert!(repository::detect(&f.0.join("c")).is_none());
}

#[test]
fn resources_resolve_to_the_top_most_pack() {
    let f = Folder::new("overrides");
    let meta = current();
    f.folder(
        "low",
        &[
            ("pack.mcmeta", &meta),
            ("assets/minecraft/textures/block/stone.png", b"low stone"),
            ("assets/minecraft/textures/block/dirt.png", b"low dirt"),
        ],
    );
    f.zip("high.zip", &[("pack.mcmeta", &meta), ("assets/minecraft/textures/block/stone.png", b"high stone")], true);
    let mut repo = f.repo();
    repo.set_selected(&["vanilla".into(), "file/low".into(), "file/high.zip".into()]);
    let stack = Stack::open(&repo);
    let get = |path: &str| match stack.get("minecraft", path) {
        Some(Found::Pack { id, bytes }) => Some((id, String::from_utf8(bytes).unwrap())),
        Some(Found::Vanilla) => Some(("vanilla".into(), String::new())),
        None => None,
    };
    assert_eq!(get("textures/block/stone.png"), Some(("file/high.zip".into(), "high stone".into())));
    assert_eq!(get("textures/block/dirt.png"), Some(("file/low".into(), "low dirt".into())));
    // Nothing in a pack: the game's own resource.
    assert_eq!(get("textures/block/sand.png"), Some(("vanilla".into(), String::new())));
    // Nothing leaves a pack.
    assert_eq!(stack.get("minecraft", "../pack.mcmeta"), None);

    // The built-in pack moved above `low` masks it, as Java's stack does.
    repo.set_selected(&["file/low".into(), "vanilla".into(), "file/high.zip".into()]);
    let stack = Stack::open(&repo);
    assert_eq!(stack.get("minecraft", "textures/block/dirt.png"), Some(Found::Vanilla));
    assert!(matches!(stack.get("minecraft", "textures/block/stone.png"), Some(Found::Pack { .. })));
}

#[cfg(feature = "client")]
#[test]
fn pack_textures_replace_the_game_layers() {
    use voxelcraft::resource_pack::textures::{self, Image, Target};
    use voxelcraft::world::block::tex;
    let f = Folder::new("textures");
    // A 32 x 32 stone (v1.8 Track 4: kept whole), an animated dirt strip
    // of two 16 x 16 frames, a 64 x 64 cobblestone (averaged down to
    // 32 x 32) and an 8 x 8 gravel (repeated up to 16 x 16).
    let stone = Image { w: 32, h: 32, px: vec![[200, 30, 30, 255]; 32 * 32] };
    let cobble =
        Image { w: 64, h: 64, px: (0..64 * 64).map(|i| [if i % 2 == 0 { 100 } else { 200 }, 0, 0, 255]).collect() };
    let gravel = Image { w: 8, h: 8, px: (0..64).map(|i| [i as u8, 0, 0, 255]).collect() };
    let (cobble, gravel) = (textures::encode_png(&cobble), textures::encode_png(&gravel));
    let mut dirt = Image { w: 16, h: 32, px: vec![[10, 20, 200, 255]; 16 * 32] };
    for p in &mut dirt.px[16 * 16..] {
        *p = [0, 255, 0, 255];
    }
    let (stone, dirt) = (textures::encode_png(&stone), textures::encode_png(&dirt));
    f.folder(
        "red",
        &[
            ("pack.mcmeta", &current()),
            ("assets/minecraft/textures/block/stone.png", &stone),
            ("assets/minecraft/textures/block/dirt.png", &dirt),
            ("assets/minecraft/textures/block/dirt.png.mcmeta", br#"{"animation":{}}"#),
            ("assets/minecraft/textures/block/cobblestone.png", &cobble),
            ("assets/minecraft/textures/block/gravel.png", &gravel),
        ],
    );
    let mut repo = f.repo();
    repo.set_selected(&["vanilla".into(), "file/red".into()]);
    let overrides = textures::load(&Stack::open(&repo));
    let find = |layer: u16| overrides.iter().find(|o| o.target == Target::Layer(layer)).expect("override");
    let s = find(tex::STONE);
    assert_eq!((s.image.w, s.image.h, s.pack.as_str()), (32, 32, "file/red"));
    assert!(s.image.px.iter().all(|&p| p == [200, 30, 30, 255]));
    let d = find(tex::DIRT);
    assert_eq!((d.image.w, d.image.h), (16, 16));
    assert!(d.image.px.iter().all(|&p| p == [10, 20, 200, 255]), "the animation's first frame");
    // v1.7 Track 4: the strip plays, a frame a tick.
    let anim = d.animation.as_ref().expect("an animation");
    assert_eq!(anim.frames.len(), 2);
    assert!(anim.frames[1].px.iter().all(|&p| p == [0, 255, 0, 255]));
    let mut ticker = anim.ticker.clone();
    ticker.tick();
    assert_eq!(ticker.draw(), Some(voxelcraft::resource_pack::animation::Draw::Frame(1)));
    // v1.8 Track 4: each texture has one target, its layer; art larger
    // than 32 x 32 is averaged down to it and smaller art repeated.
    assert_eq!(overrides.iter().filter(|o| o.target == Target::Layer(tex::STONE)).count(), 1);
    let c = find(tex::COBBLESTONE);
    assert_eq!((c.image.w, c.image.h), (32, 32));
    assert!(c.image.px.iter().all(|&p| p == [150, 0, 0, 255]), "{:?}", c.image.px[0]);
    let g = find(tex::GRAVEL);
    assert_eq!((g.image.w, g.image.h), (16, 16));
    assert_eq!(g.image.at(3, 2), [8 + 1, 0, 0, 255]);
    assert!(s.animation.is_none());
    // Only what the pack has is replaced.
    assert!(overrides.iter().all(|o| o.target != Target::Layer(tex::PLANKS)));
    assert!(textures::load(&Stack::vanilla()).is_empty());
}

/// A cactus's side, top and bottom each reach their own layer, their clear
/// edges kept (v1.14, after its tracks: the underside shared the top's).
#[cfg(feature = "client")]
#[test]
fn a_packs_cactus_pictures_keep_their_clear_edges() {
    use voxelcraft::resource_pack::textures::{self, Image, Target};
    use voxelcraft::world::{block::tex, cactus::BOTTOM_TEX};
    let f = Folder::new("cactus");
    // Clear in the outermost columns (and rows), its own colour within.
    let picture = |green: u8, rows: bool| {
        let edge = |i: usize| i == 0 || i == 15;
        let px = (0..256).map(|i| if edge(i % 16) || rows && edge(i / 16) { [0; 4] } else { [9, green, 9, 255] });
        textures::encode_png(&Image { w: 16, h: 16, px: px.collect() })
    };
    let (side, top, bottom) = (picture(100, false), picture(150, true), picture(200, true));
    let meta = current();
    let files = [
        ("pack.mcmeta", meta.as_ref()),
        ("assets/minecraft/textures/block/cactus_side.png", side.as_slice()),
        ("assets/minecraft/textures/block/cactus_top.png", top.as_slice()),
        ("assets/minecraft/textures/block/cactus_bottom.png", bottom.as_slice()),
    ];
    f.folder("prickly", &files);
    let mut repo = f.repo();
    repo.set_selected(&["vanilla".into(), "file/prickly".into()]);
    let overrides = textures::load(&Stack::open(&repo));
    for (layer, green, rows) in [(tex::CACTUS_SIDE, 100, false), (tex::CACTUS_TOP, 150, true), (BOTTOM_TEX, 200, true)]
    {
        let of: Vec<_> = overrides.iter().filter(|o| o.target == Target::Layer(layer)).collect();
        assert_eq!(of.len(), 1, "layer {layer}");
        let image = &of[0].image;
        assert_eq!((image.w, image.h), (16, 16));
        assert_eq!(image.at(7, 7), [9, green, 9, 255], "layer {layer}");
        assert_eq!((image.at(0, 7)[3], image.at(15, 7)[3]), (0, 0), "layer {layer}");
        assert_eq!(image.at(7, 0)[3], if rows { 0 } else { 255 }, "layer {layer}");
    }
}

#[test]
fn pack_sounds_language_and_splashes_resolve() {
    let f = Folder::new("text");
    let meta = current();
    let sounds_low = br#"{
        "block.stone.break": {"sounds": ["custom/crack"]},
        "custom.new": {"subtitle": "subtitles.custom.new", "sounds": [{"name": "custom/new", "weight": 3, "volume": 0.5}]}
    }"#;
    let sounds_high = br#"{"block.stone.break": {"replace": true, "sounds": ["custom/crack", "custom/missing"]}}"#;
    // `high` isn't selected until later.
    f.folder(
        "low",
        &[
            ("pack.mcmeta", &meta),
            ("assets/minecraft/sounds.json", sounds_low),
            ("assets/minecraft/sounds/custom/crack.ogg", b"OggS"),
            ("assets/minecraft/sounds/custom/new.ogg", b"OggS"),
            (
                "assets/minecraft/lang/en_us.json",
                br#"{"block.minecraft.stone":"Rock","menu.options":"Choices",
                    "block.minecraft.redstone_torch":"Brand","block.minecraft.redstone_wall_torch":"Sconce",
                    "item.minecraft.wheat":"Ears","block.minecraft.wheat":"Crop"}"#,
            ),
            ("assets/minecraft/texts/splashes.txt", b"Low splash\n"),
        ],
    );
    f.folder(
        "high",
        &[
            ("pack.mcmeta", &meta),
            ("assets/minecraft/sounds.json", sounds_high),
            ("assets/minecraft/lang/en_us.json", br#"{"block.minecraft.stone":"Boulder"}"#),
            ("assets/minecraft/texts/splashes.txt", b"  High one  \nHigh two\n"),
        ],
    );
    let mut repo = f.repo();

    // Sounds: `low` adds a file to the game's stone breaking (Java's
    // weight 4) and a new event.
    repo.set_selected(&["vanilla".into(), "file/low".into()]);
    let stack = Stack::open(&repo);
    let reg = sounds::load(&stack);
    assert_eq!(reg.weight("minecraft:block.stone.break"), 4 + 1);
    assert_eq!(reg.weight("minecraft:custom.new"), 3);
    assert_eq!(reg.events["minecraft:custom.new"].subtitle.as_deref(), Some("subtitles.custom.new"));
    assert!(matches!(reg.pick("minecraft:block.stone.break", |_| 0), Some(sounds::Pick::Vanilla { .. })));
    match reg.pick("minecraft:block.stone.break", |_| 4) {
        Some(sounds::Pick::File(s)) => {
            assert_eq!(s.file(), Some(("minecraft".into(), "sounds/custom/crack.ogg".into())))
        }
        other => panic!("{other:?}"),
    }
    // `high` replaces it; a file no pack holds is left out.
    repo.set_selected(&["vanilla".into(), "file/low".into(), "file/high".into()]);
    let stack = Stack::open(&repo);
    let reg = sounds::load(&stack);
    assert_eq!(reg.weight("minecraft:block.stone.break"), 1);

    // Language: the top-most pack's line wins, the lower one's other keys stay.
    let table = lang::load(&stack);
    assert_eq!(table["block.minecraft.stone"], "Boulder");
    assert_eq!(table["menu.options"], "Choices");
    lang::set(table);
    assert_eq!(lang::text("block.minecraft.stone", "Stone"), "Boulder");
    assert_eq!(lang::text("block.minecraft.dirt", "Dirt"), "Dirt");
    let stone = voxelcraft::item::Item::from_block(voxelcraft::world::block::Block::STONE);
    assert_eq!(lang::item_key(stone), Some("block.minecraft.stone"));
    let stone = voxelcraft::inventory::Stack::new(stone, 1);
    assert_eq!(lang::stack_title(&stone, "Stone".into()), "Boulder");
    // An item two blocks share goes by its own key, not the wall block's,
    // and a crop's by the item's, not the crop's.
    for (name, title) in [("redstone torch", "Brand"), ("wheat", "Ears")] {
        let stack = voxelcraft::inventory::Stack::new(voxelcraft::item::Item::from_name(name).unwrap(), 1);
        assert_eq!(lang::stack_title(&stack, String::new()), title);
    }

    // Splashes: the top-most pack's file only, trimmed.
    let lines = splash::load(&stack);
    assert_eq!(lines, ["High one", "High two"]);
    splash::set(lines);
    assert_eq!(splash::pick(6, 1, None, |_| 1).as_deref(), Some("High two"));
    assert_eq!(splash::pick(6, 1, Some("Alex"), |_| 42).as_deref(), Some("ALEX IS YOU"));

    // The built-in pack on top: the game's own text, no splashes.
    repo.set_selected(&["file/low".into(), "file/high".into(), "vanilla".into()]);
    let stack = Stack::open(&repo);
    assert!(lang::load(&stack).is_empty());
    assert!(splash::load(&stack).is_empty());
    // The built-in sounds.json adds the game's sound back (it doesn't
    // replace), after `high` replaced the event.
    assert_eq!(sounds::load(&stack).weight("minecraft:block.stone.break"), 1 + 4);
    lang::set(Default::default());
    splash::set(Vec::new());
    assert_eq!(splash::pick(6, 1, None, |_| 0), None);
}

/// v1.8 Track 4: the languages the selected packs supply
/// (`LanguageManager.extractLanguages`) and the selected one read over
/// English (`ClientLanguage.loadFrom`), with packs written here.
#[test]
fn pack_languages_read_over_english() {
    let f = Folder::new("languages");
    let named = r#"{
        "pack": {"min_format": [104, 0], "max_format": [104, 0], "description": "A test language"},
        "language": {
            "xx_yy": {"region": "Testland", "name": "Testish"},
            "qq_qq": {"region": "Nowhere", "name": "Silent"}
        }
    }"#;
    f.folder(
        "named",
        &[
            ("pack.mcmeta", named.as_bytes()),
            ("assets/minecraft/lang/en_us.json", br#"{"menu.options":"Choices","menu.quit":"Leave"}"#),
            ("assets/minecraft/lang/xx_yy.json", br#"{"menu.options":"Opsies","gui.done":"Dun"}"#),
        ],
    );
    // A second pack names the same code differently and holds a language
    // only as a file.
    let renamed = named.replace("Testish", "Other");
    f.folder(
        "above",
        &[
            ("pack.mcmeta", renamed.as_bytes()),
            ("assets/minecraft/lang/xx_yy.json", br#"{"gui.done":"Dunner"}"#),
            ("assets/other/lang/zz_zz.json", br#"{"gui.done":"Zed"}"#),
            ("assets/other/lang/NOT-a-code!.json", b"{}"),
        ],
    );
    let mut repo = f.repo();
    repo.set_selected(&["vanilla".into(), "file/named".into(), "file/above".into()]);
    let stack = Stack::open(&repo);
    let languages = lang::languages(&stack);
    // Sorted by code; the lower pack's name for a code stays (`putIfAbsent`).
    assert_eq!(languages.keys().map(String::as_str).collect::<Vec<_>>(), ["en_us", "qq_qq", "xx_yy", "zz_zz"]);
    assert_eq!(languages["en_us"].title(), "English (US)");
    assert_eq!(languages["xx_yy"].title(), "Testish (Testland)");
    assert_eq!(languages["zz_zz"].title(), "zz_zz");

    // English alone: the packs' English over the game's.
    let english = lang::load_selected(&stack, &languages, "en_us");
    assert_eq!(english.stack, ["en_us"]);
    assert_eq!(english.table["menu.options"], "Choices");
    assert!(!english.table.contains_key("gui.done") && english.empty.is_none());

    // The selected language over English, the higher pack's line on top;
    // a key it lacks keeps the English.
    let testish = lang::load_selected(&stack, &languages, "xx_yy");
    assert_eq!(testish.stack, ["en_us", "xx_yy"]);
    assert_eq!(testish.table["menu.options"], "Opsies");
    assert_eq!(testish.table["gui.done"], "Dunner");
    assert_eq!(testish.table["menu.quit"], "Leave");
    assert_eq!(lang::load_selected(&stack, &languages, "zz_zz").table["gui.done"], "Zed");

    // A language a pack names without a file reads as English and is reported.
    let silent = lang::load_selected(&stack, &languages, "qq_qq");
    assert_eq!((silent.stack.as_slice(), silent.empty.as_deref()), (["en_us".to_string()].as_slice(), Some("qq_qq")));
    assert_eq!(silent.table, english.table);
    // One no pack supplies is English too (Java falls back the same way).
    let unknown = lang::load_selected(&stack, &languages, "fr_fr");
    assert_eq!((unknown.table, unknown.empty), (english.table.clone(), None));

    // The built-in pack on top drops the packs' English, not their other
    // languages (the game has no file for them).
    repo.set_selected(&["file/named".into(), "file/above".into(), "vanilla".into()]);
    let stack = Stack::open(&repo);
    let languages = lang::languages(&stack);
    assert!(lang::load_selected(&stack, &languages, "en_us").table.is_empty());
    let testish = lang::load_selected(&stack, &languages, "xx_yy");
    assert_eq!(testish.table.get("menu.options").map(String::as_str), Some("Opsies"));
    assert!(!testish.table.contains_key("menu.quit"));

    // Unselected packs supply nothing.
    repo.set_selected(&["vanilla".into()]);
    let languages = lang::languages(&Stack::open(&repo));
    assert_eq!(languages.keys().map(String::as_str).collect::<Vec<_>>(), ["en_us"]);
}

/// v1.7 Track 4: a pack's `colormap/grass.png` gives the biomes without a
/// grass colour of their own their grass colour, sampled at each biome's
/// climate as `ColorMapColorUtil.get` samples it; the rest keep theirs.
#[cfg(feature = "client")]
#[test]
fn pack_colour_maps_tint_the_biomes() {
    use voxelcraft::resource_pack::colormap;
    use voxelcraft::resource_pack::textures::{self, Image};
    use voxelcraft::world::biome_tint::{self, TintKind};
    use voxelcraft::world::terrain::Biome;
    let f = Folder::new("colormaps");
    let grass = textures::encode_png(&Image { w: 256, h: 256, px: vec![[0x12, 0x34, 0x56, 255]; 256 * 256] });
    f.folder("tint", &[("pack.mcmeta", &current()), ("assets/minecraft/textures/colormap/grass.png", &grass)]);
    let mut repo = f.repo();
    repo.set_selected(&["vanilla".into(), "file/tint".into()]);
    let maps = colormap::load(&Stack::open(&repo));
    assert!(maps[0].as_ref().is_some_and(|m| m.len() == 256 * 256 && m[0] == 0xFF12_3456));
    assert!(maps[1].is_none() && maps[2].is_none(), "only grass");
    let plains = biome_tint::overworld(Biome::Plains);
    let badlands = biome_tint::overworld(Biome::Badlands);
    let (own_plains, own_badlands) =
        (biome_tint::colour(plains, TintKind::Grass, 0, 0), biome_tint::colour(badlands, TintKind::Grass, 0, 0));
    let foliage = biome_tint::colour(plains, TintKind::Foliage, 0, 0);
    let before = biome_tint::pack_generation();
    assert!(colormap::apply(&maps));
    assert!(biome_tint::pack_generation() != before, "worlds mesh again");
    assert_eq!(biome_tint::colour(plains, TintKind::Grass, 0, 0) & 0xFF_FFFF, 0x12_3456);
    assert_eq!(biome_tint::colour(badlands, TintKind::Grass, 0, 0), own_badlands, "badlands name their own");
    assert_eq!(biome_tint::colour(plains, TintKind::Foliage, 0, 0), foliage);
    // The built-in pack above it: Java's own map again.
    repo.set_selected(&["file/tint".into(), "vanilla".into()]);
    let maps = colormap::load(&Stack::open(&repo));
    assert!(maps.iter().all(Option::is_none));
    assert!(colormap::apply(&maps));
    assert_eq!(biome_tint::colour(plains, TintKind::Grass, 0, 0), own_plains);
    assert!(!colormap::apply(&maps), "nothing changed");
}
