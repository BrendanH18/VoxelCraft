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
