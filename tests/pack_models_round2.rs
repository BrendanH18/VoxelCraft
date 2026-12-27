//! v1.8 Track 3 (DEF-05): the committed test packs read from disk and
//! installed, as the game installs the selected packs: `joinery` rebuilds
//! a fence, a wall and a pane from the connections the game derives, and
//! `item_properties` draws items by their stack, holder and place. The
//! game's item renderers ask the functions checked here, and falling and
//! piston-moved blocks are drawn from `visit_loose_quads`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use voxelcraft::content::{item_display, item_models};
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::resource_pack::models::{
    self, Baked, Derived, DisplayContext, Holder, Kind, Loose, STATE_DERIVED, Scene, Using, View,
};
use voxelcraft::resource_pack::{Repository, Stack as Packs};
use voxelcraft::world::block::{Block, Facing};

/// The installed models are the process's: one test holds them at a time.
static INSTALLED: Mutex<()> = Mutex::new(());

fn load(pack: &str) -> Baked {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/resource_packs");
    let mut repo = Repository::new(Some(dir));
    repo.set_selected(&["vanilla".to_string(), format!("file/{pack}")]);
    let baked = models::load(&Packs::open(&repo));
    assert!(baked.warnings.is_empty(), "{pack}: {:?}", baked.warnings);
    baked
}

fn item(id: &str) -> Item {
    Item::from_name(id).unwrap_or_else(|| panic!("{id}"))
}

fn one(id: &str) -> Stack {
    Stack::new(item(id), 1)
}

fn given(text: &str) -> Stack {
    voxelcraft::agent::item_argument::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn faces(baked: &Baked, b: Block, at: &dyn Fn(glam::IVec3) -> Block) -> usize {
    let mut n = 0;
    baked.blocks.model_at(b, at).expect("the pack's model").pick([0, 0, 0], |r, _| n += r.len());
    n
}

#[test]
fn joinery_rebuilds_fences_walls_and_panes_from_their_neighbours() {
    let baked = load("joinery");
    assert_eq!(baked.blocks.ids, ["cobblestone_wall", "glass_pane", "oak_fence"]);
    let fence = Block::OAK_FENCE;
    let wall = Block::COBBLESTONE_WALL;
    let pane = Block::GLASS_PANE;
    for b in [fence, wall, pane] {
        assert_ne!(baked.blocks.state[usize::from(b.0)] & STATE_DERIVED, 0, "{b:?}");
        assert_eq!(Derived::of(b).map(|d| d.combos()), Some(if b == wall { 81 } else { 16 }));
    }
    let alone = |_: glam::IVec3| Block::AIR;
    let beside = |other: Block| move |d: glam::IVec3| if d == Facing::East.offset() { other } else { Block::AIR };
    // A lone fence: its post (a foot's six faces and the shaft's five) and
    // the lamp only a fence with no rail carries.
    assert_eq!(faces(&baked, fence, &alone), 11 + 6);
    // Joined to the east: the post and one rail of five faces.
    assert_eq!(faces(&baked, fence, &beside(fence)), 11 + 5);
    assert_eq!(faces(&baked, fence, &beside(Block::STONE)), 11 + 5);
    assert_eq!(faces(&baked, fence, &beside(Block::LEAVES)), 11 + 6, "leaves join nothing");
    // A wall: its post alone (five faces and the cap's six); a low side of
    // three boxes beside another wall.
    assert_eq!(faces(&baked, wall, &alone), 11);
    assert_eq!(faces(&baked, wall, &beside(wall)), 11 + 14);
    // A pane: its mullion, and a framed sheet toward the pane beside it.
    assert_eq!(faces(&baked, pane, &alone), 6);
    assert_eq!(faces(&baked, pane, &beside(pane)), 6 + 13);
    // The lamp glows and is lit flat; the lattice is the pack's own art.
    let lamp = baked.blocks.faces.iter().filter(|f| f.emission == 15).count();
    assert_eq!(lamp, 6);
    assert!(baked.blocks.faces.iter().filter(|f| f.emission == 15).all(|f| f.flags & models::FLAG_NO_AO != 0));
    #[cfg(feature = "client")]
    {
        assert_eq!(baked.textures.len(), 2, "the lattice and the lamp");
        let cutout = baked.blocks.faces.iter().filter(|f| f.pass == models::PASS_CUTOUT && f.layer >= models::TEX);
        assert!(cutout.count() > 0, "the lattice has holes");
    }

    // Falling and piston-moved blocks take the same models.
    let _held = INSTALLED.lock().unwrap_or_else(|e| e.into_inner());
    let loose = Loose { seed: [3, 70, -4], biome: [0x91_BD59, 0x77_AB2F, 0xA0_A0A0, 0x3F_76E4], short_head: false };
    assert!(models::loose_quads(fence, &loose).is_none(), "nothing installed");
    models::install(Some(Arc::new(baked)));
    let quads = models::loose_quads(fence, &loose).expect("the fence's model");
    assert_eq!(quads.len(), 17, "a moving fence stands alone, as Java's moving block does");
    assert!(quads.iter().all(|q| q.corners.iter().all(|c| c.min_element() >= 0.0 && c.max_element() <= 1.0)));
    assert!(quads.iter().all(|q| (q.normal.length() - 1.0).abs() < 1e-4 && q.tint.is_none()));
    assert!(models::loose_quads(Block::STONE, &loose).is_none(), "stone is the game's own");
    models::install(None);
    assert!(models::loose_quads(fence, &loose).is_none());
}

#[test]
fn moving_faces_keep_the_packs_shade_direction_separate_from_their_normal() {
    let mut baked = load("joinery");
    // As if the pack had set shade_direction_override to "down" on
    // every element. Side faces still have horizontal geometric normals.
    for face in &mut baked.blocks.faces {
        face.shade = 3;
    }
    let _held = INSTALLED.lock().unwrap_or_else(|e| e.into_inner());
    models::install(Some(Arc::new(baked)));
    let loose = Loose { seed: [0; 3], biome: [0; 4], short_head: false };
    let mut sides = 0;
    models::visit_loose_quads(Block::OAK_FENCE, &loose, |q, face| {
        assert_eq!(face, 3);
        sides += usize::from(q.normal.y.abs() < 1e-5);
    })
    .unwrap();
    models::install(None);
    assert!(sides > 0);
}

#[test]
fn item_properties_reach_the_item_renderers() {
    let baked = load("item_properties");
    assert!(baked.blocks.ids.is_empty());
    let _held = INSTALLED.lock().unwrap_or_else(|e| e.into_inner());
    let apple = one("apple");
    let stick = one("stick");
    let stone = Stack::new(Item::from_block(Block::STONE), 1);
    let ground = View::new(DisplayContext::Ground, Holder::Thing);
    let hand = View::new(DisplayContext::FirstPersonRightHand, Holder::Player);
    let frame = View::new(DisplayContext::Fixed, Holder::Thing);

    // The game's own drawing first.
    assert!(!models::items_active());
    assert_eq!(models::item_kind(&apple), Kind::Own);
    assert!(!item_models::has_mesh_for(&apple) && !voxelcraft::item::drawn_3d(&stick));
    assert_eq!(voxelcraft::item::model_block(&stone), Some(Block::STONE));
    let own_apple = voxelcraft::item::stack_flat_layer(&apple);
    let own_ground = item_display::of(&stick).ground;

    let baked = Arc::new(baked);
    let models_ref = Arc::downgrade(&baked);
    models::install(Some(baked));
    assert!(models::items_active());
    models::set_scene(Scene::default());

    // `minecraft:empty` in a slot: a model with nothing in it, through the
    // mesh path every renderer takes first.
    assert_eq!(models::item_kind(&apple), Kind::Nothing);
    assert!(item_models::has_mesh_for(&apple) && voxelcraft::item::drawn_3d(&apple));
    assert!(item_models::mesh(&apple).expect("an empty mesh").quads.is_empty());
    assert!(item_models::in_hand_mesh(&apple).is_none());
    // Dropped, held or framed it is Java's apple.
    for view in [ground, hand, frame] {
        let _view = models::enter(view);
        assert_eq!(models::item_kind(&apple), Kind::Flat, "{:?}", view.context);
        assert!(!item_models::has_mesh_for(&apple));
        assert_eq!(voxelcraft::item::stack_flat_layer(&apple), own_apple);
    }

    // The wand: two sprite layers in a slot (the second tinted pink), the
    // 3D model in a hand, stretched on the ground by its own scale.
    let flat = item_models::mesh(&stick).expect("the slot's two layers");
    let layers: std::collections::BTreeSet<u16> = flat.quads.iter().map(|q| q.layer).collect();
    assert!(flat.quads.iter().any(|q| q.tint == Some([0xFF, 0x5A, 0xD2, 255])));
    // Without the client the pack's sprites aren't decoded: both are the
    // missing texture, a front and a back each.
    #[cfg(not(feature = "client"))]
    assert_eq!((layers.len(), flat.quads.len()), (1, 4));
    #[cfg(feature = "client")]
    {
        assert_eq!(layers.len(), 2);
        assert!(layers.iter().all(|&l| l >= models::TEX), "{layers:?}");
        assert!(flat.quads.len() > 4, "the pack's sprites have edges");
        assert!(layers.iter().all(|&l| models::sprite_mask(l).is_some()));
    }
    {
        let _view = models::enter(hand);
        let wand = item_models::mesh(&stick).expect("the wand");
        assert_eq!(wand.quads.len(), 18);
        assert_eq!(wand.display.first_person.scale, [0.9; 3]);
        assert_eq!(item_display::held(&stick).first_person.translation, [1.13, 3.2, 1.13]);
    }
    let pack_display = {
        let _view = models::enter(ground);
        let display = item_display::of(&stick);
        assert_eq!(display.ground.scale, [1.5, 0.5, 1.5]);
        assert_ne!(display.ground, own_ground);
        // The dropped wand stands on what its model's lowest point says.
        let wand = item_models::mesh(&stick).unwrap();
        let lowest = wand.lowest(item_display::Context::Ground);
        assert!(lowest.is_finite());
        display
    };

    // Stone is a flat sprite: no block model, the block's texture as icon.
    assert_eq!(voxelcraft::item::model_block(&stone), None);
    assert!(!voxelcraft::item::drawn_3d(&stone));
    assert_eq!(voxelcraft::item::stack_flat_layer(&stone), Some(Block::STONE.info().tex[0]));
    assert_eq!(item_display::of(&stone).gui, item_display::GENERATED.gui);

    // custom_model_data from `/give`'s component syntax.
    let emerald = voxelcraft::item::stack_flat_layer(&one("emerald"));
    assert_eq!(voxelcraft::item::stack_flat_layer(&given("diamond[custom_model_data={floats:[1f]}]")), emerald);
    let gem = given("diamond[custom_model_data={floats:[2f],colors:[16711680]}]");
    let mesh = item_models::mesh(&gem).expect("the gem's two layers");
    assert!(mesh.quads.iter().any(|q| q.tint == Some([255, 0, 0, 255])), "its first colour");
    assert!(mesh.quads.iter().any(|q| q.tint == Some([255, 255, 255, 255])), "the second's default");
    assert_eq!(models::item_kind(&one("diamond")), Kind::Flat);

    // Sixteen arrows are a quiver; fifteen are arrows.
    let arrows = |count: u8| voxelcraft::item::stack_flat_layer(&Stack { count, ..one("arrow") });
    assert_ne!(arrows(16), arrows(15));
    assert_eq!(arrows(64), arrows(16));

    // A damaged sword is tinted, through the tint every flat item takes.
    let sword = one("iron_sword");
    assert_eq!(voxelcraft::inventory::components::icon_tint(&sword), None);
    let worn = Stack { damage: 3, ..sword };
    assert_eq!(voxelcraft::inventory::components::icon_tint(&worn), Some([0xFF, 0x6A, 0x50]));
    assert_eq!(voxelcraft::item::stack_flat_layer(&worn), voxelcraft::item::stack_flat_layer(&sword));

    // The scene is what the local player's properties read.
    models::set_scene(Scene { using: Some(Using { stack: sword, used: 3, remaining: 9 }), ..Scene::default() });
    models::set_scene(Scene::default());

    // Taking the pack away gives the game's own drawing back.
    models::install(None);
    assert!(models_ref.upgrade().is_none());
    assert_eq!(pack_display.ground.scale, [1.5, 0.5, 1.5]);
    assert!(!models::items_active());
    assert_eq!(models::item_kind(&apple), Kind::Own);
    assert!(!item_models::has_mesh_for(&apple));
    assert_eq!(voxelcraft::item::model_block(&stone), Some(Block::STONE));
    assert_eq!(item_display::of(&stick).ground, own_ground);
    assert_eq!(voxelcraft::inventory::components::icon_tint(&worn), None);
}
