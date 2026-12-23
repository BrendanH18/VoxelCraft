//! v1.14 Track 19: what rolls, hangs and stands against Java 26.4.1: every
//! box, pivot, turn, net and scale of the models
//! (`tests/fixtures/java/26.4.1/standing_models.json`, written by Java's
//! own `LayerDefinitions`), and what of an allay and a vex is see-through.

use glam::DVec3;

use super::super::build;
use super::super::rig::Bone;
use super::land_air_tests::{java, ours};
use super::*;
use skins::blended::{BLENDED_MATERIAL, Mode};

fn models() -> serde_json::Value {
    serde_json::from_str(include_str!("../../../../tests/fixtures/java/26.4.1/standing_models.json")).unwrap()
}

/// The minecart, the armor stand (without the hat its model hides), the
/// lead's knot, the end crystal and the charged creeper's armour are
/// Java's, box by box.
#[test]
fn standing_models_are_java_s_box_by_box() {
    let mut models = models();
    // The crystal's cages shrink one inside the other.
    for part in models["end_crystal#main"]["parts"].as_array_mut().unwrap() {
        let bone = match part["part"].as_str().unwrap() {
            "outer_glass" => crystal::GLASS,
            "outer_glass/inner_glass" => crystal::INNER,
            "outer_glass/inner_glass/cube" => crystal::CORE,
            _ => crystal::BASE,
        };
        assert_eq!(part["scale"][0].as_f64().unwrap() as f32, crystal::SCALE[bone]);
        part["scale"] = serde_json::json!([1, 1, 1]);
    }
    let hat = |p: &serde_json::Value| p["part"] == "head/hat";
    models["armor_stand#main"]["parts"].as_array_mut().unwrap().retain(|p| !hat(p));
    for (layer, bones, scale, grow) in [
        ("minecart#main", carts::BONES, 1.0, 0.0),
        ("armor_stand#main", stand::BONES, 1.0, 0.0),
        ("leash_knot#main", stand::KNOT, 1.0, 0.0),
        // Java's end crystal texture is twice its layer's size.
        ("end_crystal#main", crystal::BONES, 2.0, 0.0),
        ("creeper#armor", hostile::CREEPER_BONES, 1.0, 2.0),
    ] as [(&str, &'static [Bone], f32, f32); 5]
    {
        let mut mine = ours(bones, 0..bones.len(), scale);
        let (want, _) = java(&models, layer);
        for mut b in want {
            // `hostile::power` grows the creeper's own boxes.
            assert_eq!(b.numbers[6..9], [grow; 3], "{layer}");
            b.numbers[6..9].fill(0.0);
            let i = mine.iter().position(|p| p.is(&b)).unwrap_or_else(|| panic!("{layer}: no {b:?} in {mine:#?}"));
            mine.swap_remove(i);
        }
        assert!(mine.is_empty(), "{layer}: more than Java's: {mine:?}");
    }
}

fn drawn(m: &Mob) -> EntityMesh {
    let mut out = EntityMesh::default();
    build(std::slice::from_ref(m), DVec3::new(0.0, 65.0, 0.0), Vec3::X, 64.0, 0.4, &mut out);
    out
}

/// `AllayModel` and `VexModel` are drawn with `entityTranslucent`: what
/// their textures leave half clear, the allay's robe and wings and the
/// vex's tail and wings, is mixed over what is behind, by the texture's own
/// alpha, and the rest of them stays among the solid boxes.
#[test]
fn robes_and_wings_are_see_through() {
    for (kind, t) in [(MobKind::Allay, skins::land_air::ALLAY), (MobKind::Vex, skins::VEX)] {
        let m = Mob::new(kind, DVec3::new(6.0, 64.0, 0.0), 0.7);
        let mesh = drawn(&m);
        let (solid, clear) = (mesh.skinned(), mesh.translucent());
        assert!(!solid.is_empty() && !clear.is_empty(), "{kind:?}");
        assert!(clear.iter().all(|v| v.torch[1] == BLENDED_MATERIAL && v.torch[2] == Mode::Mix as u8), "{kind:?}");
        let img = &skins::textures()[usize::from(t)];
        let partly = img.px.iter().filter(|p| (1..255).contains(&p[3])).count();
        assert!(partly > 40, "{kind:?}: {partly} texels let some through");
        // No box left among the solid ones shows such a texel: the solid
        // pass would draw it whole.
        let [x, y] = skins::ORIGINS[usize::from(t)].map(f32::from);
        for b in solid {
            for quad in b.expand().collect::<Vec<_>>().chunks(6) {
                let us = || quad.iter().map(|v| v.uv[0] - x);
                let vs = || quad.iter().map(|v| v.uv[1] - y);
                let (u0, u1) = (us().fold(f32::MAX, f32::min), us().fold(0.0, f32::max));
                let (v0, v1) = (vs().fold(f32::MAX, f32::min), vs().fold(0.0, f32::max));
                for v in v0.floor() as i32..v1.ceil() as i32 {
                    for u in u0.floor() as i32..u1.ceil() as i32 {
                        let a = img.get(u, v)[3];
                        assert!(a == 0 || a == 255, "{kind:?}: texel {u},{v} is {a}");
                    }
                }
            }
        }
    }
    // Everything else sorts as it did: a mob with nothing see-through
    // leaves the blended list alone.
    for kind in [MobKind::Cow, MobKind::Mooshroom, MobKind::Creeper] {
        assert!(drawn(&Mob::new(kind, DVec3::new(6.0, 64.0, 0.0), 0.7)).translucent().is_empty(), "{kind:?}");
    }
}

/// `CreeperPowerLayer`: a charged creeper wears its own boxes grown by two
/// pixels, added over it at half brightness whatever the light.
#[test]
fn a_charged_creeper_wears_its_armour() {
    let mut m = Mob::new(MobKind::Creeper, DVec3::new(6.0, 64.0, 0.0), 0.7);
    let plain = drawn(&m);
    m.lightning_charged = true;
    let mesh = drawn(&m);
    assert_eq!(mesh.skinned(), plain.skinned(), "the creeper itself is as it was");
    let armour = mesh.translucent();
    assert!(armour.len() >= 6 * 6 * 6, "{}", armour.len());
    for v in armour {
        assert_eq!((v.torch[1], v.torch[2]), (BLENDED_MATERIAL, Mode::Add as u8));
        assert_eq!((v.color, v.light[3]), ([128, 128, 128, 255], 255));
    }
    let top = |v: &mut dyn Iterator<Item = f32>| v.fold(f32::MIN, f32::max);
    let body = top(&mut plain.expanded().iter().map(|v| v.pos[1]));
    assert!((top(&mut armour.iter().map(|v| v.pos[1])) - body - 2.0 / 16.0).abs() < 1e-3);
}
