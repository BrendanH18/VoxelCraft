//! v1.5 Track 1: wolf coats spawn by biome (naturally, in packs and from
//! spawn eggs with the `wolf/variant` component), pass to pups, survive a
//! save and reach LAN guests.

use glam::{DVec3, IVec3};

use crate::content::wolf_variant::WolfVariant;
use crate::entity::monster_spawns::PackGroup;
use crate::entity::{Entities, Mob, MobKind, PlayerId};
use crate::inventory::{Stack, components, stack_from_str, stack_to_string};
use crate::world::terrain::Biome;

/// Each variant's biomes, and a few that select none (pale).
const BIOMES: &[(Biome, WolfVariant)] = &[
    (Biome::Forest, WolfVariant::Woods),
    (Biome::Grove, WolfVariant::Snowy),
    (Biome::SnowyTaiga, WolfVariant::Ashen),
    (Biome::OldGrowthPineTaiga, WolfVariant::Black),
    (Biome::OldGrowthSpruceTaiga, WolfVariant::Chestnut),
    (Biome::Jungle, WolfVariant::Rusty),
    (Biome::BambooJungle, WolfVariant::Rusty),
    (Biome::SparseJungle, WolfVariant::Rusty),
    (Biome::Savanna, WolfVariant::Spotted),
    (Biome::SavannaPlateau, WolfVariant::Spotted),
    (Biome::WindsweptSavanna, WolfVariant::Spotted),
    (Biome::Badlands, WolfVariant::Striped),
    (Biome::ErodedBadlands, WolfVariant::Striped),
    (Biome::WoodedBadlands, WolfVariant::Striped),
    (Biome::Taiga, WolfVariant::Pale),
    (Biome::Plains, WolfVariant::Pale),
    (Biome::OldGrowthBirchForest, WolfVariant::Pale),
];

/// A floor of stone in one biome.
struct In(Biome);

impl crate::physics::BlockSource for In {
    fn block(&self, p: IVec3) -> Option<crate::world::block::Block> {
        Some(if p.y < 0 { crate::world::block::Block::STONE } else { crate::world::block::Block::AIR })
    }
    fn block_biome(&self, _p: IVec3) -> Option<Biome> {
        Some(self.0)
    }
}

/// `Wolf.finalizeSpawn`: a natural wolf takes its biome's coat, and the
/// rest of its pack the first one's (`WolfPackData`), wherever they stand.
#[test]
fn natural_wolves_take_their_biomes_coat_and_packs_share_it() {
    for &(biome, variant) in BIOMES {
        let mut e = Entities::new(3);
        e.spawn_natural(MobKind::Wolf, DVec3::new(0.5, 64.0, 0.5), biome, &mut PackGroup::default());
        assert_eq!(e.mobs[0].wolf_variant(), variant, "{biome:?}");
    }
    let mut e = Entities::new(4);
    let mut pack = PackGroup::default();
    e.spawn_natural(MobKind::Wolf, DVec3::new(0.5, 64.0, 0.5), Biome::Forest, &mut pack);
    for _ in 0..3 {
        e.spawn_natural(MobKind::Wolf, DVec3::new(0.5, 64.0, 0.5), Biome::Taiga, &mut pack);
    }
    assert!(e.mobs.iter().all(|m| m.wolf_variant() == WolfVariant::Woods), "the pack is the first wolf's coat");
}

/// A spawn egg runs `finalizeSpawn` (the biome's coat), then
/// `applyComponentsFromItemStack` sets the egg's `wolf/variant`, on a wolf
/// from a block and on the pup an egg makes from a wolf; the component is
/// saved with the stack.
#[test]
fn spawn_eggs_pick_the_biome_coat_or_their_wolf_variant() {
    let egg = crate::content::spawn_egg::egg(MobKind::Wolf).unwrap();
    let mut e = Entities::new(5);
    for &(biome, variant) in BIOMES {
        let i = e.spawn_from_egg(&In(biome), MobKind::Wolf, IVec3::ZERO, true, false).unwrap();
        assert_eq!(e.mobs[i].wolf_variant(), variant, "{biome:?}");
    }
    for v in WolfVariant::ALL {
        let stack = components::with_wolf_variant(Stack::new(egg, 1), Some(v));
        assert_eq!(components::wolf_variant(&stack), Some(v));
        let back = stack_from_str(&stack_to_string(Some(stack))).unwrap().unwrap();
        assert_eq!(back, stack, "{v:?} survives a save");
        let i = e.spawn_from_egg_stack(&In(Biome::Forest), MobKind::Wolf, Some(&back), IVec3::ZERO, true, false);
        assert_eq!(e.mobs[i.unwrap()].wolf_variant(), v);
    }
    // On a wolf: its pup, with the egg's coat over the parent's.
    let mut e = Entities::new(6);
    e.spawn(MobKind::Wolf, DVec3::new(0.5, 0.0, 0.5));
    e.mobs[0].set_wolf_variant(WolfVariant::Ashen);
    let pup = e.spawn_baby_from_egg(0, egg).unwrap();
    assert!(e.mobs[pup].is_baby());
    assert_eq!(e.mobs[pup].wolf_variant(), WolfVariant::Ashen, "the parent's coat");
    let striped = components::with_wolf_variant(Stack::new(egg, 1), Some(WolfVariant::Striped));
    let pup = e.spawn_baby_from_egg_in(0, &striped, None).unwrap();
    assert_eq!(e.mobs[pup].wolf_variant(), WolfVariant::Striped, "the egg's coat");
    // Other mobs ignore the component.
    assert_eq!(components::wolf_variant(&Stack::new(egg, 1)), None);
}

/// `Wolf.getBreedOffspring`: the pup takes either parent's coat at random,
/// never another.
#[test]
fn pups_take_either_parents_coat() {
    let mut e = Entities::new(7);
    for (i, v) in [WolfVariant::Rusty, WolfVariant::Snowy].into_iter().enumerate() {
        e.spawn(MobKind::Wolf, DVec3::new(0.5 + i as f64, 0.0, 0.5));
        e.mobs[i].set_wolf_variant(v);
        e.mobs[i].animal.as_mut().unwrap().owner = Some(PlayerId::HOST);
    }
    e.ensure_mob_ids();
    let mut seen = [0; 2];
    for _ in 0..200 {
        let pup = e.animal_child(0, 1);
        assert_eq!(pup.kind, MobKind::Wolf);
        match pup.wolf_variant() {
            WolfVariant::Rusty => seen[0] += 1,
            WolfVariant::Snowy => seen[1] += 1,
            other => panic!("a {other:?} pup"),
        }
    }
    assert!(seen.iter().all(|&n| n > 60), "both parents' coats, about evenly: {seen:?}");
}

/// The coat is saved with the wolf (its saved `variant`), restored on
/// load, and pale in a save from before it was written; a guest draws the
/// host's coat and its anger.
#[test]
fn coats_survive_a_save_and_reach_lan_guests() {
    for v in WolfVariant::ALL {
        let mut m = Mob::new(MobKind::Wolf, DVec3::ZERO, 0.0);
        m.set_wolf_variant(v);
        let saved = crate::entity::nether::save_mob(&m);
        let back = crate::entity::nether::load_mob(&saved).unwrap();
        assert_eq!(back.wolf_variant(), v, "{v:?}");
        // A LAN guest's copy.
        let mut guest = Mob::new(MobKind::Wolf, DVec3::ZERO, 0.0);
        guest.apply_look(&m.look());
        assert_eq!(guest.wolf_variant(), v, "{v:?} on a guest");
        assert!(!guest.wolf_angry());
    }
    // A whole level's wolves through the entity save.
    let mut e = Entities::new(8);
    for (i, v) in WolfVariant::ALL.into_iter().enumerate() {
        e.spawn(MobKind::Wolf, DVec3::new(i as f64 * 2.0 + 0.5, 0.0, 0.5));
        e.mobs[i].set_wolf_variant(v);
    }
    let mut back = Entities::new(9);
    back.load_nether_mobs(&e.nether_mobs_to_string());
    let coats: Vec<_> = back.mobs.iter().map(Mob::wolf_variant).collect();
    assert_eq!(coats, WolfVariant::ALL.to_vec());
    // A wolf saved before coats were written.
    let mut old = crate::entity::nether::save_mob(&Mob::new(MobKind::Wolf, DVec3::ZERO, 0.0));
    old["animal"].as_object_mut().unwrap().remove("variant");
    assert_eq!(crate::entity::nether::load_mob(&old).unwrap().wolf_variant(), WolfVariant::Pale);
    // An angry wolf's look carries it.
    let mut angry = Mob::new(MobKind::Wolf, DVec3::ZERO, 0.0);
    angry.provoked = 20.0;
    let mut guest = Mob::new(MobKind::Wolf, DVec3::ZERO, 0.0);
    guest.apply_look(&angry.look());
    assert!(guest.wolf_angry());
    angry.provoked = 0.0;
    guest.apply_look(&angry.look());
    assert!(!guest.wolf_angry());
}
