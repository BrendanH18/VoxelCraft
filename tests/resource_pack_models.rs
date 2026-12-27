//! v1.7 Track 3 (DEF-05): resource pack block and item models read from
//! packs on disk, as Java 26.3 resolves them over its own files: a pack's
//! blockstate and model reshape a block, its own textures take the
//! reserved layers, the top-most pack wins, and taking the packs away (or
//! moving the built-in pack above them) gives the game's own models back.

use std::path::PathBuf;

use voxelcraft::resource_pack::models::{self, Kind, PASS_CUTOUT, Scene, Shown, TEX, View};
use voxelcraft::resource_pack::{Repository, Stack};
use voxelcraft::world::block::Block;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("voxelcraft-models-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }

    fn folder(&self, name: &str, files: &[(&str, &[u8])]) {
        let root = self.0.join(name);
        for (path, bytes) in files {
            let p = root.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, bytes).unwrap();
        }
    }

    fn repo(&self, selected: &[&str]) -> Repository {
        let mut repo = Repository::new(Some(self.0.clone()));
        repo.set_selected(&selected.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        repo
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const META: &[u8] = br#"{"pack":{"min_format":[97,1],"max_format":[97,1],"description":"Models"}}"#;

#[test]
fn bad_weights_fall_back_per_file_and_recover_on_reload() {
    use voxelcraft::world::block::tex;

    let f = Folder::new("weights");
    let stone = "assets/minecraft/blockstates/stone.json";
    let fence = "assets/minecraft/blockstates/oak_fence.json";
    let invalid = r#"[{"model":"block/stone","weight":2147483647},{"model":"block/dirt","weight":2}]"#;
    let valid = r#"[{"model":"block/stone","weight":1073741824},{"model":"block/dirt","weight":1073741823}]"#;
    let put = |list: &str| {
        let variants = format!(r#"{{"variants":{{"":{list}}}}}"#);
        let multipart =
            format!(r#"{{"multipart":[{{"apply":{valid}}},{{"when":{{"north":"true"}},"apply":{list}}}]}}"#);
        f.folder("weighted", &[("pack.mcmeta", META), (stone, variants.as_bytes()), (fence, multipart.as_bytes())]);
    };
    put(invalid);
    f.folder(
        "weighted",
        &[("assets/minecraft/blockstates/dirt.json", br#"{"variants":{"":{"model":"block/stone"}}}"#)],
    );
    let mut repo = f.repo(&["vanilla", "file/weighted"]);
    let broken = models::load(&Stack::open(&repo));
    assert_eq!(broken.blocks.ids, ["dirt"]);
    assert!(broken.blocks.model(Block::STONE).is_none());
    assert!(broken.blocks.model_combo(Block::OAK_FENCE, 0).is_none());
    assert_eq!(broken.warnings.len(), 2, "{:?}", broken.warnings);
    for path in ["blockstates/stone.json", "blockstates/oak_fence.json"] {
        assert!(broken.warnings.iter().any(|w| w.contains(path) && w.contains("weight")));
    }

    put(valid);
    repo.reload();
    let fixed = models::load(&Stack::open(&repo));
    assert!(fixed.warnings.is_empty(), "{:?}", fixed.warnings);
    let stone = fixed.blocks.model(Block::STONE).unwrap();
    let fence = fixed.blocks.model_at(Block::OAK_FENCE, &|_| Block::OAK_FENCE).unwrap();
    let layers = |model: &models::StateModel, pos| {
        let mut layers = Vec::new();
        model.pick(pos, |faces, _| layers.push(fixed.blocks.faces[faces.start].layer));
        layers
    };
    // Java 26.4.1 nextInt(Integer.MAX_VALUE), seeded by Mth.getSeed
    // for variants, then by nextLong() for each independent fence part.
    assert_eq!(layers(stone, [0, 0, 0]), [tex::DIRT]);
    assert_eq!(layers(stone, [5, 64, -3]), [tex::STONE]);
    assert_eq!(layers(fence, [0, 0, 0]), [tex::STONE; 2]);
    assert_eq!(layers(fence, [5, 64, -3]), [tex::DIRT; 2]);
}

/// A cobblestone "table": a top slab on a centre post, with the pack's
/// own top texture and Java's cobblestone on the post.
const TABLE: &[u8] = br##"{
  "parent": "minecraft:block/block",
  "ambientocclusion": false,
  "textures": {"top": "example:block/table_top", "post": "minecraft:block/cobblestone", "particle": "#post"},
  "elements": [
    {"from": [0, 13, 0], "to": [16, 16, 16], "faces": {
      "up": {"texture": "#top", "cullface": "up"}, "down": {"texture": "#top"},
      "north": {"texture": "#top", "uv": [0, 0, 16, 3]}, "south": {"texture": "#top", "uv": [0, 0, 16, 3]},
      "west": {"texture": "#top", "uv": [0, 0, 16, 3]}, "east": {"texture": "#top", "uv": [0, 0, 16, 3]}}},
    {"from": [6, 0, 6], "to": [10, 13, 10], "faces": {
      "north": {"texture": "#post"}, "south": {"texture": "#post"},
      "west": {"texture": "#post"}, "east": {"texture": "#post"}, "down": {"texture": "#post", "cullface": "down"}}}
  ]
}"##;

#[cfg(feature = "client")]
fn png(rgba: [u8; 4]) -> Vec<u8> {
    use voxelcraft::resource_pack::textures::{Image, encode_png};
    let mut img = Image { w: 16, h: 16, px: vec![rgba; 256] };
    // A see-through corner: the faces showing it are cut out.
    img.px[0] = [0, 0, 0, 0];
    encode_png(&img)
}

#[cfg(not(feature = "client"))]
fn png(_: [u8; 4]) -> Vec<u8> {
    Vec::new()
}

#[test]
fn a_pack_reshapes_cobblestone_and_reloads_back_to_vanilla() {
    let f = Folder::new("table");
    let top = png([180, 120, 60, 255]);
    f.folder(
        "tables",
        &[
            ("pack.mcmeta", META),
            ("assets/minecraft/blockstates/cobblestone.json", br#"{"variants":{"":{"model":"example:block/table"}}}"#),
            ("assets/example/models/block/table.json", TABLE),
            ("assets/example/textures/block/table_top.png", &top),
        ],
    );
    let repo = f.repo(&["vanilla", "file/tables"]);
    let baked = models::load(&Stack::open(&repo));
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    assert_eq!(baked.blocks.ids, ["cobblestone"]);
    let m = baked.blocks.model(Block::COBBLESTONE).expect("cobblestone is a table");
    assert!(!m.multipart && m.parts.len() == 1);
    let c = m.parts[0].choices[0];
    let faces = &baked.blocks.faces[c.start as usize..(c.start + c.len) as usize];
    assert_eq!(faces.len(), 11, "six top faces and the post's five");
    assert!(faces.iter().all(|f| f.flags & models::FLAG_NO_AO != 0));
    // The top's texture is the pack's own: a reserved layer, cut out where
    // its alpha is 0; the post's is the game's cobblestone layer.
    let top_faces: Vec<_> = faces.iter().filter(|f| f.pos.iter().all(|p| p[1] >= 13 * 256)).collect();
    #[cfg(feature = "client")]
    {
        assert!(top_faces.iter().all(|f| f.layer == TEX && f.pass == PASS_CUTOUT), "{top_faces:?}");
        assert_eq!(baked.textures.len(), 1);
        assert_eq!(baked.textures[0].target, voxelcraft::resource_pack::textures::Target::Layer(TEX));
        assert_eq!(baked.textures[0].image.px[1], [180, 120, 60, 255]);
    }
    #[cfg(not(feature = "client"))]
    let _ = (&top_faces, TEX, PASS_CUTOUT);
    let cobble = voxelcraft::world::block::Block::COBBLESTONE.info().tex[0];
    assert!(faces.iter().filter(|f| f.pos.iter().any(|p| p[1] < 13 * 256)).all(|f| f.layer == cobble));
    // The item follows the block's new model (`items/cobblestone.json`
    // names `block/cobblestone`, which the pack doesn't change: Java's item
    // keeps the cube).
    let item = voxelcraft::item::Item::from_block(Block::COBBLESTONE);
    let stack = voxelcraft::inventory::Stack::new(item, 1);
    assert_eq!(baked.items.kind(&stack, View::GUI, &Scene::default()), Kind::Own);

    // The built-in pack moved above the pack masks it: nothing is taken over.
    let masked = models::load(&Stack::open(&f.repo(&["file/tables", "vanilla"])));
    assert!(masked.is_empty());
    // And with the pack deselected the game draws its own models.
    let vanilla = models::load(&Stack::open(&f.repo(&["vanilla"])));
    assert!(vanilla.is_empty());
    models::install(Some(std::sync::Arc::new(baked)));
    assert!(models::installed().is_some());
    models::install(Some(std::sync::Arc::new(vanilla)));
    assert!(models::installed().is_none());
}

#[test]
fn the_top_pack_wins_and_items_take_pack_models() {
    let f = Folder::new("items");
    f.folder(
        "low",
        &[
            ("pack.mcmeta", META),
            (
                "assets/minecraft/models/item/stick.json",
                br#"{"parent":"minecraft:item/generated","textures":{"layer0":"minecraft:item/blaze_rod"}}"#,
            ),
        ],
    );
    f.folder(
        "high",
        &[
            ("pack.mcmeta", META),
            (
                "assets/minecraft/models/item/stick.json",
                br##"{"textures":{"t":"minecraft:block/oak_planks"},"display":{"gui":{"rotation":[30,45,0],"scale":[0.5,0.5,0.5]}},
                  "elements":[{"from":[7,0,7],"to":[9,16,9],"faces":{"north":{"texture":"#t"},"south":{"texture":"#t"},"up":{"texture":"#t"}}}]}"##,
            ),
        ],
    );
    let stick = voxelcraft::java_registry::item("stick", "Stick").unwrap();
    let stack = voxelcraft::inventory::Stack::new(stick, 1);
    // `low` alone: the stick shows the blaze rod's sprite.
    let low = models::load(&Stack::open(&f.repo(&["vanilla", "file/low"])));
    let rod = voxelcraft::java_registry::item("blaze_rod", "Blaze Rod").unwrap().icon_layer().unwrap();
    let scene = Scene::default();
    assert!(matches!(low.items.shown(&stack, View::GUI, &scene), Shown::Flat { layer, .. } if layer == rod));
    // `high` above it: a 3D stick, placed by its own GUI transform.
    let both = models::load(&Stack::open(&f.repo(&["vanilla", "file/low", "file/high"])));
    let Shown::Mesh(mesh) = both.items.shown(&stack, View::GUI, &scene) else { panic!("the high pack's mesh") };
    assert_eq!(mesh.quads.len(), 3);
    assert_eq!((mesh.display.gui.rotation, mesh.display.gui.scale), ([30.0, 45.0, 0.0], [0.5; 3]));
    assert!(both.blocks.models.is_empty(), "no block changed");
}

/// The committed pack the captures wear: stone as a pillar crossed by a
/// stud turned 45° about z, the stud in the pack's own texture.
#[test]
fn the_committed_reshape_pack_bakes() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/resource_packs");
    let mut repo = Repository::new(Some(dir));
    repo.set_selected(&["vanilla".to_string(), "file/reshape".to_string()]);
    let baked = models::load(&Stack::open(&repo));
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    assert!(baked.blocks.ids.iter().any(|id| id == "stone"), "{:?}", baked.blocks.ids);
    let m = baked.blocks.model(Block::STONE).expect("stone is reshaped");
    let c = m.parts[0].choices[0];
    let faces = &baked.blocks.faces[c.start as usize..(c.start + c.len) as usize];
    assert_eq!(faces.len(), 12, "the pillar's six faces and the stud's six");
    // Only the pillar's ends touch the block's edges; its sides stand in.
    assert_eq!(faces.iter().filter(|f| f.on_edge()).count(), 2);
    #[cfg(feature = "client")]
    assert_eq!(faces.iter().filter(|f| f.layer == TEX).count(), 6, "the stud wears the pack's texture");
}
