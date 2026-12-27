//! v1.7 Track 3: model files resolved and baked as Java 26.3 does, with
//! packs held in memory over Java's own files.

use std::collections::HashMap;

use glam::Vec3;
use serde_json::{Value, json};

use super::*;

/// Pack files by `namespace/path`, over Java's own.
#[derive(Default)]
pub(crate) struct MemoryPack(pub HashMap<String, Vec<u8>>);

impl MemoryPack {
    pub(crate) fn with(mut self, path: &str, json: Value) -> Self {
        self.0.insert(path.to_string(), json.to_string().into_bytes());
        self
    }
}

impl Files for MemoryPack {
    fn json(&self, namespace: &str, path: &str) -> Option<(Value, bool)> {
        match self.0.get(&format!("{namespace}/{path}")) {
            Some(b) => serde_json::from_slice(b).ok().map(|v| (v, true)),
            None => vanilla_json(namespace, path).map(|v| (v, false)),
        }
    }

    fn pack_bytes(&self, namespace: &str, path: &str) -> Option<Vec<u8>> {
        self.0.get(&format!("{namespace}/{path}")).cloned()
    }

    fn item_ids(&self) -> Vec<String> {
        let id = |key: &String| {
            let (namespace, path) = key.split_once('/')?;
            Some(format!("{namespace}:{}", path.strip_prefix("items/")?.strip_suffix(".json")?))
        };
        self.0.keys().filter_map(id).collect()
    }
}

/// A pack reshaping stone into a half-height slab of dirt.
pub(crate) fn stone_slab_pack() -> MemoryPack {
    MemoryPack::default().with(
        "minecraft/models/block/stone.json",
        json!({
            "parent": "minecraft:block/block",
            "textures": {"all": "minecraft:block/dirt", "side": "#all"},
            "elements": [{
                "from": [0, 0, 0], "to": [16, 8, 16],
                "faces": {
                    "down": {"texture": "#all", "cullface": "down"},
                    "up": {"texture": "#all"},
                    "north": {"texture": "#side", "cullface": "north"},
                    "south": {"texture": "#side", "cullface": "south"},
                    "west": {"texture": "#side", "cullface": "west"},
                    "east": {"texture": "#side", "cullface": "east"}
                }
            }]
        }),
    )
}

const ALL_FACES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

/// A model of one box in `texture`, every face drawn.
pub(crate) fn cuboid(from: [u8; 3], to: [u8; 3], texture: &str) -> Value {
    let faces: serde_json::Map<String, Value> =
        ALL_FACES.iter().map(|f| (f.to_string(), json!({"texture": "#t"}))).collect();
    json!({"textures": {"t": texture, "particle": texture}, "elements": [{"from": from, "to": to, "faces": faces}]})
}

/// A fence that is a thin post with a flat rail to each fence it joins.
pub(crate) fn fence_pack() -> MemoryPack {
    let arm =
        |facing: &str, y: u32| json!({"when": {facing: "true"}, "apply": {"model": "example:block/rail", "y": y}});
    MemoryPack::default()
        .with(
            "minecraft/blockstates/oak_fence.json",
            json!({"multipart": [
                {"apply": {"model": "example:block/post"}},
                arm("north", 0), arm("east", 90), arm("south", 180), arm("west", 270)
            ]}),
        )
        .with("example/models/block/post.json", cuboid([7, 0, 7], [9, 16, 9], "minecraft:block/oak_planks"))
        .with("example/models/block/rail.json", cuboid([7, 6, 0], [9, 8, 7], "minecraft:block/stone"))
}

#[test]
fn javas_files_are_embedded() {
    let v = vanilla();
    assert!(v.blockstates.len() > 1200 && v.models.len() > 4000 && v.items.len() > 1600);
    assert_eq!(v.models["block/stone"]["textures"]["all"], "minecraft:block/stone");
    assert!(vanilla_json("minecraft", "items/stick.json").is_some());
    assert!(vanilla_json("other", "items/stick.json").is_none());
}

#[test]
fn parents_and_texture_references_resolve() {
    let pack = MemoryPack::default().with(
        "minecraft/models/block/custom.json",
        json!({"parent": "block/cube_all", "textures": {"all": "#base", "base": "minecraft:block/dirt"}, "ambientocclusion": false}),
    );
    let mut r = Resolver::new(&pack);
    let m = r.resolve("minecraft:block/custom").expect("resolves");
    // `cube_all`'s `#all` references reach the child's `#base`.
    assert_eq!(m.texture("down"), Some("minecraft:block/dirt"));
    assert_eq!(m.texture("#north"), Some("minecraft:block/dirt"));
    assert!(m.has_elements(), "block/cube's elements");
    assert!(m.from_pack && !m.ambient_occlusion && !m.generated && !m.front_light);
    // `block/block`'s display.
    assert_eq!(m.transform("gui").rotation, [30.0, 225.0, 0.0]);
    assert_eq!(m.transform("gui").scale, [0.625; 3]);
    assert_eq!(m.transform("head"), DisplayTransform::NONE);
    // Java's own models: not from a pack; `item/generated` ends the chain.
    let stick = r.resolve("item/stick").unwrap();
    assert!(stick.generated && !stick.from_pack && stick.front_light && !stick.has_elements());
    assert_eq!(stick.texture("layer0"), Some("minecraft:item/stick"));
    // A missing parent, or a loop, resolves to nothing.
    let pack = MemoryPack::default()
        .with("minecraft/models/block/a.json", json!({"parent": "block/b"}))
        .with("minecraft/models/block/b.json", json!({"parent": "block/a"}))
        .with("minecraft/models/block/c.json", json!({"parent": "block/nothing"}));
    let mut r = Resolver::new(&pack);
    assert!(r.resolve("block/a").is_none());
    assert!(r.resolve("block/c").is_none());
    assert_eq!(r.warnings.len(), 2, "{:?}", r.warnings);
}

#[test]
fn broken_models_are_reported() {
    for bad in [
        json!({"elements": [{"from": [0, 0, 0], "to": [40, 1, 1], "faces": {"up": {"texture": "#a"}}}]}),
        json!({"elements": [{"from": [0, 0, 0], "to": [1, 1, 1], "faces": {}}]}),
        json!({"elements": [{"from": [0, 0, 0], "to": [1, 1, 1], "faces": {"up": {"texture": "#a", "rotation": 45}}}]}),
        json!({"elements": [{"from": [0, 0], "to": [1, 1, 1], "faces": {"up": {"texture": "#a"}}}]}),
    ] {
        let pack = MemoryPack::default().with("minecraft/models/block/bad.json", bad);
        let mut r = Resolver::new(&pack);
        assert!(r.resolve("block/bad").is_none());
        assert_eq!(r.warnings.len(), 1);
    }
}

fn quad_at(quads: &[Quad], dir: u8) -> &Quad {
    quads.iter().find(|q| q.dir == dir).unwrap()
}

/// The UV at the vertex nearest `p`.
fn uv_at(q: &Quad, p: Vec3) -> [f32; 2] {
    let k = (0..4).min_by(|&a, &b| q.pos[a].distance(p).total_cmp(&q.pos[b].distance(p))).unwrap();
    q.uv[k]
}

#[test]
fn faces_bake_as_face_bakery_bakes_them() {
    let pack = stone_slab_pack();
    let mut r = Resolver::new(&pack);
    let m = r.resolve("block/stone").unwrap();
    let quads = bake(&m, Rotation::default());
    assert_eq!(quads.len(), 6);
    // The top at half height, `FaceInfo.UP`'s order, default UVs (x, z).
    let up = quad_at(&quads, 2);
    assert_eq!(
        up.pos,
        [Vec3::new(0.0, 0.5, 0.0), Vec3::new(0.0, 0.5, 1.0), Vec3::new(1.0, 0.5, 1.0), Vec3::new(1.0, 0.5, 0.0)]
    );
    assert_eq!(up.uv, [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]);
    assert_eq!((up.cull, up.tint, up.texture.0.as_str()), (None, -1, "minecraft:block/dirt"));
    // A side's default UVs take the slab's lower half of the texture.
    let north = quad_at(&quads, 5);
    assert_eq!(uv_at(north, Vec3::new(1.0, 0.5, 0.0)), [0.0, 0.5]);
    assert_eq!(uv_at(north, Vec3::new(0.0, 0.0, 0.0)), [1.0, 1.0]);
    assert_eq!(north.cull, Some(5));

    // Turned a quarter about y (`y: 90`): north's face points east, its
    // cullface turned with it; without uvlock the top's texture turns, with
    // it the texture stays put in the world.
    let turned = bake(&m, Rotation { y: 1, ..Default::default() });
    let east = turned.iter().find(|q| q.cull == Some(0)).unwrap();
    assert_eq!(east.dir, 0);
    assert!(east.pos.iter().all(|p| p.x == 1.0));
    let up = quad_at(&turned, 2);
    assert_ne!(uv_at(up, Vec3::new(0.0, 0.5, 0.0)), [0.0, 0.0]);
    let locked = bake(&m, Rotation { y: 1, uvlock: true, ..Default::default() });
    let up = quad_at(&locked, 2);
    for p in [Vec3::new(0.0, 0.5, 0.0), Vec3::new(1.0, 0.5, 1.0), Vec3::new(1.0, 0.5, 0.0)] {
        let uv = uv_at(up, p);
        assert!((uv[0] - p.x).abs() < 1e-5 && (uv[1] - p.z).abs() < 1e-5, "{p} {uv:?}");
    }
    // `x: 180` turns the top face down.
    let flipped = bake(&m, Rotation { x: 2, ..Default::default() });
    assert!(quad_at(&flipped, 3).pos.iter().all(|p| (p.y - 0.5).abs() < 1e-6));
}

#[test]
fn element_and_face_rotations_bake() {
    let pack = MemoryPack::default().with(
        "minecraft/models/block/x.json",
        json!({
            "textures": {"t": "minecraft:block/dirt"},
            "elements": [
                {"from": [0.8, 0, 8], "to": [15.2, 16, 8],
                 "rotation": {"origin": [8, 8, 8], "axis": "y", "angle": 45, "rescale": true},
                 "shade_direction_override": "up",
                 "faces": {"north": {"texture": "#t", "uv": [0, 0, 16, 16]}}},
                {"from": [0, 0, 0], "to": [16, 16, 16],
                 "faces": {"south": {"texture": "#t", "uv": [0, 0, 8, 4], "rotation": 90, "tintindex": 0}}}
            ]
        }),
    );
    let mut r = Resolver::new(&pack);
    let m = r.resolve("block/x").unwrap();
    let q = bake(&m, Rotation::default());
    assert_eq!(q.len(), 2);
    // The turned plane spans the block's diagonal (rescaled to 1 across
    // at 45 degrees) and keeps its shade direction.
    assert!(q[0].turned && q[0].shade == Some(2));
    let span = q[0].pos[0].distance(q[0].pos[3]);
    assert!((span - 14.4 / 16.0 * std::f32::consts::SQRT_2).abs() < 1e-4, "{span}");
    assert!(!q[1].turned && q[1].dir == 4 && q[1].tint == 0);
    // A face rotation of 90 starts its UVs one corner on.
    assert_eq!(q[1].uv, [[0.0, 0.25], [0.5, 0.25], [0.5, 0.0], [0.0, 0.0]]);
}

#[test]
fn blockstates_pick_variants_and_parts() {
    let props: Vec<(&'static str, String)> = vec![("facing", "east".into()), ("half", "bottom".into())];
    let def = json!({"variants": {
        "facing=north,half=bottom": {"model": "block/a"},
        "facing=east,shape=straight,half=bottom": [{"model": "block/b", "y": 90, "uvlock": true}, {"model": "block/c", "weight": 3, "x": 180}]
    }});
    let Some(Selected::Variants(c)) = select(&def, &props) else { panic!() };
    // `shape` isn't a property the game keeps here: any value matches.
    assert_eq!(c.len(), 2);
    assert_eq!(
        c[0],
        Choice { model: "minecraft:block/b".into(), rot: Rotation { x: 0, y: 1, z: 0, uvlock: true }, weight: 1 }
    );
    assert_eq!((c[1].rot.x, c[1].weight), (2, 3));
    assert!(select(&json!({"variants": {"facing=south": {"model": "a"}}}), &props).is_none());

    let def = json!({"multipart": [
        {"apply": {"model": "block/post"}},
        {"when": {"facing": "east|west"}, "apply": {"model": "block/side"}},
        {"when": {"facing": "!east"}, "apply": {"model": "block/no"}},
        {"when": {"OR": [{"half": "top"}, {"facing": "east", "half": "bottom"}]}, "apply": {"model": "block/or"}},
        {"when": {"AND": [{"half": "bottom"}, {"facing": "north"}]}, "apply": {"model": "block/and"}},
        {"when": {"north": "true"}, "apply": {"model": "block/arm"}}
    ]});
    let Some(Selected::Multipart(parts)) = select(&def, &props) else { panic!() };
    let names: Vec<&str> = parts.iter().map(|p| p[0].model.as_str()).collect();
    assert_eq!(names, ["minecraft:block/post", "minecraft:block/side", "minecraft:block/or"]);
}

#[test]
fn blockstate_weights_must_fit_a_positive_java_int_per_list() {
    for weight in [
        json!(0),
        json!(-1),
        json!(1.5),
        json!("2"),
        json!(null),
        json!(true),
        json!(2_147_483_648u64),
        json!(4_294_967_297u64),
        json!(u64::MAX),
    ] {
        let list = json!([{"model":"block/a"}, {"model":"block/b","weight":weight}]);
        assert!(select(&json!({"variants":{"":list}}), &[]).is_none(), "{weight}");
        assert!(select(&json!({"multipart":[{"apply":list}]}), &[]).is_none(), "{weight}");
    }
    for last in [1, 2, i32::MAX] {
        let list = json!([{"model":"block/a","weight":i32::MAX}, {"model":"block/b","weight":last}]);
        assert!(select(&json!({"variants":{"":list}}), &[]).is_none());
    }
    // These three entries together would wrap a u32 accumulator.
    let overflow = json!([{"model":"a","weight":i32::MAX}, {"model":"b","weight":i32::MAX}, {"model":"c","weight":2}]);
    assert!(select(&json!({"variants":{"":overflow}}), &[]).is_none());
    assert!(select(&json!({"variants":{"":[]}}), &[]).is_none());
    // The implicit weight of one counts too.
    let too_much = json!([{"model":"a","weight":i32::MAX}, {"model":"b"}]);
    assert!(select(&json!({"variants":{"":too_much}}), &[]).is_none());
    // The local baking cap cannot hide an invalid total in the source file.
    let mut long = vec![json!({"model":"a"}); MAX_CHOICES];
    long.push(json!({"model":"b","weight":i32::MAX}));
    assert!(select(&json!({"variants":{"":long}}), &[]).is_none());
    let list = json!([{"model":"a","weight":i32::MAX - 1}, {"model":"b"}]);
    let Some(Selected::Multipart(parts)) = select(&json!({"multipart":[{"apply":list},{"apply":list}]}), &[]) else {
        panic!()
    };
    assert_eq!(parts.len(), 2);
    assert_eq!((parts[0][0].weight, parts[0][1].weight), (2_147_483_646, 1));
    // SingleVariant is an unweighted model, even with an extra weight key.
    let def = json!({"variants":{"":{"model":"a","weight":0}}});
    assert_eq!(select(&def, &[]).unwrap().choices().next().unwrap().weight, 1);
}

#[test]
fn weighted_picks_follow_javas_random() {
    let one =
        Part { total: 4, choices: (0..4).map(|i| BakedChoice { weight: 1, start: i, len: 1, ao: true }).collect() };
    let m = StateModel { multipart: false, parts: vec![one] };
    // Four equal variants pick as `variants::pick` does for stone.
    for (x, z) in [(0, 0), (5, -3), (100, 7)] {
        let mut got = Vec::new();
        m.pick([x, 64, z], |r, _| got.push(r.start));
        assert_eq!(got, [crate::mesh::variants::pick(x, 64, z, 4) as usize]);
    }
    // Weights 1 and 3: about a quarter of positions take the first.
    let w = Part {
        total: 4,
        choices: vec![
            BakedChoice { weight: 1, start: 0, len: 1, ao: true },
            BakedChoice { weight: 3, start: 1, len: 1, ao: true },
        ],
    };
    let m = StateModel { multipart: false, parts: vec![w] };
    let mut first = 0;
    for x in 0..400 {
        m.pick([x, 0, x * 7], |r, _| first += usize::from(r.start == 0));
    }
    assert!((60..140).contains(&first), "{first}");
    // A bound that isn't a power of two stays in range.
    for s in 0..200 {
        assert!(crate::mesh::variants::next_int_seeded(s, 3) < 3);
    }
}

#[test]
fn a_pack_model_takes_its_states_over() {
    let baked = bake_all(&stone_slab_pack());
    let stone = baked.blocks.model(Block::STONE).expect("stone is taken over");
    // Java's four weighted stone variants: two are the pack's slab, two
    // Java's own mirrored cube (also drawn from the model now).
    assert_eq!(stone.parts.len(), 1);
    assert_eq!(stone.parts[0].choices.len(), 4);
    // Java's double stone slab and infested stone name `block/stone` too.
    assert!(baked.blocks.ids.iter().any(|id| id == "stone"), "{:?}", baked.blocks.ids);
    assert!(baked.blocks.ids.iter().all(|id| ["stone", "stone_slab", "infested_stone"].contains(&id.as_str())));
    assert!(baked.blocks.model(Block::DIRT).is_none() && baked.blocks.model(Block::GRASS).is_none());
    let c = stone.parts[0].choices[0];
    let faces = &baked.blocks.faces[c.start as usize..(c.start + c.len) as usize];
    assert_eq!(faces.len(), 6);
    let dirt = Layers::game_layer("block/dirt", true).unwrap();
    assert!(faces.iter().all(|f| f.layer == dirt && f.flags == 0));
    let up = faces.iter().find(|f| f.dir == 2).unwrap();
    assert!(up.pos.iter().all(|p| p[1] == 2048) && up.cull == 6 && !up.on_edge());
    let down = faces.iter().find(|f| f.dir == 3).unwrap();
    assert!(down.on_edge() && down.cull == 3);
    // Stone draws opaque; the words hold each face's 12 words.
    assert!(faces.iter().all(|f| f.pass == PASS_OPAQUE));
    assert_eq!(baked.blocks.gpu_words().len(), baked.blocks.faces.len() * 12);
    // Stone's item (`items/stone.json` names `block/stone`) is a mesh now.
    let stone_item = crate::item::Item::from_block(Block::STONE);
    let stack = crate::inventory::Stack::new(stone_item, 1);
    let Shown::Mesh(mesh) = baked.items.shown(&stack, View::GUI, &Scene::default()) else { panic!("stone's item") };
    assert_eq!(mesh.quads.len(), 6);
    assert_eq!(mesh.display.gui.rotation, [30.0, 225.0, 0.0]);
    assert!(!mesh.display.front_light);

    // Without packs nothing is taken over.
    let none = bake_all(&MemoryPack::default());
    assert!(none.is_empty() && none.blocks.state.is_empty());
}

#[test]
#[cfg(feature = "client")]
fn custom_model_sprites_require_readable_metadata_and_whole_frames() {
    use crate::resource_pack::textures::{Image, Target, encode_png};
    let mut image = Image { w: 16, h: 16, px: vec![[45, 90, 136, 255]; 256] };
    image.px[14][3] = 0;
    let mut pack =
        MemoryPack::default().with("minecraft/models/block/stone.json", cuboid([0; 3], [16; 3], "demo:block/paint"));
    pack.0.insert("demo/textures/block/paint.png".into(), encode_png(&image));
    for (meta, valid) in
        [(br#"{"animation":{"width":32,"height":32}}"#.as_slice(), false), (b"{", false), (b"{}", true)]
    {
        pack.0.insert("demo/textures/block/paint.png.mcmeta".into(), meta.to_vec());
        let baked = bake_all(&pack);
        let choice = baked.blocks.model(Block::STONE).unwrap().parts[0].choices[0];
        let face = &baked.blocks.faces[choice.start as usize];
        if !valid {
            assert_eq!(face.layer, MISSING);
            assert!(baked.textures.is_empty());
            continue;
        }
        assert_ne!(face.layer, MISSING);
        assert_eq!(face.pass, PASS_CUTOUT);
        let art = baked.textures.iter().find(|o| o.target == Target::Layer(face.layer)).unwrap();
        assert_eq!(art.image, image);
        assert!(art.animation.is_none());
    }
}

#[test]
#[cfg(feature = "client")]
fn animated_model_sprites_choose_one_pass_for_the_whole_sequence() {
    use crate::resource_pack::textures::{Image, Target, encode_png};
    // Frame one is solid and plays first. Frame zero cuts a hole or
    // becomes tinted glass. Test both existing and pack-only layers.
    for (alpha, interpolate, pass) in [
        (255, false, PASS_OPAQUE),
        (0, false, PASS_CUTOUT),
        (128, false, PASS_TRANSLUCENT),
        (0, true, PASS_CUTOUT),
        (128, true, PASS_TRANSLUCENT),
    ] {
        let mut strip = Image {
            w: 64,
            h: 128,
            px: [[40, 110, 60, alpha], [120, 60, 50, 255]]
                .into_iter()
                .flat_map(|c| std::iter::repeat_n(c, 64 * 64))
                .collect(),
        };
        // One of the four texels that become the top-left pixel is
        // solid, so the resized cutout has fractional alpha.
        strip.px[0][3] = 255;
        let meta = json!({"animation":{"frames":[1,0,1],"frametime":2,"interpolate":interpolate}});
        let mut pack = MemoryPack::default()
            .with("minecraft/models/block/stone.json", cuboid([0; 3], [16; 3], "example:block/paint"))
            .with("example/textures/block/paint.png.mcmeta", meta.clone())
            .with("minecraft/textures/block/dirt.png.mcmeta", meta);
        let png = encode_png(&strip);
        pack.0.insert("example/textures/block/paint.png".into(), png.clone());
        pack.0.insert("minecraft/textures/block/dirt.png".into(), png);
        let baked = bake_all(&pack);
        let model = baked.blocks.model(Block::STONE).unwrap();
        let choice = model.parts[0].choices[0];
        let faces = &baked.blocks.faces[choice.start as usize..(choice.start + choice.len) as usize];
        assert_eq!(faces.len(), 6);
        assert!(faces.iter().all(|f| f.pass == pass));
        let art = baked.textures.iter().find(|o| o.target == Target::Layer(faces[0].layer)).unwrap();
        assert_eq!(art.coverage as u8, pass);
        assert_eq!(art.image.w, 32);
        assert_eq!(art.image.px[0], [120, 60, 50, 255]);
        let anim = art.animation.as_ref().unwrap();
        assert_eq!(anim.frames.len(), 2);
        if alpha == 0 {
            assert_eq!(anim.frames[1].px[0][3], 63);
        }
        assert_eq!(anim.ticker.sequence, [(0, 2), (1, 2), (0, 2)]);
        let mut layers = Layers::new(false);
        let (_, coverage, _) =
            layers.get(&pack, "minecraft:block/dirt", LayerTint::None, Some(&[[0., 0.], [0., 1.], [1., 1.], [1., 0.]]));
        assert_eq!(coverage.unwrap() as u8, pass);
        assert!(layers.images.is_empty());
    }
}

#[test]
#[cfg(feature = "client")]
fn separate_cutouts_keep_the_source_flame_marker_in_the_face_table() {
    use crate::resource_pack::textures::{Image, encode_png};
    use crate::world::block::tex;
    let mut sheet = Image { w: 16, h: 16, px: vec![[255; 4]; 256] };
    sheet.px[18][3] = 0;
    sheet.px[29][3] = 96;
    for (ns, sprite, original, flame) in [
        ("minecraft", "fire_0", Some(tex::FIRE_0), true),
        ("minecraft", "soul_fire_0", Some(tex::SOUL_FIRE_0), true),
        ("minecraft", "fire_1", None, true),
        ("minecraft", "soul_fire_1", None, true),
        ("demo", "fire_0", None, false),
    ] {
        let mut model = cuboid([0; 3], [16; 3], &format!("{ns}:block/{sprite}"));
        model["elements"][0]["faces"]["up"]["uv"] = json!([0, 0, 8, 16]);
        let mut pack = MemoryPack::default()
            .with("minecraft/blockstates/stone.json", json!({"variants": {"": {"model":"minecraft:block/stone"}}}))
            .with("minecraft/models/block/stone.json", model);
        pack.0.insert(format!("{ns}/textures/block/{sprite}.png"), encode_png(&sheet));
        let baked = bake_all(&pack);
        let choice = baked.blocks.model(Block::STONE).unwrap().parts[0].choices[0];
        let ids = choice.start as usize..(choice.start + choice.len) as usize;
        let face = |dir| ids.clone().find(|&i| baked.blocks.faces[i].dir == dir).unwrap();
        let top = baked.blocks.faces[face(2)];
        let base = baked.blocks.faces[face(3)];
        if let Some(expected) = original {
            assert_eq!(base.layer, expected, "{ns}:{sprite}");
        }
        assert_eq!((top.pass, base.pass), (PASS_CUTOUT, PASS_TRANSLUCENT));
        assert!(top.layer >= TEX && top.layer != base.layer);
        let words = baked.blocks.gpu_words();
        for i in ids {
            let metadata = words[12 * i + 2];
            assert_eq!(metadata & GPU_FLAME != 0, flame, "{ns}:{sprite}");
            assert_eq!((metadata >> 16) & 7, u32::from(baked.blocks.faces[i].shade));
        }
    }
}

#[test]
#[cfg(feature = "client")]
fn one_animated_sheet_can_supply_three_different_face_materials() {
    use crate::resource_pack::textures::{Image, encode_png};
    let mut model = cuboid([0; 3], [16; 3], "demo:block/panels");
    let faces = &mut model["elements"][0]["faces"];
    faces["up"]["uv"] = json!([0, 0, 4, 16]);
    faces["down"]["uv"] = json!([8, 16, 4, 0]);
    faces["east"]["uv"] = json!([8, 0, 16, 8]);
    faces["west"]["uv"] = json!([8, 8, 16, 16]);
    let mut pack = MemoryPack::default()
        .with("minecraft/models/block/stone.json", model)
        .with("demo/textures/block/panels.png.mcmeta", json!({"animation":{"interpolate":true,"frametime":4}}));
    for n in [16, 32] {
        // Solid first frame. A hole, a tinted patch and the last
        // column's last pixel in the second frame affect different UVs.
        let mut sheet = Image { w: n, h: 2 * n, px: vec![[255; 4]; n * n * 2] };
        sheet.px[n * n + n / 4][3] = 0;
        sheet.px[n * n + n / 2][3] = 96;
        sheet.px.last_mut().unwrap()[3] = 0;
        pack.0.insert("demo/textures/block/panels.png".into(), encode_png(&sheet));
        let baked = bake_all(&pack);
        let choice = baked.blocks.model(Block::STONE).unwrap().parts[0].choices[0];
        let faces = &baked.blocks.faces[choice.start as usize..(choice.start + choice.len) as usize];
        let pass = |dir| faces.iter().find(|f| f.dir == dir).unwrap().pass;
        assert_eq!(pass(2), PASS_OPAQUE);
        assert_eq!(pass(3), PASS_CUTOUT);
        assert_eq!(pass(0), PASS_TRANSLUCENT);
        assert_eq!(pass(1), PASS_CUTOUT);
        assert_eq!(pass(4), PASS_TRANSLUCENT);
        // The two binary UV regions share a cutout mip chain. The
        // translucent region must retain its original alpha.
        let layer = |dir| faces.iter().find(|f| f.dir == dir).unwrap().layer;
        assert_eq!(layer(1), layer(3));
        assert_ne!(layer(1), layer(0));
        let art = |dir| {
            baked.textures.iter().find(|t| t.target == super::super::textures::Target::Layer(layer(dir))).unwrap()
        };
        assert_eq!(art(1).coverage, Coverage::Cutout);
        assert_eq!(art(0).coverage, Coverage::Blend);
        assert_eq!(art(0).animation.as_ref().unwrap().frames[1].px[n / 2][3], 96);
        assert_eq!(art(1).animation.as_ref().unwrap().frames[1].px[n / 2][3], 0);

        // The same mixed sprite can replace a named game texture without
        // claiming any reserved slots. Simulate all slots taken by items.
        pack.0.insert("minecraft/textures/block/stone.png".into(), encode_png(&sheet));
        pack.0.insert(
            "minecraft/textures/block/stone.png.mcmeta".into(),
            pack.0["demo/textures/block/panels.png.mcmeta"].clone(),
        );
        let mut layers = Layers::new(false);
        let uv = [[0.25, 0.], [0.5, 0.], [0.5, 1.], [0.25, 1.]];
        let (stone, alpha, own) = layers.get(&pack, "minecraft:block/stone", LayerTint::None, Some(&uv));
        assert!(own && alpha == Some(Coverage::Cutout));
        let mut test_face = [BlockFace { layer: stone, pass: PASS_CUTOUT, ..faces[0] }];
        layers.next = TEX2_END;
        layers.separate_cutouts(&mut test_face);
        assert_eq!((test_face[0].layer, test_face[0].pass), (stone, PASS_TRANSLUCENT));
        assert_eq!(
            layers.get(&pack, "minecraft:block/stone", LayerTint::Constant, Some(&uv)),
            (stone, Some(Coverage::Blend), false)
        );
        assert!(layers.images.is_empty());
    }
}

#[test]
fn models_using_the_builtin_material_keep_glass_and_gel_translucent() {
    use crate::world::stone_blocks::{SLIME_BLOCK, TINTED_GLASS};
    for block in [TINTED_GLASS, SLIME_BLOCK, Block::HONEY_BLOCK] {
        assert_eq!(pass_of(block, None, false), PASS_TRANSLUCENT);
        assert_eq!(pass_of(block, Some(Coverage::Opaque), false), PASS_OPAQUE);
        assert_eq!(pass_of(block, Some(Coverage::Cutout), true), PASS_TRANSLUCENT);
    }
}

#[test]
fn a_blockstate_file_takes_its_block_over() {
    let pack = MemoryPack::default().with(
        "minecraft/blockstates/dirt.json",
        json!({"variants": {"": {"model": "minecraft:block/stone", "y": 90}}}),
    );
    let baked = bake_all(&pack);
    let dirt = baked.blocks.model(Block::DIRT).expect("dirt follows the pack's blockstate");
    assert_eq!(dirt.parts[0].choices.len(), 1);
    // Java's own stone model, Java's own stone texture.
    let stone = Layers::game_layer("block/stone", true).unwrap();
    assert!(baked.blocks.faces.iter().all(|f| f.layer == stone && f.pass == PASS_OPAQUE));
    assert!(baked.blocks.model(Block::STONE).is_none());
}

#[test]
fn item_definitions_dispatch_on_the_stack() {
    let pack = MemoryPack::default()
        .with(
            "minecraft/items/apple.json",
            json!({"model": {"type": "minecraft:range_dispatch", "property": "minecraft:count", "normalize": false,
                "entries": [{"threshold": 2, "model": {"type": "minecraft:model", "model": "minecraft:item/golden_apple"}}],
                "fallback": {"type": "minecraft:model", "model": "minecraft:item/apple"}}}),
        )
        .with(
            "minecraft/items/iron_sword.json",
            json!({"model": {"type": "minecraft:condition", "property": "minecraft:damaged",
                "on_true": {"type": "minecraft:model", "model": "minecraft:item/stick"},
                "on_false": {"type": "minecraft:select", "property": "minecraft:display_context",
                    "cases": [{"when": ["gui", "fixed"], "model": {"type": "minecraft:model", "model": "minecraft:item/iron_sword"}}],
                    "fallback": {"type": "minecraft:special", "model": {}}}}}),
        )
        .with(
            "minecraft/models/item/stick.json",
            json!({"textures": {"t": "minecraft:item/stick"}, "gui_light": "front",
                "elements": [{"from": [7, 0, 7], "to": [9, 16, 9], "faces": {"north": {"texture": "#t"}}}],
                "display": {"gui": {"scale": [2, 2, 2]}}}),
        );
    let baked = bake_all(&pack);
    let item = |id: &str, english: &str| crate::java_registry::item(id, english).unwrap();
    let scene = Scene::default();
    let flat = |s: crate::inventory::Stack| match baked.items.shown(&s, View::GUI, &scene) {
        Shown::Flat { layer, .. } => Some(layer),
        _ => None,
    };
    let apple = item("apple", "Apple");
    let golden = item("golden_apple", "Golden Apple");
    let one = crate::inventory::Stack::new(apple, 1);
    let three = crate::inventory::Stack::new(apple, 3);
    assert_eq!(flat(one), apple.icon_layer());
    assert_eq!(flat(three), golden.icon_layer());
    // The sword: its icon when whole, the pack's stick mesh when damaged.
    let sword = item("iron_sword", "Iron Sword");
    let whole = crate::inventory::Stack::new(sword, 1);
    assert_eq!(flat(whole), sword.icon_layer());
    let worn = crate::inventory::Stack { damage: 5, ..whole };
    let Shown::Mesh(m) = baked.items.shown(&worn, View::GUI, &scene) else { panic!("damaged sword") };
    assert_eq!(m.quads.len(), 1);
    assert_eq!(m.display.gui.scale, [2.0; 3]);
    assert!(m.display.front_light);
    // v1.8 Track 3: the definition is read where the stack is drawn. On
    // the ground the whole sword reaches the `special` fallback, which the
    // game draws itself.
    let ground = View::new(DisplayContext::Ground, Holder::Thing);
    assert_eq!(baked.items.kind(&whole, ground, &scene), Kind::Own);
    assert_eq!(baked.items.kind(&worn, ground, &scene), Kind::Mesh);
    // The stick itself (its model is the pack's) is taken over too.
    let stick = crate::inventory::Stack::new(item("stick", "Stick"), 1);
    assert_eq!(baked.items.kind(&stick, View::GUI, &scene), Kind::Mesh);
    // An item no pack touches isn't.
    let diamond = crate::inventory::Stack::new(item("diamond", "Diamond"), 1);
    assert_eq!(baked.items.kind(&diamond, View::GUI, &scene), Kind::Own);
}

#[test]
fn installing_nothing_leaves_the_games_models() {
    install(Some(Arc::new(Baked::default())));
    assert!(installed().is_none());
    let stack = crate::inventory::Stack::new(crate::item::Item::from_block(Block::STONE), 1);
    assert!(item_flat(&stack).is_none() && item_mesh_for(&stack).is_none());
    assert_eq!(item_kind(&stack), Kind::Own);
    assert!(!items_active());
}

/// v1.14: a pack with Java's own files for the blocks that gained states, and
/// no textures, looks as the game does: each face has the layer the game draws
/// it with.
#[test]
fn javas_own_models_draw_the_new_states_with_the_games_layers() {
    use crate::world::block::tex;
    use crate::world::{biome_plants::t as plants, lids, overworld_blocks::t as ob, turned_blocks::t};
    let mut pack = MemoryPack::default();
    for id in ["barrel", "deepslate", "muddy_mangrove_roots", "pink_petals", "wildflowers", "leaf_litter"] {
        let file = format!("blockstates/{id}.json");
        let java = vanilla_json("minecraft", &file).unwrap();
        pack = pack.with(&format!("minecraft/{file}"), java);
    }
    let baked = bake_all(&pack);
    let layers = |text: &str| {
        let b =
            crate::commands::blocks::BlockArg::parse(&mut crate::commands::reader::Reader::new(text, &[])).unwrap().0;
        let model = baked.blocks.model(b).unwrap_or_else(|| panic!("{text}"));
        let c = model.parts[0].choices[0];
        let faces = &baked.blocks.faces[c.start as usize..(c.start + c.len) as usize];
        faces.iter().map(|f| f.layer).collect::<std::collections::BTreeSet<_>>()
    };
    let barrel = tex::VILLAGE + 9;
    for facing in ["north", "east", "south", "west", "up", "down"] {
        let shut = layers(&format!("barrel[facing={facing},open=false]"));
        assert_eq!(shut, [barrel, barrel + 1, barrel + 2].into(), "{facing}");
        let open = layers(&format!("barrel[facing={facing},open=true]"));
        assert_eq!(open, [barrel, barrel + 1, lids::BARREL_OPEN_TEX].into(), "{facing}");
    }
    for axis in ["x", "y", "z"] {
        assert_eq!(layers(&format!("deepslate[axis={axis}]")), [tex::DEEPSLATE, t::DEEPSLATE_TOP].into());
        let roots = layers(&format!("muddy_mangrove_roots[axis={axis}]"));
        assert_eq!(roots, [ob::MUDDY_ROOTS_SIDE, ob::MUDDY_ROOTS_TOP].into());
    }
    for amount in 1..=4 {
        let pink = layers(&format!("pink_petals[flower_amount={amount}]"));
        assert_eq!(pink, [ob::PINK_PETALS, t::PINK_PETALS_STEM].into());
        let wild = layers(&format!("wildflowers[flower_amount={amount}]"));
        assert_eq!(wild, [plants::WILDFLOWERS + 3, t::WILDFLOWERS_STEM].into());
        assert_eq!(layers(&format!("leaf_litter[segment_amount={amount}]")), [plants::LEAF_LITTER + 3].into());
    }
}
