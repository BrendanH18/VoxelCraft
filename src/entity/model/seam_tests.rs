//! v1.14: what the tracks that textured the mobs left between them: a
//! custom mob's texture against the layers drawn over a coat, the layers a
//! wolf wears, and the mooshroom's mushrooms.

use super::*;
use crate::content::fish_variant::{Pattern, Tropical};
use crate::entity::PlayerId;
use crate::inventory::Stack;
use crate::item::Item;
use crate::mods::mobs::{self, textures};
use crate::world::block::Block;
use skins::NO_ORIGIN;

fn mob(kind: MobKind) -> Mob {
    let mut m = Mob::new(kind, DVec3::new(0.0, 0.0, 4.0), 0.0);
    m.in_water = true;
    m
}

fn one(item: Item) -> Stack {
    Stack::new(item, 1)
}

fn mesh(m: &Mob) -> EntityMesh {
    let mut out = EntityMesh::default();
    build(std::slice::from_ref(m), DVec3::ZERO, Vec3::Z, 100.0, 1.0, &mut out);
    out
}

/// A layer of a box, as the shader reads it.
fn origin(t: skins::Tex) -> u32 {
    let [x, y] = skins::ORIGINS[usize::from(t)].map(u32::from);
    x | y << 16
}

/// The shader stops at a box's first empty layer, and takes one whose first
/// layer is empty for a vertex of the flat path, which reads the atlas's top
/// left corner (the Ender Dragon's scales). No custom mob with a texture of
/// its own may draw either.
#[test]
fn no_box_of_a_mod_s_mob_has_an_empty_layer_below_another() {
    let mut mobs = Vec::new();
    for (i, kind) in MobKind::ALL.into_iter().enumerate().filter(|(_, k)| *k != MobKind::Wither) {
        let file = serde_json::json!({"name": "A", "base": kind.name().replace(' ', "_")}).to_string();
        let def = mobs::register("seam", &format!("m{i}"), &file).unwrap();
        for baby in [false, true] {
            if let Some([w, h]) = textures::size(kind, baby) {
                textures::supply(def, baby, [w, h], vec![200u8; w * h * 4]).unwrap();
                mobs.push((def, baby));
            }
        }
    }
    assert!(mobs.len() > 100, "{}", mobs.len());
    assert_eq!(textures::layout(8192).left_out, 0);
    for (def, baby) in mobs {
        for look in 0..12u8 {
            let mut m = mob(def.base);
            m.baby = baby;
            if let Some(s) = &mut m.mount {
                (s.variant, s.marking) = (look % 4, look % 5);
                if look % 2 == 1 {
                    s.slots[0] = Some(one(Item::SADDLE));
                    s.slots[1] = Some(one(Item::DIAMOND_HORSE_ARMOR));
                }
            }
            if let Some(t) = m.aquatic.as_mut().filter(|_| def.base == MobKind::TropicalFish) {
                let pattern = Pattern::ALL[usize::from(look)];
                t.tropical = Some(Tropical { pattern, ..Tropical::from_old(look) });
            }
            if let Some(a) = &mut m.animal {
                a.owner = (look % 2 == 1).then_some(PlayerId::HOST);
            }
            m.custom = Some(Box::new(mobs::Custom::new(def)));
            let out = mesh(&m);
            for b in out.skinned() {
                let drawn = b.skins.iter().take_while(|&&s| s != NO_ORIGIN).count();
                let named = b.skins.iter().filter(|&&s| s != NO_ORIGIN).count();
                assert!(drawn > 0 && drawn == named, "{:?} baby {baby} look {look}: {:x?}", def.base, b.skins);
            }
        }
    }
}

/// A mod's horse keeps the armour it wears whatever markings its base
/// rolled, which its own texture leaves out.
#[test]
fn a_mod_s_marked_horse_wears_its_armour() {
    let def = mobs::register("seam", "pony", r#"{"name": "Pony", "base": "minecraft:horse"}"#).unwrap();
    let [w, h] = textures::size(MobKind::Horse, false).unwrap();
    textures::supply(def, false, [w, h], vec![200u8; w * h * 4]).unwrap();
    assert_eq!(textures::layout(8192).left_out, 0);
    let armour = |marking: u8| {
        let mut m = mob(MobKind::Horse);
        m.custom = Some(Box::new(mobs::Custom::new(def)));
        let s = m.mount.as_mut().unwrap();
        s.marking = marking;
        s.slots[1] = Some(one(Item::DIAMOND_HORSE_ARMOR));
        mesh(&m).skinned().iter().map(|b| b.skins).collect::<Vec<_>>()
    };
    let plain = armour(0);
    assert!(plain.iter().any(|s| s[1] != NO_ORIGIN), "armour over the coat");
    assert_eq!(armour(3), plain);
}

/// `WolfRenderer.getModelTint` darkens the wet wolf's own model.
/// `WolfCollarLayer` and `WolfArmorLayer` draw theirs in their own colours.
#[test]
fn a_wet_wolf_s_collar_and_armour_stay_as_bright() {
    let mut m = mob(MobKind::Wolf);
    m.animal.as_mut().unwrap().owner = Some(PlayerId::HOST);
    let dyed = crate::entity::wolf_armor::dye(one(Item::WOLF_ARMOR), &[crate::color::DyeColor::Orange]);
    m.wolf_armor.as_mut().unwrap().armor = Some(dyed.unwrap());
    let dry = mesh(&m);
    m.animal.as_mut().unwrap().wet = true;
    let wet = mesh(&m);
    assert_eq!(dry.skinned().len(), wet.skinned().len());
    let (mut coat, mut over) = (0, 0);
    for (d, w) in dry.skinned().iter().zip(wet.skinned()) {
        let t = (0..skins::COUNT as skins::Tex).find(|&t| origin(t) == d.skins[0]).unwrap();
        if matches!(skins::layer(t), skins::Layer::Coat { .. }) {
            assert_eq!((d.color[..3].to_vec(), w.color[..3].to_vec()), (vec![255; 3], vec![191; 3]));
            coat += 1;
        } else {
            assert_eq!(d.color, w.color, "{}", skins::java_path(t));
            over += 1;
        }
    }
    assert!(coat > 8 && over > 8, "{coat} {over}");
}

/// `MushroomCowMushroomLayer`: three of the variant's mushrooms, as blocks,
/// on a grown one, and nothing left in coloured boxes.
#[test]
fn a_mooshroom_carries_three_mushroom_blocks() {
    let mut m = mob(MobKind::Mooshroom);
    for brown in [false, true] {
        m.mooshroom.as_mut().unwrap().brown = brown;
        let out = mesh(&m);
        assert!(out.boxes().is_empty(), "plain boxes");
        let block = if brown { Block::BROWN_MUSHROOM } else { Block::RED_MUSHROOM };
        let placed = out.placed_blocks();
        assert_eq!(placed.iter().map(|b| b.block).collect::<Vec<_>>(), [block; 3]);
        // They stand upright: two rooted on its back (22 pixels up), one on
        // its skull (the same), all the block's own size.
        for b in placed {
            let at = |x, y, z| b.transform.transform_point3(Vec3::new(x, y, z));
            let (foot, top) = (at(0.5, 0.0, 0.5), at(0.5, 1.0, 0.5));
            assert!((top - foot).distance(Vec3::Y) < 1e-4, "{foot} {top}");
            assert!((1.2..1.55).contains(&foot.y), "{foot}");
        }
        // On the rump, over the shoulder and on the head, which looks along
        // the mob's yaw.
        let ahead = Vec3::new(m.yaw.cos(), 0.0, m.yaw.sin());
        let along = |b: &PlacedBlock| (b.transform.transform_point3(Vec3::splat(0.5)) - Vec3::Z * 4.0).dot(ahead);
        let along: Vec<f32> = placed.iter().map(along).collect();
        assert!(along[0] < -0.4 && along[1].abs() < 0.3 && along[2] > 0.5, "{along:?}");
    }
    m.baby = true;
    assert!(mesh(&m).placed_blocks().is_empty(), "a calf has none");
}

/// An invisible mooshroom's mushrooms go with it, and only outline while it
/// glows, as every glowing one's do.
#[test]
fn hidden_mushrooms_only_outline() {
    use crate::simulation::effects::Effect;
    let outline = |out: &EntityMesh| out.glow_verts().len() + out.glow_skinned().len();
    let mut m = mob(MobKind::Mooshroom);
    assert_eq!(outline(&mesh(&m)), 0);
    m.effects.add(Effect::Glowing, 0, 2000);
    let seen = mesh(&m);
    // Two crossed planes each, of two triangles.
    assert_eq!((seen.placed_blocks().len(), seen.glow_verts().len()), (3, 3 * 2 * 6));
    m.effects.add(Effect::Invisibility, 0, 2000);
    let hidden = mesh(&m);
    assert!(hidden.placed_blocks().is_empty() && hidden.skinned().is_empty() && hidden.boxes().is_empty());
    assert_eq!(outline(&hidden), outline(&seen));
    m.effects = Default::default();
    m.effects.add(Effect::Invisibility, 0, 2000);
    let gone = mesh(&m);
    assert_eq!(gone.placed_blocks().len() + outline(&gone), 0);
}

/// Every mob is drawn from the mob atlas or as a block or an item: none has
/// a coloured box left.
#[test]
fn no_mob_is_drawn_in_coloured_boxes() {
    let mut boxed = Vec::new();
    for kind in MobKind::ALL {
        for baby in [false, true] {
            let mut m = mob(kind);
            m.baby = baby;
            if !mesh(&m).boxes().is_empty() {
                boxed.push((kind, baby));
            }
        }
    }
    assert!(boxed.is_empty(), "{boxed:?}");
}
