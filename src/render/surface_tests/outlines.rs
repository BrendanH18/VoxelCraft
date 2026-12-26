//! Pixel checks for the two ways an entity can submit a block model and
//! for the animated textures on a burning entity. Share the X11 event loop
//! and exercise the reduced texture pages as well as the regular device.

use super::*;
use crate::entity::{
    Entities, Mob, MobKind,
    display::{Body, Kind, Picture},
    model::{self, EntityMesh, Overlay, PlacedBlock},
};
use crate::world::{block::Block, wood::signs};

pub(super) fn check(r: &mut Renderer) {
    r.force_offscreen = true;
    outlines(r);
    flame_shades(r);
    r.force_offscreen = false;
    r.clear_world();
}

fn art(layer: u16, px: Vec<[u8; 4]>) -> Override {
    Override::still(Target::Layer(layer), String::new(), Image { w: 16, h: 16, px })
}

fn outlines(r: &mut Renderer) {
    use crate::inventory::Stack;
    use voxelcraft::resource_pack::models::DisplayContext;

    // An opaque black wall in front of everything leaves only the mask
    // visible. Left to right: loose TNT, an entity's block and a display
    // using the 32px sign page. No outline should borrow another channel.
    let mut p = custom_frame("none", "nether", serde_json::json!({}));
    p.forward = Vec3::NEG_Z;
    let placed = |block, x, z| PlacedBlock {
        block,
        transform: Mat4::from_translation(Vec3::new(x, -0.5, z)),
        sky_light: 1.,
        block_light: 1.,
        overlay: Overlay::None,
    };
    p.block_models.push(block_model::placed_model(&placed(Block::STONE, -0.5, -1.3)));
    p.block_models.push(BlockModel {
        min: p.camera + DVec3::new(-2.2, -0.5, -3.5),
        transform: None,
        outline: Some([255, 0, 0]),
        ..block_model::placed_model(&placed(Block::TNT, 0., 0.))
    });
    let diamond = Stack::new(crate::item::Item::DIAMOND, 1);
    let icon = crate::item::stack_flat_layer(&diamond).unwrap();
    let half = (0..256).map(|i| if i % 16 < 8 { [255; 4] } else { [0; 4] }).collect();
    r.set_pack_textures(&[art(tex::STONE, vec![[0, 0, 0, 255]; 256]), art(icon, half)], 0);
    let mut entities = Entities::new(1);
    entities.spawn_display(Kind::Block, p.camera + DVec3::new(1.2, -0.5, -3.5));
    let sign = &mut entities.displays[0];
    sign.glowing = true;
    let Body::Display(d) = &mut sign.body else { panic!() };
    d.picture = Picture::Block(Block(signs::FIRST));
    d.glow_color_override = 0x0000ff;
    let mesh = entities.mesh(&Default::default(), p.camera, p.forward, 64., 0., 0.);
    let mark = mesh.glow_start().in_color([0, 255, 0]);
    mesh.push_block(placed(Block::SAND, -0.5, -3.5));
    mesh.glow_end(mark, true);
    r.set_entities(mesh, None);
    let rgba = capture(r, &p);
    let (rows, remainder) = rgba.as_chunks::<{ 192 * 4 }>();
    assert!(remainder.is_empty());
    for (channel, columns) in [0..75, 75..117, 117..192].into_iter().enumerate() {
        let mut peak = [0u8; 3];
        for row in rows {
            for pixel in &row.as_chunks::<4>().0[columns.clone()] {
                for (value, &sample) in peak.iter_mut().zip(pixel) {
                    *value = (*value).max(sample);
                }
            }
        }
        assert!(peak[channel] > 160, "outline {channel} missing: {peak:?}");
        peak[channel] = 0;
        assert_eq!(peak, [0; 3], "outline {channel} tinted by the level");
    }
    assert_eq!(r.stats.per_view[0].count(Phase::Mask), 1);

    // A pack sprite with half its face transparent has an outline down
    // the middle. A solid square or a missing mask leaves this pixel black.
    p.block_models.truncate(1);
    entities.displays.clear();
    entities.spawn_display(Kind::Item, p.camera - 3. * DVec3::Z);
    let item = &mut entities.displays[0];
    item.glowing = true;
    let Body::Display(d) = &mut item.body else { panic!() };
    d.picture = Picture::Item(Some(diamond), DisplayContext::None);
    d.glow_color_override = 0x00ff00;
    r.set_entities(entities.mesh(&Default::default(), p.camera, p.forward, 64., 0., 0.), None);
    let center = pixel(&capture(r, &p), 192, 96, 54);
    assert!(center[1] > 60 && center[0] == 0 && center[2] == 0, "sprite cutout: {center:?}");
    r.set_pack_textures(&[], 0);
    r.clear_world();
}

fn flame_shades(r: &mut Renderer) {
    use voxelcraft::atmosphere::{encode, linear};
    let mut mob = Mob::new(MobKind::Zombie, DVec3::NEG_Z * 3., 0.);
    mob.burning = true;
    mob.tick_count = 4;
    let mut body = EntityMesh::default();
    model::build(&[mob], DVec3::ZERO, Vec3::NEG_Z, 64., 0., &mut body);
    // Frame two is full RGBA on fire_0, the blue channel of fire_1.
    // Give both the same colour, reached by decoding heat zero on fire_1.
    let rgba = [255, 75, 15, 255];
    let layer = tex::FIRE_0 + 2;
    r.set_pack_textures(&[art(layer, vec![rgba; 256]), art(tex::FIRE_1, vec![[0, 0, 128, 255]; 256])], 0);
    let [.., first, second] = body.as_chunks::<6>().0 else { panic!("missing fire") };
    let [lo, hi] = layer.to_le_bytes();
    let ordinary = model::EntityVertex { torch: [255, 2, lo, hi], ..first[0] };
    let sample = |r: &mut Renderer, p: &FrameParams, v| {
        let mut mesh = EntityMesh::default();
        mesh.extend([[-1., -1., -3.], [1., -1., -3.], [0., 1., -3.]].map(|pos| model::EntityVertex {
            pos,
            uv: [0.5; 2],
            ..v
        }));
        r.set_entities(&mesh, None);
        pixel(&capture(r, p), 192, 96, 54)
    };
    let south = 0.4 + 0.6 * 0.7 / 1.53f32.sqrt();
    let inline = |cardinal| custom_frame("none", cardinal, serde_json::json!({}));
    let base = linear([1., 75. / 255., 15. / 255.]);
    for (mut p, up, face) in
        [(inline("default"), 1., south), (inline("nether"), 0.4 + 0.6 / 1.53f32.sqrt(), south), (scene(), 1., 1.)]
    {
        p.enhanced_graphics = false;
        p.effects = Effects::all(Quality::Off);
        p.forward = Vec3::NEG_Z;
        // Distinguish world up from the camera's up axis.
        p.view_effect = Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2);
        for (v, shade) in [(first[0], up), (second[0], up), (ordinary, face)] {
            let got = sample(r, &p, v);
            let want = encode(base.map(|c| c * shade)).map(|c| (c * 255.).round() as u8);
            assert!(
                got.iter().zip(want).all(|(&a, b)| a.abs_diff(b) <= 2),
                "{:?} {:?}: {got:?}, expected {want:?}",
                p.dimension,
                v.torch
            );
        }
    }
    if r.effects_supported {
        // In a built-in dimension all three faces have the same shade.
        // Only the flame material should make this later frame bloom.
        let mut p = scene();
        p.effects = Effects::all(Quality::Off);
        p.effects.bloom = Quality::Medium;
        let full = sample(r, &p, first[0]);
        let packed = sample(r, &p, second[0]);
        let control = sample(r, &p, ordinary);
        assert!(full.iter().zip(packed).all(|(&a, b)| a.abs_diff(b) <= 2), "{full:?} vs {packed:?}");
        assert!(full[1].saturating_sub(control[1]) > 10, "fire {full:?} vs ordinary {control:?}");
    }
    r.set_pack_textures(&[], 0);
}
