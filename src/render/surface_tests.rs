//! Opt-in GPU integration coverage. Run this single test under Xvfb with
//! Vulkan (Mesa lavapipe in Boat). A process can own only one event loop.
//! The reduced profile requests real low limits on the same adapter.
use super::*;
use voxelcraft::resource_pack::textures::{Image, Override, Target};
use winit::{dpi::PhysicalSize, event_loop::EventLoop, platform::x11::EventLoopBuilderExtX11};

mod outlines;

pub(super) fn scene() -> FrameParams {
    FrameParams {
        viewer: crate::entity::PlayerId::HOST,
        mob_counts: [0; 2],
        flat: false,
        camera: DVec3::new(16., 16., 20.),
        coverage: Default::default(),
        forward: Vec3::NEG_Z,
        view_effect: Mat4::IDENTITY,
        fov_y: 70f32.to_radians(),
        sky_color: [0.15, 0.3, 0.6],
        fog_color: [0.15, 0.3, 0.6],
        fog_start: 200.,
        fog_end: 400.,
        fog_render: [380., 400.],
        sky_end: 400.,
        cloud_end: 400.,
        sky_occluder: None,
        improved_fog: true,
        sunrise: [0.; 4],
        sky_light_color: [1.; 3],
        clouds: None,
        cloud_color: [1.; 4],
        daylight: 1.,
        zenith_color: [0.1, 0.2, 0.4],
        dimension: crate::world::terrain::Dimension::Overworld,
        enhanced_graphics: true,
        sun_shadows: Quality::Medium,
        reflections: Quality::Medium,
        edge_smoothing: false,
        effects: Effects::default(),
        render_scale: 1.0,
        look: Default::default(),
        entity_shadows: true,
        sun_dir: Vec3::new(0.5, 1., 0.25).normalize(),
        time: 0.,
        highlight: None,
        hand: None,
        cracks: Vec::new(),
        block_models: Vec::new(),
        signs: Vec::new(),
        ui: Vec::new(),
        portrait: None,
        rain: 0.,
        night_vision: 0.,
        medium: voxelcraft::atmosphere::Medium::Air,
        darkness: Default::default(),
        lightmap: Default::default(),
        blur: 0,
        ui_under_blur: 0,
        spectator_effect: None,
    }
}

/// Flat land underneath a sky chosen separately from the generator.
pub(super) fn custom_sky(skybox: &str, moon: f32, phase: &str) -> FrameParams {
    custom_frame(
        skybox,
        "default",
        serde_json::json!({
            "visual/sky_color":"#102030", "visual/fog_color":"#102030",
            "visual/sun_angle":180, "visual/moon_angle":moon,"visual/moon_phase":phase,
            "visual/star_brightness":0
        }),
    )
}

fn custom_frame(skybox: &str, cardinal: &str, attributes: serde_json::Value) -> FrameParams {
    use crate::world::{custom_dimension::Registry, world_type::WorldKind};
    use serde_json::json;
    use voxelcraft::atmosphere::{celestials, linear};
    let level = json!({"look:sky":{
        "type":{
            "min_y":-64,"height":384,"logical_height":384,
            "has_ceiling":false,"has_skylight":true,"has_ender_dragon_fight":false,
            "coordinate_scale":1,"ambient_light":0,"infiniburn":"#minecraft:infiniburn_overworld",
            "monster_spawn_light_level":7,"monster_spawn_block_light_limit":0,
            "skybox":skybox,"cardinal_light":cardinal,"attributes":attributes
        },
        "generator":WorldKind::Flat(Default::default()).to_json()
    }});
    let d = Registry::from_text(&level.to_string()).unwrap().custom()[0];
    let mut p = scene();
    let sky = celestials(d, 6000, 0, Default::default());
    p.flat = true;
    p.dimension = d;
    p.lightmap.celestials = Some(sky);
    p.sun_dir = Vec3::from_array(sky.sun);
    p.forward = Vec3::new(1.0, 1.0, 0.0).normalize();
    p.zenith_color = linear(d.visuals().sky_color);
    p.fog_color = linear(d.visuals().fog_color);
    p.sky_color = p.fog_color.map(f64::from);
    p.effects = Effects::all(Quality::Off);
    p.enhanced_graphics = false;
    p
}

/// Only the moon or the skybox changes between these views. In particular
/// the stationary sun never points at the camera, even through midnight.
fn custom_sky_pixels(r: &mut Renderer) {
    for detailed in [false, true] {
        let mut center = |skybox, moon, phase| {
            let mut p = custom_sky(skybox, moon, phase);
            p.enhanced_graphics = detailed;
            p.effects.sky = detailed;
            pixel(&capture(r, &p), 192, 96, 54)
        };
        let full = center("overworld", 315.0, "full_moon");
        let shifted = center("overworld", 45.0, "full_moon");
        let new = center("overworld", 315.0, "new_moon");
        let none = center("none", 315.0, "full_moon");
        let end = center("end", 315.0, "full_moon");
        for dark in [shifted, new, none, end] {
            assert!(full[2].saturating_sub(dark[2]) > 60, "detailed={detailed} full={full:?} dark={dark:?}");
        }

        let mut below = custom_sky("overworld", 225.0, "full_moon");
        below.forward = Vec3::new(1.0, -1.0, 0.0).normalize();
        below.enhanced_graphics = detailed;
        below.effects.sky = detailed;
        below.sky_occluder = None;
        let visible = pixel(&capture(r, &below), 192, 96, 54);
        below.sky_occluder = Some([0.0, -5.0]);
        let hidden = pixel(&capture(r, &below), 192, 96, 54);
        assert!(visible[2].saturating_sub(hidden[2]) > 60, "detailed={detailed} visible={visible:?} hidden={hidden:?}");
    }
}

/// A stone ceiling with no sky light. Only the selected light and the
/// shade on its downward-facing side can affect the centre sample.
fn ceiling(light: u8) -> MeshData {
    let mut mesh = MeshData::default();
    mesh.quads.push([
        8 | 19 << 6 | 5 << 12 | 3 << 18 | 15 << 21 | 15 << 26,
        u32::from(tex::STONE) | 0xff00,
        u32::from_le_bytes([light << 4; 4]),
        0,
    ]);
    mesh.face_quads[OPAQUE][group(OPAQUE, 3)] = 1;
    mesh
}

fn custom_light_pixels(r: &mut Renderer) {
    use serde_json::json;
    let sample = |r: &mut Renderer, cardinal, attributes, vision, light| {
        let mut p = custom_frame("none", cardinal, attributes);
        p.forward = Vec3::new(0., 0.52, -1.).normalize();
        p.night_vision = vision;
        // Each inline definition has its own terrain store.
        r.select_terrain(p.dimension);
        r.upload_mesh(IVec3::ZERO, ceiling(light));
        pixel(&capture(r, &p), 192, 96, 54)
    };
    let white = json!({"visual/ambient_light_color":"#ffffff"});
    let default = sample(r, "default", white.clone(), 0.0, 0);
    let nether = sample(r, "nether", white, 0.0, 0);
    assert!(nether[0].saturating_sub(default[0]) > 5, "default={default:?} nether={nether:?}");
    let red = sample(r, "default", json!({"visual/ambient_light_color":"#ff0000"}), 0.0, 0);
    let green = sample(r, "default", json!({"visual/night_vision_color":"#00ff00"}), 1.0, 0);
    let blue = sample(r, "default", json!({"visual/block_light_tint":"#0000ff"}), 0.0, 7);
    for (channel, pixel) in [red, green, blue].into_iter().enumerate() {
        for c in 0..3 {
            if c != channel {
                assert!(pixel[channel].saturating_sub(pixel[c]) > 5, "channel={channel} pixel={pixel:?}");
            }
        }
    }
    r.clear_world();
}

/// One white underside, four views. Only the two inline types take the
/// selected level light. Even in the Nether the built-in look stays put.
fn custom_model_light_pixels(r: &mut Renderer) {
    use crate::entity::{Mob, MobKind, model};
    use crate::world::{block::Block, terrain::Dimension};
    use model::skins;
    use voxelcraft::atmosphere::encode;

    let white =
        |target, [w, h]: [usize; 2]| Override::still(target, String::new(), Image { w, h, px: vec![[255; 4]; w * h] });
    r.set_pack_textures(
        &[
            white(Target::Layer(tex::STONE), [16, 16]),
            white(Target::Layer(tex::POPPY), [16, 16]),
            white(Target::Entity(skins::COW), skins::size(skins::COW)),
        ],
        0,
    );
    let frame = |cardinal| custom_frame("none", cardinal, serde_json::json!({"visual/ambient_light_color":"#ffffff"}));
    let mut views = [frame("default"), frame("nether"), scene(), scene()];
    views[3].dimension = Dimension::Nether;
    let forward = Vec3::new(0., 0.8, -1.).normalize();
    let camera = views[0].camera;
    for p in &mut views {
        p.enhanced_graphics = false;
        p.effects = Effects::all(Quality::Off);
        p.forward = forward;
    }
    let check = |r: &mut Renderer, views: &[FrameParams; 4], name: &str, shades: [f32; 4]| {
        let rects = Viewport::split(r.size(), 4, false);
        r.request_readback();
        let mut frame = r.begin_frame().unwrap();
        for (p, &vp) in views.iter().zip(&rects) {
            r.draw_view(&mut frame, p, vp, None);
        }
        r.end_frame(frame);
        let (width, _, rgba) = r.take_readback().unwrap();
        for (i, (vp, shade)) in rects.iter().zip(shades).enumerate() {
            let x = vp.x + vp.width / 2;
            let y = vp.y + vp.height / 2;
            let got = pixel(&rgba, width as usize, x as usize, y as usize);
            let want = (encode([shade; 3])[0] * 255.).round() as u8;
            assert!(got[..3].iter().all(|c| c.abs_diff(want) <= 2), "{name} view {i}: {got:?}, expected {want}");
        }
    };
    let at = Vec3::new(-0.5, 2., -3.);
    let display = block_model::placed_model(&model::PlacedBlock {
        block: Block::STONE,
        transform: Mat4::from_translation(at),
        sky_light: 1.,
        block_light: 1.,
        overlay: model::Overlay::None,
    });
    let moving = BlockModel { transform: None, min: camera + at.as_dvec3(), ..display };
    let item = BlockModel { loose: None, ..display };
    let cardinal = [0.5, 0.9, 0.55, 0.55];
    let diffuse = [0.4, 0.4 + 0.6 / 1.53f32.sqrt(), 0.55, 0.55];
    for p in &views {
        r.select_terrain(p.dimension);
        r.upload_mesh(IVec3::ZERO, ceiling(15));
    }
    check(r, &views, "terrain", cardinal);
    r.clear_world();
    for (name, model, shades) in
        [("moving", moving, cardinal), ("display", display, diffuse), ("item", item, [0.55; 4])]
    {
        for p in &mut views {
            p.block_models = vec![model];
        }
        check(r, &views, name, shades);
    }
    // +Z tilted halfway toward +Y. Both diffuse lights reach the face
    // in default, only the first reaches it in nether. Cardinal samples
    // alone cannot tell which of the two lights changed slope.
    let tilt = Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_4);
    let turn = tilt * Mat4::from_translation(Vec3::new(-0.5, -0.5, -3.));
    for p in &mut views {
        p.forward = tilt.transform_vector3(Vec3::NEG_Z);
        p.block_models = vec![BlockModel { transform: Some(turn), ..display }];
    }
    check(r, &views, "tilted display", [1., 0.4 + 0.6 * 0.3 / 3.06f32.sqrt(), 0.84, 0.84]);
    let plant = BlockModel { block: Block::POPPY, min: DVec3::new(16., 16., 17.), ..moving };
    for p in &mut views {
        p.forward = Vec3::new(0.5, 0.5, -2.5).normalize();
        p.block_models = vec![plant];
    }
    let up = [1., 0.9, 0.9, 0.9];
    check(r, &views, "moving plant", up);
    for p in &mut views {
        p.block_models.clear();
    }
    for p in &views {
        let mut cross = MeshData::default();
        for face in [6, 7] {
            cross.quads.push([16 | 16 << 6 | 17 << 12 | face << 18, u32::from(tex::POPPY) | 0xff00, u32::MAX, 0]);
        }
        cross.face_quads[CROSS][group(CROSS, 0)] = 2;
        r.select_terrain(p.dimension);
        r.upload_mesh(IVec3::ZERO, cross);
    }
    check(r, &views, "planted", up);
    r.clear_world();
    // A face that looks south but asks for each of the six shades in
    // turn. Recomputing the nearest axis would lose that override.
    let corners = [[-0.5, -0.5, 0.], [0.5, -0.5, 0.], [0.5, 0.5, 0.], [-0.5, 0.5, 0.]];
    for p in &mut views {
        p.forward = Vec3::NEG_Z;
        p.signs.push(signs::SignModel {
            cell: camera.as_ivec3() - IVec3::Z * 3,
            faces: vec![voxelcraft::mesh::JavaItemFace {
                corners,
                normal: [0., 0., 1.],
                layer: tex::STONE,
                uv: [[0.; 2]; 4],
                shade: 3,
            }],
            sky_light: 1.,
            block_light: 1.,
        });
    }
    for (face, expected) in [
        [0.6, 0.6, 0.8, 0.8],
        [0.6, 0.6, 0.8, 0.8],
        [1., 0.9, 1., 1.],
        cardinal,
        [0.8, 0.8, 0.68, 0.68],
        [0.8, 0.8, 0.68, 0.68],
    ]
    .into_iter()
    .enumerate()
    {
        for p in &mut views {
            p.signs[0].faces[0].shade = face;
        }
        check(r, &views, "sign", expected);
    }
    for p in &mut views {
        p.signs.clear();
    }
    // The same south-facing picture with different materials. A sprite
    // can use the camera's up vector even on the blended path.
    const BLENDED: u8 = 12;
    let south = 0.4 + 0.6 * 0.7 / 1.53f32.sqrt();
    for (name, torch, shades) in [
        ("ink", [255, 0, 0, 0], [1.; 4]),
        ("plain", [255, 0, 0, 1], [south, south, 1., 1.]),
        ("shaded blend", [255, BLENDED, 0, 1], [south, south, 1., 1.]),
        ("wind", [255, BLENDED, 3, 0], [1.; 4]),
        ("orb", [255, BLENDED, 0, 255], [1., diffuse[1], 1., 1.]),
        ("camera up", [255, skins::SKIN_MATERIAL, 0, 255], [1., diffuse[1], 1., 1.]),
    ] {
        let mut mesh = model::EntityMesh::default();
        let blended = torch[1] == BLENDED;
        let verts: &mut Vec<_> = if blended { mesh.translucent_mut() } else { &mut mesh };
        verts.extend([0, 1, 2, 2, 3, 0].map(|i| model::EntityVertex {
            pos: [corners[i][0], corners[i][1], -3.],
            uv: skins::ORIGINS[usize::from(skins::COW)].map(|c| f32::from(c) + 1.),
            color: [255, 255, 255, if blended { 255 } else { 0 }],
            light: [255, 255, 0, 0],
            torch,
        }));
        r.set_entities(&mesh, None);
        check(r, &views, name, shades);
    }
    for p in &mut views {
        p.forward = forward;
    }
    let mut cow = Mob::new(MobKind::Cow, camera + DVec3::new(0., 1.25, -2.5), 0.);
    cow.block_light = 1.;
    for (name, mut mesh) in [("instanced", model::EntityMesh::default()), ("flat", model::EntityMesh::flat())] {
        model::build(std::slice::from_ref(&cow), camera, forward, 64., 1., &mut mesh);
        assert_eq!(mesh.skinned().is_empty(), name == "flat");
        r.set_entities(&mesh, None);
        check(r, &views, name, diffuse);
    }
    r.set_pack_textures(&[], 0);
    r.clear_world();
}

#[test]
fn aerial_haze_is_limited_to_high_clear_enhanced_views() {
    use crate::world::terrain::{Dimension, SEA_LEVEL};
    use voxelcraft::atmosphere::Medium;
    let mut p = scene();
    p.fog_render = [144., 160.];
    for (height, haze) in [(0., 0.), (32., 0.), (64., 0.5), (96., 1.), (127., 1.)] {
        p.camera.y = f64::from(SEA_LEVEL) + height;
        assert_eq!(horizon::aerial_haze(&p), haze);
    }
    for medium in [Medium::Water, Medium::Lava, Medium::PowderSnow] {
        p.medium = medium;
        assert_eq!(horizon::aerial_haze(&p), 0.);
    }
    p.medium = Medium::Air;
    for dim in [Dimension::Nether, Dimension::End] {
        p.dimension = dim;
        assert_eq!(horizon::aerial_haze(&p), 0.);
    }
    p.dimension = Dimension::Overworld;
    p.improved_fog = false;
    assert_eq!(horizon::aerial_haze(&p), 0.);
    p.improved_fog = true;
    p.enhanced_graphics = false;
    assert_eq!(horizon::aerial_haze(&p), 0.);
    p.enhanced_graphics = true;
    p.fog_end = 5.;
    assert_eq!(horizon::aerial_haze(&p), 0.);
}

fn capture(r: &mut Renderer, p: &FrameParams) -> Vec<u8> {
    r.request_readback();
    assert!(r.render(p));
    let (w, h, rgba) = r.take_readback().expect("copyable RGBA frame");
    assert_eq!((w, h), r.size());
    assert_eq!(rgba.len(), (w * h * 4) as usize);
    rgba
}

fn pixel(rgba: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
    rgba.as_chunks::<4>().0[y * width + x]
}

/// Probe both ends of each page, including non-power-of-two seams.
/// Compare the offscreen image with the actual colour conversion pass.
fn profiles(r: &mut Renderer, seam: u16) {
    let mut p = scene();
    let mut ui = ui::Ui::with_scale(192., 108., 1.);
    ui.rect(0., 0., 192., 108., [0.25, 0.35, 0.45, 1.]);
    let probes = [
        (seam - 1, [203, 27, 9, 255]),
        (seam, [35, 191, 48, 255]),
        (tex::COUNT as u16 - 1, [119, 62, 222, 255]),
        (tex::item_layer(seam - 1), [86, 118, 219, 255]),
        (tex::item_layer(seam), [197, 180, 44, 255]),
        (tex::item_layer(textures::item_layers() as u16 - 1), [23, 134, 128, 255]),
    ];
    for (i, (layer, _)) in probes.iter().enumerate() {
        ui.icon(i as f32 * 32., 4., 24., *layer, ui::WHITE);
    }
    p.ui = ui.verts;
    let initial = capture(r, &p);
    for side in [16, 32] {
        let overrides = probes.map(|(layer, colour)| {
            Override::still(
                Target::Layer(layer),
                "file/surface-test".into(),
                Image { w: side, h: side, px: vec![colour; side * side] },
            )
        });
        r.set_pack_textures(&overrides, 0);
        let rgba = capture(r, &p);
        for (i, (layer, expected)) in probes.iter().enumerate() {
            let got = pixel(&rgba, 192, i * 32 + 12, 16);
            assert!(
                got.iter().zip(expected).all(|(a, b)| a.abs_diff(*b) <= 1),
                "{side}px layer {layer}: {got:?} expected {expected:?}"
            );
        }
    }
    r.set_pack_textures(&[], 0);
    assert_eq!(capture(r, &p), initial, "restoring the pack must restore every layer");
    // Force a surface that cannot be read directly. The world icon must
    // still be taken before UI and the presentation pass must run once.
    r.config.usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
    pollster::block_on(presentation::configure(&r.surface, &r.device, &r.config)).unwrap();
    r.request_icon();
    let rgba = capture(r, &p);
    assert_eq!(r.stats.presentation_draws, 1);
    assert_eq!(rgba, initial);
    r.wait_idle();
    let (icon, side) = r.poll_icon().unwrap().unwrap();
    assert_eq!(side, 108);
    assert_ne!(pixel(&icon, 108, 54, 54), pixel(&rgba, 192, 96, 54));
    r.force_offscreen = true;
    let mut sky = scene();
    let sky_pixels = capture(r, &sky);
    for y in 0..108 {
        let left = (y * 192 + 42) * 4;
        assert_eq!(&icon[y * 432..(y + 1) * 432], &sky_pixels[left..left + 432]);
    }
    sky.ui = p.ui;
    assert_eq!(capture(r, &sky), initial);
    assert_eq!(r.stats.presentation_draws, 0);
    let src = r.offscreen.as_ref().unwrap();
    for format in [wgpu::TextureFormat::Bgra8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb] {
        let dest = r.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test window"),
            size: src.size(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let mut rec = Recording::new(&r.device, None, 0);
        presentation::Presenter::new(&r.device, format).draw(
            &r.device,
            &src.create_view(&Default::default()),
            &dest,
            &mut rec,
        );
        r.queue.submit([rec.finish(&mut RenderStats::default(), None)]);
        let (_, _, displayed) = r.read_target(&dest).unwrap();
        assert!(displayed.iter().zip(&rgba).all(|(a, b)| a.abs_diff(*b) <= 1), "conversion to {format:?}");
    }
    r.force_offscreen = false;
    assert!(r.render(&sky));
    assert!(r.offscreen.is_none());
}

/// At 948 layers, the first eight arm tiles and the last eight live
/// on different pages. Only the first page gets a large replacement.
fn sparse_pages(r: &mut Renderer) {
    use voxelcraft::entity::player_model::{SKIN_TILES, SKIN_TILES_END};
    let mut p = scene();
    let mut ui = ui::Ui::with_scale(192., 108., 1.);
    for layer in SKIN_TILES..SKIN_TILES_END {
        let i = (layer - SKIN_TILES) as f32;
        ui.icon((i % 8.) * 22., (i / 8.).floor() * 22., 16., layer, ui::WHITE);
    }
    p.ui = ui.verts;
    let original = capture(r, &p);
    let tint = voxelcraft::content::grass_items::default_colour();
    let layer = SKIN_TILES - 1;
    let replacement = Override::still(
        Target::Layer(layer),
        "file/sparse".into(),
        Image { w: 32, h: 32, px: vec![[41, 9, 36, 255]; 1024] },
    );
    let base = r.block_textures.bytes();
    assert_eq!(base, u64::from(tex::COUNT + textures::item_layers()) * 1364);
    r.set_pack_textures(std::slice::from_ref(&replacement), tint);
    let (page, _) = r.block_textures.layer(layer).unwrap();
    let enlarged = r.block_textures.bytes();
    assert_eq!(enlarged - base, u64::from(page.depth_or_array_layers()) * 4096);
    assert_eq!(r.block_textures.side(tex::item_layer(0)), 16);
    assert_eq!(r.block_textures.side(SKIN_TILES), 32);
    if r.device.limits().max_texture_array_layers == 948 {
        assert_eq!(r.block_textures.side(SKIN_TILES + 8), 16);
    }
    eprintln!("One large override: {base} -> {enlarged} RGBA bytes");
    let colour = [77, 201, 58, 255];
    let custom = voxelcraft::entity::player_skin::SkinImage::from_rgba(64, 64, &colour.repeat(4096)).unwrap();
    r.set_hand_skin(Some(&custom));
    let arms = capture(r, &p);
    for i in 0..16 {
        let px = pixel(&arms, 192, i % 8 * 22 + 8, i / 8 * 22 + 8);
        assert!(px.iter().zip(colour).all(|(a, b)| a.abs_diff(b) <= 1), "skin tile {i} {px:?}");
    }
    // Change two bindings before submitting any of the writes.
    r.set_pack_textures(&[], tint);
    r.set_pack_textures(&[replacement], tint);
    r.set_hand_skin(Some(&custom));
    assert_eq!(capture(r, &p), arms);
    r.set_pack_textures(&[], tint);
    r.set_hand_skin(None);
    assert_eq!(capture(r, &p), original);
    assert_eq!(r.block_textures.bytes(), base);
}

/// Mirror the mesher's pass-specific direction order for synthetic quads.
fn group(pass: usize, face: usize) -> usize {
    FACE_ORDER[pass].iter().position(|&f| f == face).unwrap()
}

fn glass() -> MeshData {
    let mut mesh = MeshData::default();
    // Only the adjacent stone casts. Keep it clear of the centre pixel
    // so that the glass has to be drawn in order to change that pixel.
    mesh.quads.push([11 | 15 << 6 | 14 << 12 | 4 << 18, u32::from(tex::STONE) | 0xff00, u32::MAX, 0]);
    mesh.face_quads[OPAQUE][group(OPAQUE, 4)] = 1;
    // Four-block, sunlit +Z square.
    let layer = u32::from(tex::STAINED_GLASS + 14);
    mesh.quads.push([
        14 | 14 << 6 | 14 << 12 | 4 << 18 | 3 << 21 | 3 << 26,
        layer & 255 | 0xff00 | (layer >> 8 & 15) << 21 | (layer >> 12 & 1) << 29,
        u32::MAX,
        0,
    ]);
    mesh.face_quads[TRANSLUCENT][group(TRANSLUCENT, 4)] = 1;
    mesh
}

fn scene_changes(r: &mut Renderer) {
    let mut p = scene();
    let empty = capture(r, &p);
    r.upload_mesh(IVec3::ZERO, glass());
    let first = capture(r, &p);
    assert_ne!(pixel(&empty, 192, 96, 54), pixel(&first, 192, 96, 54));
    assert_eq!(r.stats.sorted_faces, 1);
    assert_eq!(r.stats.shadow_refreshes, usize::from(r.sun_supported));
    assert_eq!(r.stats.blend_bytes, 32);
    assert_eq!(capture(r, &p), first);
    assert_eq!(r.stats.blend_cache_hits, 1);
    assert_eq!(r.stats.blend_bytes, 0);
    assert_eq!(r.stats.shadow_hits, usize::from(r.sun_supported));
    let mut opaque = glass();
    opaque.quads.truncate(1);
    opaque.face_quads[TRANSLUCENT][group(TRANSLUCENT, 4)] = 0;
    r.upload_mesh(IVec3::NEG_Z, opaque);
    assert!(r.render(&p));
    assert_eq!((r.stats.visible, r.stats.blend_cache_hits, r.stats.blend_bytes), (2, 1, 0));
    r.remove_mesh(IVec3::NEG_Z);
    assert_eq!(capture(r, &p), first);
    assert_eq!(r.stats.blend_cache_hits, 1);
    p.forward = Vec3::new(0.04, 0., -1.).normalize();
    assert!(r.render(&p));
    assert_eq!(r.stats.shadow_hits, usize::from(r.sun_supported));
    assert_eq!(r.stats.blend_cache_hits, 0);
    r.remove_mesh(IVec3::ZERO);
    p.forward = Vec3::NEG_Z;
    assert_eq!(capture(r, &p), empty);
    assert_eq!(r.stats.sorted_faces, 0);
    r.upload_mesh(IVec3::ZERO, glass());
    assert_eq!(capture(r, &p), first);
    assert_eq!(r.stats.shadow_refreshes, usize::from(r.sun_supported));
    p.rain = 1.;
    assert!(r.render(&p));
    assert_eq!(r.stats.shadow_bytes, 0);
}

/// Put a baked face behind the eye. Only its shadow can reach the ground
/// in view. The ordinary control uses exactly the same private layer.
fn private_flame_layer(r: &mut Renderer, p: &FrameParams, ground: fn(u8) -> MeshData) {
    use voxelcraft::resource_pack::models::{GPU_FLAME, TEX};
    let art = Override {
        target: Target::Layer(TEX),
        pack: "private cutout".into(),
        image: Image { w: 16, h: 16, px: vec![[255, 70, 0, 255]; 256] },
        coverage: crate::mesh::material::Coverage::Cutout,
        animation: None,
    };
    r.set_pack_textures(&[art], 0);
    let first = (crate::mesh::java_face_words().len() / 12) as u32;
    // A 2 by 1 south face in 1/4096 block units, sampling the centre.
    let words = [[0, 0], [8192, 0], [8192, 4096], [0, 4096]].map(|[x, y]| [x | y << 16, 2048 << 16, 2048 | 4 << 16]);
    let mut faces = words.as_flattened().repeat(2);
    faces[12 + 2] |= GPU_FLAME;
    r.set_pack_faces(&faces);
    let layer = u32::from(TEX);
    let a = 15
        | 14 << 6
        | 25 << 12
        | 4 << 18
        | (layer >> 8 & 1) << 5
        | (layer >> 9 & 1) << 11
        | (layer >> 10 & 1) << 17
        | (layer >> 11 & 1) << 30;
    let b = layer & 255 | 0xff00 | (layer >> 12 & 1) << 25 | 30 << 26 | 1 << 31;
    let mesh = |pass, flame: bool| {
        let mut m = ground(0);
        let id = first + u32::from(flame);
        m.quads.push([a | (id & 511) << 21, b | (id >> 9) << 16, 0, 0]);
        m.face_quads[pass][group(pass, 4)] = 1;
        m
    };
    r.upload_mesh(IVec3::ZERO, ground(0));
    let bare = capture(r, p);
    for pass in [CUTOUT, OPAQUE] {
        r.upload_mesh(IVec3::ZERO, mesh(pass, false));
        assert!(capture(r, p) != bare, "ordinary face should cast a shadow");
        r.sun.changed_cutout(TEX);
        assert!(r.render(p));
        assert_eq!(r.stats.shadow_refreshes, usize::from(pass == CUTOUT));
        r.upload_mesh(IVec3::ZERO, mesh(pass, true));
        assert!(capture(r, p) == bare, "flame cast a shadow");
        r.sun.changed_cutout(TEX);
        assert!(r.render(p));
        assert_eq!(r.stats.shadow_hits, 1);
        let mut front = scene();
        front.camera = DVec3::new(16., 14.5, 29.);
        let pixel = pixel(&capture(r, &front), 192, 96, 54);
        assert!(pixel[0] > 245 && pixel[1].abs_diff(70) < 5 && pixel[2] < 5, "{pixel:?}");
    }
    r.clear_world();
    r.set_pack_faces(&[]);
    r.set_pack_textures(&[], 0);
}

/// A low sun behind the eye can throw a shadow onto the visible ground.
/// Neither a mob's body nor its ground ellipse is in the picture.
fn offscreen_casters(r: &mut Renderer) {
    use crate::entity::{Mob, MobKind, model};
    if !r.sun_supported {
        return;
    }
    r.clear_world();
    let mut p = scene();
    p.forward = Vec3::new(0., -0.52, -1.).normalize();
    p.sun_dir = Vec3::new(0., 0.15, 1.).normalize();
    let ground = |block_light: u8| {
        // Each corner has skylight in the low nibble and local light in
        // the high nibble. Full block light must suppress the sun term.
        let light = u32::from_le_bytes([0x0f | block_light << 4; 4]);
        let mut mesh = MeshData::default();
        mesh.quads.push([
            8 | 13 << 6 | 5 << 12 | 2 << 18 | 15 << 21 | 15 << 26,
            u32::from(tex::STONE) | 0xff00,
            light,
            0,
        ]);
        mesh.face_quads[OPAQUE][group(OPAQUE, 2)] = 1;
        mesh
    };
    private_flame_layer(r, &p, ground);
    r.upload_mesh(IVec3::ZERO, ground(0));
    let bare = capture(r, &p);
    // Put even the padded pose bounds behind the eye. The low sun still
    // projects the cow's shadow onto the visible part of the ground.
    let cow = Mob::new(MobKind::Cow, DVec3::new(16., 14., 27.), 0.);
    let mut mesh = model::EntityMesh::default();
    let mobs = [cow];
    assert_eq!(model::build(&mobs, p.camera, p.forward, 64., 1., &mut mesh), 0);
    let light = Some((p.camera, p.sun_dir));
    let visible = pose_filter(p.forward, p.view_effect, p.fov_y, Viewport::full(r.size()), light);
    let sight = model::MobView { forward: p.forward, visible: Some(&visible), light: None };
    let visible_cows = model::build(&mobs, p.camera, sight, 64., 1., &mut mesh);
    assert_eq!(visible_cows, 0);
    assert_eq!(mesh.shadow_only, 1);
    r.set_entities(&mesh, light);
    let shade = capture(r, &p);
    assert!(r.stats.actor_shadow_draws > 0);
    assert_eq!(r.stats.shadow_hits, 1);
    let darker = shade
        .as_chunks::<4>()
        .0
        .iter()
        .zip(bare.as_chunks::<4>().0)
        .filter(|(s, b)| s[1].saturating_add(2) < b[1])
        .count();
    assert!(darker > 10, "shadow covered only {darker} pixels");
    p.entity_shadows = false;
    assert!(capture(r, &p) == bare);
    r.upload_mesh(IVec3::ZERO, ground(15));
    let locally_lit = capture(r, &p);
    assert!(locally_lit != bare);
    p.entity_shadows = true;
    assert!(capture(r, &p) == locally_lit);
    r.upload_mesh(IVec3::ZERO, ground(0));

    // Control against posing every subject. Half of the side herd is
    // behind the eye and half is ahead. A lead from the far side reaches
    // into the view, so its otherwise invisible owner must survive.
    let mut herd = Vec::from(mobs);
    herd.push(Mob::new(MobKind::Sheep, DVec3::new(14.5, 14., 14.), 0.));
    for side in [-56., 56.] {
        for z in -8..8 {
            let pos = p.camera + DVec3::new(side, -2., f64::from(z) * 2.);
            let mut chicken = Mob::new(MobKind::Chicken, pos, 0.);
            chicken.name = crate::inventory::StackName::new("Hen").unwrap();
            chicken.leash_pos = Some(pos + DVec3::new(1., 1., 2.));
            herd.push(chicken);
        }
    }
    herd[2].leash_pos = Some(DVec3::new(17., 15., 14.));
    mesh.clear();
    let all = model::MobView::attached(p.forward);
    let total = model::build(&herd, p.camera, all, 96., 1., &mut mesh);
    assert_eq!(total, herd.len());
    r.set_entities(&mesh, light);
    let reference = capture(r, &p);
    mesh.clear();
    let kept = model::build(&herd, p.camera, sight, 96., 1., &mut mesh) + mesh.shadow_only;
    assert_eq!(kept, 3);
    r.set_entities(&mesh, light);
    assert!(capture(r, &p) == reference, "an off-axis subject affected a visible pixel");
    eprintln!("Actor shadows covered {darker} pixels, {kept} of {total} poses retained with identical output");
    r.clear_world();
}

/// A two-frame alpha animation only affects cached maps which sample it.
/// Force its clock here, independently of the window's frame rate.
fn animated_cutouts(r: &mut Renderer) {
    use std::time::{Duration, Instant};
    use voxelcraft::resource_pack::{
        animation::{Layout, Ticker},
        textures::Animation,
    };
    r.clear_world();
    r.set_texture_tick(None);
    let frames = [255, 0].map(|a| Image { w: 16, h: 16, px: vec![[80, 210, 20, a]; 256] });
    let ticker = Ticker::new(&Layout { w: 16, h: 16, per_row: 1, frames: vec![(0, 1), (1, 4)], interpolate: true });
    let leaves = Override {
        target: Target::Layer(tex::LEAVES),
        pack: "moving cutout".into(),
        image: frames[0].clone(),
        coverage: crate::mesh::material::Coverage::Cutout,
        animation: Some(Animation { frames: frames.to_vec(), ticker }),
    };
    let p = scene();
    let advance = |r: &mut Renderer| {
        r.set_texture_tick(Some(pack_textures::TICK));
        assert!(r.tick_pack_animations(Instant::now() + Duration::from_secs(1)) > 0);
        r.set_texture_tick(None);
    };
    r.upload_mesh(IVec3::ZERO, glass());
    r.set_pack_textures(&[leaves], 0);
    let no_plant = capture(r, &p);
    advance(r);
    assert_eq!(capture(r, &p), no_plant);
    assert_eq!(r.stats.shadow_hits, usize::from(r.sun_supported));

    let mut mesh = MeshData::default();
    let mut face = glass().quads[1];
    face[1] = u32::from(tex::LEAVES) | 0xff00;
    mesh.quads.push(face);
    mesh.face_quads[CUTOUT][group(CUTOUT, 4)] = 1;
    r.upload_mesh(IVec3::ZERO, mesh);
    let hole = capture(r, &p);
    advance(r); // 25% alpha still fails the shadow and world cutout.
    assert_eq!(capture(r, &p), hole);
    assert_eq!(r.stats.shadow_hits, usize::from(r.sun_supported));
    advance(r); // 50% passes, so the same map now needs a redraw.
    let leaf = capture(r, &p);
    assert_ne!(pixel(&hole, 192, 96, 54), pixel(&leaf, 192, 96, 54));
    assert_eq!(r.stats.shadow_refreshes, usize::from(r.sun_supported));
    advance(r); // 75% still passes and the shadow map survives.
    let _ = capture(r, &p);
    assert_eq!(r.stats.shadow_hits, usize::from(r.sun_supported));
    r.set_pack_textures(&[], 0);
    r.set_texture_tick(Some(pack_textures::TICK));
    r.clear_world();
}

/// Force a single section onto three bindings with nonaligned palettes.
/// The first and last glass faces overlap in the centre of the window.
/// The intervening faces are behind the camera, in the same face group.
fn multiple_bindings(r: &mut Renderer) {
    let p = scene();
    let mesh = || {
        let mut m = glass();
        let mut near = m.quads[1];
        near[3] = 5 << 16;
        m.quads[1][0] -= 2 << 12;
        m.quads[1][3] = 1 << 16;
        let mut behind = near;
        behind[0] += 14 << 12;
        m.quads.extend([behind; 29]);
        m.quads.push(near);
        m.face_quads[TRANSLUCENT][group(TRANSLUCENT, 4)] = 31;
        m.tints = vec![0x03_20_80_40, 0, 0, 0, 0x03_c0_40_80];
        m
    };
    r.upload_mesh(IVec3::ZERO, mesh());
    let reference = capture(r, &p);
    assert_eq!(r.terrain.meshes.len(), 1);
    assert_eq!(r.stats.blend_copy_bytes, 0);
    r.clear_world();
    assert_eq!(r.terrain.arena.capacity_bytes(), 0);
    r.terrain.arena.limit_for_test(17);
    r.upload_mesh(IVec3::ZERO, mesh());
    assert_eq!(r.terrain.meshes.len(), 3);
    assert_eq!(capture(r, &p), reference);
    assert_eq!((r.stats.meshes, r.stats.visible, r.stats.sorted_faces), (1, 1, 31));
    assert_eq!(r.stats.gpu_used_bytes, (32 + 6) * arena::QUAD_BYTES);
    assert_eq!(r.stats.blend_copy_bytes, (31 + 6) * arena::QUAD_BYTES);
    assert_eq!(capture(r, &p), reference);
    assert_eq!((r.stats.blend_cache_hits, r.stats.blend_copy_bytes, r.stats.blend_bytes), (1, 0, 0));
    let mut moved = scene();
    moved.camera.x += 0.25;
    let after_move = capture(r, &moved);
    assert_eq!((r.stats.blend_cache_hits, r.stats.blend_copy_bytes), (0, 0));
    assert!(r.stats.blend_bytes > 0);
    r.upload_mesh(IVec3::ZERO, mesh());
    assert_eq!(capture(r, &moved), after_move);
    assert_eq!(r.stats.blend_copy_bytes, (31 + 6) * arena::QUAD_BYTES);
    // A new far section fits the existing scratch allocation. Only
    // that section's one translucent face needs to be copied.
    r.upload_mesh(IVec3::NEG_Z, glass());
    let far = capture(r, &moved);
    assert_eq!(r.stats.blend_copy_bytes, arena::QUAD_BYTES);
    r.upload_mesh(IVec3::NEG_Z, glass());
    assert_eq!(capture(r, &moved), far);
    assert_eq!(r.stats.blend_copy_bytes, arena::QUAD_BYTES);
    r.remove_mesh(IVec3::NEG_Z);
    assert_eq!(capture(r, &moved), after_move);
    assert_eq!(r.stats.blend_copy_bytes, 0);
    r.upload_mesh(IVec3::ZERO, glass());
    let plain = capture(r, &p);
    assert_ne!(pixel(&plain, 192, 96, 54), pixel(&reference, 192, 96, 54));
    assert_eq!(r.terrain.meshes.len(), 1);
    assert_eq!(r.stats.gpu_used_bytes, 2 * arena::QUAD_BYTES);
    r.upload_mesh(IVec3::ZERO, mesh());
    r.upload_mesh(IVec3::ZERO, MeshData::default());
    assert!(r.terrain.meshes.is_empty());
    assert_eq!(r.terrain.arena.used_bytes(), 0);
}

/// A full-screen wall just ahead of the near plane must not obscure
/// either held item. Compare their pixels over two different backgrounds,
/// so an accidental opaque glass path also fails this test.
fn hands_against_wall(r: &mut Renderer) {
    use crate::item::Item;
    use crate::world::block::Block;
    let held = |b: Block| hand::Hand {
        item: Some(Item::from_block(b)),
        block: Some(b),
        sky_light: 1.,
        translucent: b.item_translucent(),
        ..Default::default()
    };
    let mut wall = MeshData::default();
    wall.quads.push([glass().quads[1][0], u32::from(tex::STONE) | 0xff00, u32::MAX, 0]);
    wall.face_quads[OPAQUE][group(OPAQUE, 4)] = 1;
    let gold = Block::GOLD_BLOCK;
    let red = Block::stained_glass(crate::color::DyeColor::Red);
    let shoot = |r: &mut Renderer, smooth| {
        let mut p = scene();
        p.sun_shadows = Quality::Off;
        // The wall's reversed depth is about 0.98. Pulling held items
        // closer without reserving depth for them still fails here.
        p.camera.z = 15.051;
        p.edge_smoothing = smooth;
        let background = capture(r, &p);
        let views = [(red, gold), (gold, red)].map(|(main, other)| {
            p.hand = Some(hand::Hand { off: Some(Box::new(held(other))), ..held(main) });
            capture(r, &p)
        });
        (background, views)
    };
    r.clear_world();
    let (sky, far) = shoot(r, false);
    r.upload_mesh(IVec3::ZERO, wall);
    let (stone, near) = shoot(r, false);
    let (_, filtered) = shoot(r, true);
    for i in 0..2 {
        for half in 0..2 {
            let mut covered = 0;
            let mut solid = 0;
            let mut tinted = 0;
            for x in half * 96..half * 96 + 96 {
                for y in 0..108 {
                    let read = |image: &[u8]| pixel(image, 192, x, y);
                    let (a, b) = (read(&far[i]), read(&near[i]));
                    if i == half && b != read(&stone) {
                        assert_eq!(b, read(&filtered[i]), "filter crossed onto the hand");
                    }
                    if a == read(&sky) || read(&sky) == read(&stone) {
                        continue;
                    }
                    covered += 1;
                    if a == b {
                        solid += 1;
                    } else if b != read(&stone) {
                        tinted += 1;
                    }
                }
            }
            assert!(covered > 100, "hand {half} missing in view {i}");
            if i == half {
                assert_eq!(solid, covered, "gold changed against the wall in view {i}");
            } else {
                assert!(tinted > covered / 5, "glass lost its background in view {i}: {tinted}/{covered}");
            }
        }
    }
    let mut p = scene();
    p.camera.z = 15.051;
    p.sun_shadows = Quality::Off;
    let mut previous = None;
    for swing in [0., 0.18, 0.45, 0.8] {
        p.hand = Some(hand::Hand { swing, ..held(gold) });
        p.edge_smoothing = false;
        let unfiltered = capture(r, &p);
        p.edge_smoothing = true;
        assert!(capture(r, &p) == unfiltered, "the filter touched the hand at swing {swing}");
        if let Some(last) = previous {
            assert!(unfiltered != last, "the held block did not move at swing {swing}");
        }
        previous = Some(unfiltered);
    }
    r.clear_world();
}

/// Exercise the actual inventory render target, its UI binding and the
/// invalidation paths used by skin and resource-pack changes mid-menu.
fn equipped_portrait(r: &mut Renderer) {
    use crate::entity::{
        armor::{ArmorKind, Worn},
        player_model::{PlayerAppearance, SKIN_SLOT_LAYER, SkinRef},
    };
    use crate::item::Item;
    use crate::world::block::Block;
    let mut p = scene();
    let empty = capture(r, &p);
    let mut ui = ui::Ui::with_scale(192., 108., 1.);
    ui.quad(
        [[60., 4.], [130., 4.], [130., 104.], [60., 104.]],
        [[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        ui::PORTRAIT,
        ui::WHITE,
    );
    p.ui = ui.verts;
    let mut pose = portrait::Pose {
        dimensions: [70, 100],
        scale: [30. / 49., 30. / 70.],
        offset_y: 0.0625,
        yaw: 0.1,
        head_yaw: 0.,
        pitch: 0.,
        tilt: 0.,
        appearance: PlayerAppearance { skin: SkinRef { layer: SKIN_SLOT_LAYER, slim: true }, ..Default::default() },
        stance: Default::default(),
    };
    let request = |pose| Some(portrait::Request { first: 0, pose });
    r.set_skin_slot(0, &[250, 20, 40, 255].repeat(4096));
    p.portrait = request(pose);
    let red = capture(r, &p);
    assert_ne!(pixel(&red, 192, 95, 48), pixel(&empty, 192, 95, 48));
    assert_eq!(pixel(&red, 192, 60, 4), pixel(&empty, 192, 60, 4));
    assert_eq!(capture(r, &p), red);
    assert_eq!(r.stats.portrait_hits, 1);
    r.set_skin_slot(1, &[20, 160, 20, 255].repeat(4096));
    assert_eq!(capture(r, &p), red);
    assert_eq!(r.stats.portrait_hits, 1);
    r.set_skin_slot(0, &[10, 20, 250, 255].repeat(4096));
    let blue = capture(r, &p);
    assert_ne!(pixel(&red, 192, 95, 48), pixel(&blue, 192, 95, 48));
    assert_eq!(r.stats.portrait_hits, 0);
    pose.appearance.held = Some(Item::from_block(Block::stained_glass(crate::color::DyeColor::Red)));
    p.portrait = request(pose);
    let glass = capture(r, &p);
    assert!(glass != blue, "expected the held item in the portrait");
    r.set_pack_textures(
        &[Override::still(
            Target::Layer(tex::STAINED_GLASS + 14),
            "portrait".into(),
            Image { w: 32, h: 32, px: vec![[60, 250, 20, 160]; 1024] },
        )],
        0,
    );
    assert!(capture(r, &p) != glass, "the new held texture should be visible immediately");
    r.set_pack_textures(&[], 0);
    assert_eq!(capture(r, &p), glass);
    pose.appearance.armor[1] = Some(Worn { kind: ArmorKind::Iron, glint: true, dye: None, trim: None });
    p.portrait = request(pose);
    let enchanted = capture(r, &p);
    assert!(enchanted != glass, "expected the chestplate in the portrait");
    p.time += 0.04;
    assert!(capture(r, &p) != enchanted, "glint should move between animation ticks");
    assert_eq!(r.stats.portrait_hits, 0);
    // One pass, two draws (the player and the translucent item).
    assert_eq!(r.stats.per_view[0].count(Phase::Portrait), 2);
    // Force a fresh portrait in each dimension. The two level lighting
    // presets leave both the inventory model and first-person hand alone.
    let [default, nether] = ["default", "nether"].map(|cardinal| {
        let mut view = custom_frame("none", cardinal, serde_json::json!({"visual/ambient_light_color":"#ffffff"}));
        view.forward = Vec3::NEG_Z;
        view.ui = p.ui.clone();
        view.portrait = p.portrait;
        r.portrait = None;
        let portrait = capture(r, &view);
        assert_eq!(r.stats.per_view[0].count(Phase::Portrait), 2);
        view.hand = Some(hand::Hand {
            item: Some(Item::from_block(Block::STONE)),
            block: Some(Block::STONE),
            ..Default::default()
        });
        let both = capture(r, &view);
        assert!(both != portrait, "expected a held block");
        both
    });
    assert!(default == nether, "level lighting changed the hand or portrait");
}

/// Rotate a dark square against the sky to produce a staircase. The
/// selection of world pixels should change without touching the HUD.
fn world_edges(r: &mut Renderer) {
    r.clear_world();
    let mut square = MeshData::default();
    square.quads.push([glass().quads[1][0], u32::from(tex::STONE) | 0xff00, u32::MAX, 0]);
    square.face_quads[OPAQUE][group(OPAQUE, 4)] = 1;
    r.upload_mesh(IVec3::ZERO, square);
    r.set_pack_textures(
        &[Override::still(
            Target::Layer(tex::STONE),
            "contrast".into(),
            Image { w: 16, h: 16, px: vec![[8, 8, 8, 255]; 256] },
        )],
        0,
    );
    let mut p = scene();
    p.sun_shadows = Quality::Off;
    let mut hud = ui::Ui::with_scale(192., 108., 1.);
    hud.rect(66., 32., 70., 12., ui::WHITE);
    p.ui = hud.verts;
    let straight = capture(r, &p);
    assert!(r.edges.is_none());
    p.edge_smoothing = true;
    let smooth = capture(r, &p);
    // A square right angle must not be rounded away.
    for y in 22..84 {
        for x in 62..130 {
            assert_eq!(pixel(&straight, 192, x, y), pixel(&smooth, 192, x, y), "{x} {y}");
        }
    }
    p.view_effect = Mat4::from_rotation_z(0.44);
    p.edge_smoothing = false;
    let stepped = capture(r, &p);
    let passes = r.stats.passes;
    p.edge_smoothing = true;
    let smooth = capture(r, &p);
    assert_eq!(r.stats.passes, passes + 1);
    assert_eq!(r.stats.per_view[0].count(Phase::Edges), 1);
    let mut changed = 0;
    for y in 10..98 {
        for x in 48..144 {
            if pixel(&stepped, 192, x, y) != pixel(&smooth, 192, x, y) {
                assert!(!(66..136).contains(&x) || !(32..44).contains(&y), "HUD pixel");
                changed += 1;
            }
        }
    }
    assert!(changed > 40 && changed < 750, "{changed} filtered pixels");
    // High-contrast texel boundaries form the same stair steps on a
    // tilted, rolling wall. Smoothing must leave that artwork alone.
    let checker = Image {
        w: 16,
        h: 16,
        px: (0..256).map(|i| if (i / 4 + i / 64) % 2 == 0 { [8, 8, 8, 255] } else { [255; 4] }).collect(),
    };
    r.set_pack_textures(&[Override::still(Target::Layer(tex::STONE), "checker".into(), checker)], 0);
    p.ui.clear();
    p.view_effect *= Mat4::from_rotation_y(0.06);
    p.edge_smoothing = false;
    let sharp = capture(r, &p);
    p.edge_smoothing = true;
    let smooth = capture(r, &p);
    let mut contrast = 0;
    for y in 42..66 {
        for x in 84..108 {
            let texel = pixel(&sharp, 192, x, y);
            contrast += usize::from(texel[0].abs_diff(pixel(&sharp, 192, x + 1, y)[0]) > 80);
            assert_eq!(texel, pixel(&smooth, 192, x, y), "checker {x}, {y}");
        }
    }
    assert!(contrast > 40, "fixture needs high-contrast steps");
    p.highlight = Some(selection::Outline::from_parts(IVec3::new(15, 15, 14), &[(Vec3::ZERO, Vec3::ONE)]));
    let outlined = capture(r, &p);
    p.edge_smoothing = false;
    let native = capture(r, &p);
    let mut lines = 0;
    for y in 27..82 {
        for x in 69..124 {
            let marked = pixel(&native, 192, x, y);
            if marked != pixel(&sharp, 192, x, y) {
                assert_eq!(pixel(&outlined, 192, x, y), marked, "selection {x}, {y}");
                lines += 1;
            }
        }
    }
    assert!(lines >= 30, "selection outline missing");
    p.edge_smoothing = true;
    let _ = capture(r, &p);
    assert!(r.edges.as_ref().unwrap().allocated());
    p.enhanced_graphics = false;
    let _ = capture(r, &p);
    // The world's format can change with the choice, which drops the pass.
    assert!(r.edges.as_ref().is_none_or(|e| !e.allocated()));
    assert_eq!(r.stats.per_view[0].count(Phase::Edges), 0);
    r.set_pack_textures(&[], 0);
    r.clear_world();
}

/// Compare all four rectangles with independent views of the same
/// dimensions, including the pixels either side of the odd-size seams.
/// The cameras are far enough apart to need separate sun projections.
fn independent_views(r: &mut Renderer) {
    r.clear_world();
    let views = Viewport::split(r.size(), 4, false);
    for i in 0..4 {
        r.upload_mesh(IVec3::X * (8 * i), glass());
    }
    let draw = |r: &mut Renderer, only: Option<usize>, roll: f32| {
        r.request_readback();
        let mut frame = r.begin_frame().unwrap();
        for (i, &vp) in views.iter().enumerate() {
            if only.is_some_and(|n| n != i) {
                continue;
            }
            let mut p = scene();
            p.edge_smoothing = true;
            p.camera.x += 256. * i as f64;
            p.camera.z = 16.9;
            p.view_effect = Mat4::from_rotation_z(roll + 0.31 * i as f32);
            p.zenith_color = [0.1, 0.15 * i as f32, 0.4];
            r.draw_view(&mut frame, &p, vp, None);
        }
        r.end_frame(frame);
        r.take_readback().unwrap().2
    };
    let first = draw(r, None, 0.);
    let together = draw(r, None, 0.2);
    assert!(first != together);
    assert_eq!(r.stats.shadow_hits, if r.sun_supported { 4 } else { 0 });
    assert_eq!(r.stats.shadow_refreshes, 0);
    for (i, v) in views.iter().enumerate() {
        let alone = draw(r, Some(i), 0.2);
        for y in v.y..v.y + v.height {
            let start = 4 * (y * r.size().0 + v.x) as usize;
            let span = start..start + 4 * v.width as usize;
            assert!(alone[span.clone()] == together[span], "view {i}, row {y}");
        }
    }
    r.clear_world();
}

/// Identical cameras and section keys, different geometry and skies. The
/// second eye must not clear the first one's shadows or water history.
fn independent_levels(r: &mut Renderer) {
    use Dimension::{Nether, Overworld};
    r.clear_world();
    let views = Viewport::split(r.size(), 2, false);
    let draw = |r: &mut Renderer, eyes: &[(Dimension, usize)]| {
        r.request_readback();
        let mut frame = r.begin_frame().unwrap();
        for &(dimension, i) in eyes {
            let mut p = scene();
            p.dimension = dimension;
            p.camera.z = 16.9;
            r.draw_view(&mut frame, &p, views[i], None);
        }
        r.end_frame(frame);
        r.take_readback().unwrap().2
    };
    let rect = |i: usize| {
        let v = views[i];
        let stride = 4 * v.width as usize;
        stride * v.y as usize..stride * (v.y + v.height) as usize
    };
    // Start with each reference in isolation. A stone face takes the
    // glass's place in the second world.
    r.upload_mesh(IVec3::ZERO, glass());
    let top = draw(r, &[(Overworld, 0)]);
    let first_revision = r.terrain.meshes[0].revision;
    let used = r.terrain.arena.used_bytes();
    let stone = || {
        let mut m = glass();
        m.quads[1][1] = u32::from(tex::STONE) | 0xff00;
        m.face_quads[TRANSLUCENT][group(TRANSLUCENT, 4)] = 0;
        m.face_quads[OPAQUE][group(OPAQUE, 4)] = 2;
        m
    };
    r.select_terrain(Nether);
    r.upload_mesh(IVec3::ZERO, stone());
    assert_ne!(r.terrain.meshes[0].revision, first_revision);
    assert_eq!(r.gpu_memory().chunk_arena.0, used + r.terrain.arena.used_bytes());
    for y in Nether.chunk_rows().filter(|&y| y != 0) {
        r.upload_mesh(IVec3::Y * y, MeshData::default());
    }
    let bottom = draw(r, &[(Nether, 1)]);
    assert_eq!(r.terrain_coverage(2, scene().camera, Nether).complete, 1);
    assert_eq!(r.terrain_coverage(2, scene().camera, Overworld).complete, 0);
    let both = [(Overworld, 0), (Nether, 1)];
    for _ in 0..2 {
        let split = draw(r, &both);
        assert!(split[rect(0)] == top[rect(0)]);
        assert!(split[rect(1)] == bottom[rect(1)]);
        assert_eq!(r.stats.sorted_faces, 1);
        assert!(r.water.remembers_view(0));
    }
    assert_eq!(r.stats.shadow_hits, usize::from(r.sun_supported));
    assert_eq!(r.stats.shadow_refreshes, 0);
    assert_eq!(r.stats.blend_cache_hits, 2);
    // Interleaved seats can be submitted one level at a time. Every
    // rectangle, covering column count and shadow cache keeps its slot.
    let three = Viewport::split(r.size(), 3, false);
    let grouped = |r: &mut Renderer, order: [usize; 3]| {
        r.request_readback();
        let mut frame = r.begin_frame().unwrap();
        for slot in order {
            let mut p = scene();
            p.dimension = if slot == 1 { Nether } else { Overworld };
            p.camera.z = 16.9;
            p.effects.ambient_occlusion = Quality::Medium;
            p.effects.bloom = Quality::Medium;
            p.coverage = r.terrain_coverage(2, p.camera, p.dimension);
            r.draw_view_at(&mut frame, slot, &p, three[slot], None);
        }
        r.end_frame(frame);
        r.take_readback().unwrap().2
    };
    // Start with empty images, as when a second local eye joins the
    // host's level while the intervening slot is elsewhere or in transit.
    if let Some(post) = &mut r.post {
        post.release();
    }
    let by_level = grouped(r, [0, 2, 1]);
    assert!(by_level == grouped(r, [0, 1, 2]));
    assert_eq!(r.stats.coverage.map(|c| c.complete), [0, 1, 0, 0]);
    assert_eq!(r.stats.shadow_hits, 2 * usize::from(r.sun_supported));
    assert_eq!(r.stats.meshes, 2);
    // Change one world, then take its last view away. No stale face
    // and no redundant uploads for the one that stays.
    r.select_terrain(Nether);
    r.remove_mesh(IVec3::ZERO);
    assert_eq!(r.terrain_coverage(2, scene().camera, Nether).complete, 0);
    let changed = draw(r, &both);
    assert!(changed[rect(0)] == top[rect(0)]);
    assert!(changed[rect(1)] != bottom[rect(1)]);
    assert_eq!(r.stats.shadow_hits, usize::from(r.sun_supported));
    r.retain_terrain(Overworld, &[]);
    assert!(r.other_terrain.is_empty());
    assert_eq!(r.gpu_memory().chunk_arena.0, used);
    r.request_readback();
    let mut frame = r.begin_frame().unwrap();
    let mut p = scene();
    p.camera.z = 16.9;
    r.draw_view(&mut frame, &p, views[0], None);
    let (w, h) = (views[1].width as f32, views[1].height as f32);
    let mut panel = ui::Ui::with_scale(w, h, 1.);
    panel.rect(0., 0., w, h, ui::WHITE);
    r.draw_panel(&mut frame, 1, views[1], &panel.verts);
    r.end_frame(frame);
    let panel = r.take_readback().unwrap().2;
    assert!(panel[rect(0)] == top[rect(0)]);
    assert!(panel[rect(1)].iter().all(|&b| b == 255));
    assert_eq!(r.stats.views, 2);
    // An empty host view should release the sun binding even if the
    // previous view drew shadows and the light is still above the horizon.
    r.remove_mesh(IVec3::ZERO);
    let _ = capture(r, &p);
    let unshadowed = r.views.world.group.clone();
    r.views.set_sun(&r.device, None, None);
    assert_eq!(r.views.world.group, unshadowed);
    r.clear_world();
}

/// Keep the same rectangles so a resize cannot hide a stale history or
/// force a surviving view to replace its targets.
fn view_lifetimes(r: &mut Renderer) {
    r.clear_world();
    let rects = Viewport::split(r.size(), 3, false);
    let mut p = scene();
    p.edge_smoothing = true;
    p.effects.depth_of_field = Quality::Medium;
    p.effects.lens_flare = true;
    p.clouds = Some(clouds::CloudParams {
        mode: voxelcraft::atmosphere::Clouds::Fancy,
        range: 8,
        ticks: 0.0,
        height: voxelcraft::atmosphere::CLOUD_HEIGHT,
    });
    let draw = |r: &mut Renderer, slots: &[(usize, Option<&FrameParams>)]| {
        let mut frame = r.begin_frame().unwrap();
        for &(slot, params) in slots {
            if let Some(params) = params {
                r.draw_view_at(&mut frame, slot, params, rects[slot], None);
            } else {
                r.draw_panel(&mut frame, slot, rects[slot], &[]);
            }
        }
        r.end_frame(frame);
    };
    let targets = |r: &Renderer, slot| {
        let color = r.post.as_ref().unwrap().target(slot);
        let edges = r.edges.as_ref().unwrap().target(slot);
        assert_eq!(color.is_some(), edges.is_some());
        assert_eq!(color.is_some(), r.lights.remembers_view(slot));
        color.cloned().zip(edges.cloned())
    };
    let live = Some(&p);
    draw(r, &[(0, live), (2, live), (1, live)]);
    let host = targets(r, 0).unwrap();
    let last = targets(r, 2).unwrap();
    assert!(targets(r, 1).is_some());
    draw(r, &[(0, live), (2, live), (1, None)]);
    assert!(targets(r, 1).is_none());
    assert_eq!(targets(r, 2).unwrap(), last);
    let mut temporal = scene();
    temporal.effects.temporal = Quality::Medium;
    draw(r, &[(0, live), (1, Some(&temporal))]);
    assert!(targets(r, 2).is_none());
    assert!(r.post.as_ref().unwrap().target(1).is_some());
    assert!(r.edges.as_ref().unwrap().target(1).is_none());
    assert_eq!(targets(r, 0).unwrap(), host);
    draw(r, &[(0, live)]);
    assert!(targets(r, 1).is_none());
    assert_eq!(targets(r, 0).unwrap(), host);
    assert!(r.clouds.volume.is_some());
    r.clear_world();
    assert!(targets(r, 0).is_none());
    assert!(r.clouds.volume.is_none());
    // Releasing the scene copies also unbinds them. Unbinding a second
    // time must leave the fallback group alone.
    let fallback = r.views.scene.clone();
    r.views.set_scene(&r.device, None);
    assert_eq!(r.views.scene, fallback);

    // The temporary sky uses a world slot. The title panorama does not.
    assert!(r.render(&p));
    assert!(targets(r, 0).is_some());
    r.set_panorama(&panorama::Faces { size: 1, levels: vec![vec![255; 6 * 4]] });
    assert!(r.render_title(panorama::View { spin: 0.0, blur: 0 }, &[]));
    assert_eq!(r.stats.views, 1);
    assert!(targets(r, 0).is_none());
}

fn temporal_world_cuts(r: &mut Renderer) {
    r.clear_world();
    // The very next frame can be another save with the same custom
    // definition, or a replacement LAN world with the same camera.
    let custom = custom_sky("overworld", 315.0, "full_moon").dimension;
    let mut p = scene();
    p.effects = Effects::all(Quality::Off);
    p.effects.temporal = Quality::Medium;
    p.sun_shadows = Quality::Off;
    p.render_scale = 0.75;
    p.view_effect = Mat4::from_rotation_z(0.31);
    for level in [Dimension::Overworld, custom] {
        p.dimension = level;
        r.select_terrain(level);
        r.upload_mesh(IVec3::ZERO, glass());
        let fresh = capture(r, &p);
        assert!(capture(r, &p) != fresh, "the second sample must contribute");
        // A split-screen slot can be reused after a middle player
        // leaves, even without a viewport, dimension or camera change.
        p.viewer = crate::entity::PlayerId(p.viewer.0 + 1);
        assert!(capture(r, &p) == fresh, "the previous player's history reached its successor");
        assert!(capture(r, &p) != fresh, "the same player's next sample still contributes");
        r.clear_world();
        r.select_terrain(level);
        r.upload_mesh(IVec3::ZERO, glass());
        assert!(capture(r, &p) == fresh, "the old {level:?} history survived a world reset");
        // Travel at the same coordinates can reuse the images. The
        // frame on return must still be a first sample.
        let target = r.post.as_ref().unwrap().target(0).unwrap().clone();
        p.dimension = Dimension::Nether;
        let _ = capture(r, &p);
        p.dimension = level;
        assert!(capture(r, &p) == fresh, "the Nether's history reached {level:?}");
        assert_eq!(r.post.as_ref().unwrap().target(0), Some(&target));
        r.clear_world();
    }

    // Both levels use the Overworld sky. Exposure cannot distinguish
    // them from the sky code or camera coordinates. It must start fresh
    // even when turned off on the first frame after the switch.
    let sample = |r: &mut Renderer, level, light, adapt| {
        let mut p = scene();
        p.dimension = level;
        p.time = 10.0; // A zero clock always resets the camera shaders.
        p.zenith_color = [light; 3];
        p.fog_color = [light; 3];
        p.sky_color = [f64::from(light); 3];
        p.effects = Effects::all(Quality::Off);
        p.effects.eye_adaptation = adapt;
        p.sun_shadows = Quality::Off;
        capture(r, &p)
    };
    let fresh = sample(r, custom, 0.005, true);
    for level in [custom, Dimension::Overworld] {
        r.clear_world();
        let _ = sample(r, level, 0.5, true);
        let dark = sample(r, custom, 0.005, true);
        assert_eq!(dark == fresh, level != custom, "exposure from {level:?}");
    }
    let _ = sample(r, Dimension::Overworld, 0.5, true);
    let _ = sample(r, custom, 0.005, false);
    assert!(sample(r, custom, 0.005, true) == fresh, "exposure missed the cut while disabled");
    r.clear_world();
}

fn restore_and_split(r: &mut Renderer) {
    let mut p = scene();
    let mut ui = ui::Ui::with_scale(192., 108., 1.);
    ui.rect(12., 12., 24., 24., ui::WHITE);
    ui.rect(48., 12., 24., 24., ui::WHITE);
    p.ui = ui.verts;
    p.ui_under_blur = 6;
    p.blur = 3;
    p.edge_smoothing = true;
    r.resize(0, 0);
    assert_eq!(r.size(), (192, 108));
    r.upload_mesh(IVec3::ZERO, glass());
    assert!(!r.render(&p));
    assert!(r.skipped_frames > 0);
    assert_eq!(r.queue.take_bytes(), (0, 0));
    assert_eq!(r.terrain.arena.take_traffic(), (0, 0));
    assert_eq!(capture(r, &p).len(), 192 * 108 * 4);
    // X11 acknowledges the request before a window manager has necessarily
    // applied it. Query the server until we can lay out the new view.
    let size = PhysicalSize::new(193, 109);
    let _ = r.window.request_inner_size(size);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while r.window.inner_size() != size {
        assert!(std::time::Instant::now() < deadline, "resize to {size:?} stalled at {:?}", r.window.inner_size());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    r.resize(size.width, size.height);
    r.set_vsync(true);
    let old = r.reconfigurations;
    // Zero area and a lost native surface both reach wgpu's validation
    // channel. Exercise a failed configuration, then a real recreation.
    r.config.width = 0;
    assert!(r.configure_window().is_err());
    assert!(r.recovery.lost && r.recovery.requested);
    assert_eq!(r.reconfigurations, old);
    r.config.width = size.width;
    for _ in 0..2 {
        r.request_readback();
        let mut frame = r.begin_frame().unwrap();
        for (i, vp) in Viewport::split(r.size(), 4, false).into_iter().enumerate() {
            p.camera.x = 16. + i as f64 * 0.5;
            r.draw_view(&mut frame, &p, vp, None);
        }
        r.end_frame(frame);
        let (w, h, rgba) = r.take_readback().unwrap();
        assert_eq!((w, h), (193, 109));
        assert_eq!(rgba.len(), 193 * 109 * 4);
        assert_eq!(r.stats.views, 4);
        assert_eq!(r.stats.ui_draws, 8);
        for work in &r.stats.per_view {
            assert_eq!(work.count(Phase::Blur), blur::PASSES);
            assert_eq!(work.count(Phase::Edges), 1);
            assert!(work.passes >= blur::PASSES as u32 + 2);
        }
        assert_eq!(
            r.stats.passes,
            r.stats.per_view.iter().map(|w| w.passes).sum::<u32>() + r.stats.presentation_draws as u32
        );
    }
    assert_eq!(r.stats.shadow_hits, if r.sun_supported { 4 } else { 0 });
    assert_eq!(r.stats.blend_cache_hits, 4);
    assert_eq!(r.stats.blend_bytes, 0);
    assert!(!r.recovery.lost);
    assert_eq!(r.reconfigurations, old + 1);
    r.wait_idle();
    if r.gpu_timer.is_some() {
        let timings = r.take_gpu_times();
        assert!(timings.iter().any(|(i, _)| *i == r.frame_serial()));
        assert_eq!(r.gpu_timer_losses(), Some((0, 0)));
    }
}

/// v1.14 Track 9: the world through a mob's eyes, against the same frame
/// worked out here by Java's `invert.fsh`, `color_convolve.fsh`,
/// `bits.fsh` and `spiderclip.fsh`, in one view and four, plain and
/// Enhanced, and under a menu that blurs.
fn spectator_views(r: &mut Renderer) {
    use super::SpectatorEffect::{Creeper, Invert, Spider};
    let mut p = scene();
    // Half of it sky, plain graphics.
    p.forward = Vec3::new(0., 0.3, -1.).normalize();
    p.enhanced_graphics = false;
    let (w, h) = (r.size().0 as usize, r.size().1 as usize);
    let plain = capture(r, &p);
    let colors: std::collections::HashSet<[u8; 4]> = plain.as_chunks::<4>().0.iter().copied().collect();
    assert!(colors.len() > 8, "the view has something to change: {}", colors.len());
    let luma = |c: [f32; 3]| c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
    let unit = |c: [u8; 4]| [c[0], c[1], c[2]].map(|v| f32::from(v) / 255.0);
    let saturated = |c: [f32; 3], by: f32| c.map(|v| (luma(c) + (v - luma(c)) * by).clamp(0.0, 1.0));
    for effect in [Creeper, Invert] {
        p.spectator_effect = Some(effect);
        let through = capture(r, &p);
        assert_eq!(r.stats.per_view[0].count(Phase::SpectatorView), 1);
        let near = (0..w * h).filter(|i| {
            let (x, y) = (i % w, i / w);
            let want = match effect {
                Invert => unit(pixel(&plain, w, x, y)).map(|v| 0.8 - 0.6 * v),
                _ => {
                    // The pixel in the lower left corner of its square.
                    let (cx, cy) = (x / 4 * 4, h - 1 - (h - 1 - y) / 4 * 4);
                    let green = saturated([0.0, luma(unit(pixel(&plain, w, cx, cy))), 0.0], 1.8);
                    saturated(green.map(|v| (v * 16.0).floor() / 16.0), 1.5)
                }
            };
            let got = unit(pixel(&through, w, x, y));
            got.iter().zip(want).all(|(g, w)| (g - w).abs() <= 2.5 / 255.0)
        });
        // A value on the edge of two levels may round either way, more so
        // where the passes turn linear light into sRGB values and back.
        let near = near.count();
        assert!(near * 100 >= w * h * 94, "{effect:?}: {near} of {} pixels", w * h);
    }
    // The middle of a spider's view is its main eye's, which shows what is
    // a tenth from the top there (0.5 * 2.0 - 0.1), a little redder.
    p.spectator_effect = Some(Spider);
    let through = capture(r, &p);
    assert_eq!(r.stats.per_view[0].count(Phase::SpectatorView), 5);
    let (got, from) = (unit(pixel(&through, w, w / 2, h / 2)), unit(pixel(&plain, w, w / 2, h / 10)));
    for ((g, f), tint) in got.into_iter().zip(from).zip([1.0, 0.8, 0.8]) {
        assert!((g - f * tint).abs() < 6.0 / 255.0, "{got:?} from {from:?}");
    }
    for (enhanced, blur) in [(false, 3), (true, 0), (true, 3)] {
        (p.enhanced_graphics, p.blur) = (enhanced, blur);
        for effect in [Creeper, Spider, Invert] {
            p.spectator_effect = Some(effect);
            assert!(capture(r, &p) != plain);
            let mut frame = r.begin_frame().unwrap();
            for vp in Viewport::split(r.size(), 4, false) {
                r.draw_view(&mut frame, &p, vp, None);
            }
            r.end_frame(frame);
            for work in &r.stats.per_view[..4] {
                assert_eq!(work.count(Phase::SpectatorView), if effect == Spider { 5 } else { 1 });
            }
        }
    }
    // Nothing is left of it in the next plain frame.
    (p.enhanced_graphics, p.blur, p.spectator_effect) = (false, 0, None);
    assert!(capture(r, &p) == plain);
}

/// v1.14 Track 9: F2 copies the window as the scripted capture reads it,
/// with one view and four, and F3+S the textures the game fills itself.
fn player_shots(r: &mut Renderer) {
    let p = scene();
    assert!(r.take_shot().is_none(), "nobody asked");
    for count in [1, 4] {
        let views = Viewport::split(r.size(), count, false);
        let draw = |r: &mut Renderer| {
            let mut frame = r.begin_frame().unwrap();
            for &vp in &views {
                r.draw_view(&mut frame, &p, vp, None);
            }
            r.end_frame(frame);
        };
        r.request_readback();
        draw(r);
        let (_, _, mut want) = r.take_readback().unwrap();
        want.as_chunks_mut::<4>().0.iter_mut().for_each(|px| px[3] = 255);
        r.request_shot();
        assert!(r.take_shot().is_none(), "the next frame is still to come");
        draw(r);
        let shot = r.take_shot().unwrap().unwrap();
        // More frames don't change what was copied.
        assert!(r.render(&FrameParams { forward: Vec3::Y, ..scene() }));
        let (w, h, got) = shot.pixels().unwrap();
        assert_eq!((w, h), r.size());
        assert!(got == want, "{count} views");
        assert!(r.take_shot().is_none(), "one press, one picture");
    }
    let sheets = r.dump_textures();
    assert_eq!(sheets.iter().map(|s| s.0).collect::<Vec<_>>(), ["ui_images", "player_skins", "mob_atlas"]);
    for (name, sheet) in sheets {
        let (w, h, pixels) = sheet.unwrap().pixels().unwrap();
        assert_eq!(pixels.len(), (w * h * 4) as usize, "{name}");
        // No screen has put an image up yet; the others are drawn at startup.
        assert!(name == "ui_images" || pixels.as_chunks::<4>().0.iter().any(|px| px[3] > 0), "{name}");
    }
}

/// The app lays out the views before it asks for a frame. Simulate a
/// missed shrink event, with and without a pending screenshot.
fn shrink_during_recovery(r: &mut Renderer) {
    let size = r.size();
    let p = scene();
    for count in [1, 4] {
        r.resize(size.0 + 80, size.1 + 40);
        let stale = Viewport::split(r.size(), count, false);
        if count == 4 {
            r.request_readback();
        }
        assert!(r.begin_frame().is_none(), "stale views {stale:?}");
        assert_eq!(r.size(), size);
        assert_eq!(r.capture_pending(), count == 4);
        if count == 1 {
            r.request_readback();
        }
        let views = Viewport::split(r.size(), count, false);
        let mut frame = r.begin_frame().unwrap();
        for vp in views {
            r.draw_view(&mut frame, &p, vp, None);
        }
        r.end_frame(frame);
        let (w, h, _) = r.take_readback().unwrap();
        assert_eq!((w, h), size);
        assert_eq!(r.stats.views, count);
    }
}

#[test]
#[ignore = "requires X11 and a Vulkan adapter, including Mesa lavapipe under Xvfb"]
#[allow(deprecated)] // The isolated test owns the event loop, without an ApplicationHandler.
fn window_and_reduced_device() {
    let event_loop = EventLoop::builder().with_x11().with_any_thread(true).build().unwrap();
    let seam = (tex::COUNT.div_ceil(tex::PAGES as u32).max(textures::item_layers().div_ceil(2))) | 1;
    for limit in [None, Some(seam), Some(948)] {
        let reduced = limit.is_some();
        let window = Arc::new(
            event_loop
                .create_window(Window::default_attributes().with_inner_size(PhysicalSize::new(192, 108)))
                .unwrap(),
        );
        let mut display = pollster::block_on(support::Display::open(window)).unwrap();
        if let Some(layers) = limit {
            display.available.max_texture_array_layers = layers;
            display.flags.remove(wgpu::DownlevelFlags::COMPARISON_SAMPLERS | wgpu::DownlevelFlags::VIEW_FORMATS);
            display.features.remove(wgpu::Features::TIMESTAMP_QUERY);
        }
        let mut r = pollster::block_on(Renderer::from_display(
            display,
            std::thread::spawn(textures::Art::draw),
            false,
            Options { gpu_timestamps: true, ..Default::default() },
        ))
        .unwrap();
        if reduced {
            assert!(!r.sun_supported && r.ui_format.is_none() && r.gpu_timer.is_none());
            assert_eq!(Some(r.device.limits().max_texture_array_layers), limit);
        }
        eprintln!(
            "Testing {} layers, shadows {}, effects {}, UI {:?}, timer {}",
            r.device.limits().max_texture_array_layers,
            r.sun_supported,
            r.effects_supported,
            r.ui_format,
            r.gpu_timestamps()
        );
        if r.effects_supported {
            view_lifetimes(&mut r);
            temporal_world_cuts(&mut r);
        }
        custom_sky_pixels(&mut r);
        custom_light_pixels(&mut r);
        custom_model_light_pixels(&mut r);
        outlines::check(&mut r);
        profiles(&mut r, seam as u16);
        sparse_pages(&mut r);
        world_edges(&mut r);
        offscreen_casters(&mut r);
        hands_against_wall(&mut r);
        equipped_portrait(&mut r);
        scene_changes(&mut r);
        animated_cutouts(&mut r);
        multiple_bindings(&mut r);
        restore_and_split(&mut r);
        spectator_views(&mut r);
        player_shots(&mut r);
        independent_views(&mut r);
        independent_levels(&mut r);
        shrink_during_recovery(&mut r);
    }
}
