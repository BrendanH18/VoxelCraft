//! A debug world's entities: `DebugLevelSource.spawnOriginalMobs` in Java
//! 26.4.1.

use glam::DVec3;

use super::*;
use crate::simulation::damage::Cause;

#[test]
fn every_mob_and_vehicle_has_its_place() {
    let mut e = Entities::new(1);
    let left_out: Vec<_> =
        debug_world::entity_grid().filter(|&(id, at)| !e.exhibit(id, at)).map(|(id, _)| id).collect();
    // What is left has no entity of its own here.
    assert_eq!(left_out, LEFT_OUT);
    let kinds = MobKind::ALL.iter().filter(|k| e.mobs.iter().any(|m| m.kind == **k)).count();
    assert_eq!(kinds, MobKind::ALL.len(), "every kind of mob");

    let cow = |y: f64| e.mobs.iter().find(|m| m.kind == MobKind::Cow && m.pos.y == y).unwrap();
    // The 32nd type: 2 columns west, 6 rows north.
    assert_eq!(cow(70.0).pos, DVec3::new(-24.0, 70.0, -40.0));
    assert!(!cow(70.0).baby && cow(76.0).baby && cow(76.0).age_locked);
    assert_eq!((cow(76.0).pos.x, cow(76.0).pos.z), (-24.0, -40.0));
    let young = e.mobs.iter().filter(|m| m.pos.y == 76.0).count();
    assert_eq!(young, HAVE_YOUNG.len());
    assert!(e.mobs.iter().all(|m| m.exhibit && m.persistent && m.name.as_str().is_some()));
    let name = |kind| e.mobs.iter().find(|m| m.kind == kind).unwrap().shown_name();
    assert_eq!((name(MobKind::Cow), name(MobKind::ZombifiedPiglin)), ("Cow".into(), "Zombified Piglin".into()));
}

/// `setPermanentlyInvulnerable`, and that it is kept: `/kill` alone ends one.
#[test]
fn nothing_but_a_kill_hurts_them_and_they_stay_so() {
    let mut e = Entities::new(1);
    e.place_debug_grid();
    let state = |e: &Entities| {
        let mut all: Vec<_> = e
            .mobs
            .iter()
            .map(|m| {
                format!(
                    "{:?} {} {} {} {} {} {}",
                    m.kind,
                    m.pos,
                    m.health,
                    m.shown_name(),
                    m.exhibit,
                    m.baby,
                    m.age_locked
                )
            })
            .collect();
        all.sort();
        all
    };
    let before = state(&e);
    let mut rng = crate::entity::Rng::new(5);
    for m in &mut e.mobs {
        m.hit_cause = Some(Cause::MAGIC);
        assert!(!m.damage(10_000.0, None, &mut rng), "{:?}", m.kind);
        assert!(!m.blast(10_000.0, DVec3::ZERO, &mut rng), "{:?}", m.kind);
        m.hit_cause = None;
    }
    assert_eq!(state(&e), before);

    let mut props = Default::default();
    e.save_props(&mut props);
    let mut loaded = Entities::new(2);
    loaded.load_props(&props);
    assert_eq!(state(&loaded), before);
    assert_eq!(loaded.minecarts.len(), 29, "22 boats and rafts, 6 minecarts and a cushion");
    assert_eq!((loaded.decor.len(), loaded.tnt.len(), loaded.crystals.len()), (1, 1, 1));

    let pig = loaded.mobs.iter_mut().find(|m| m.kind == MobKind::Pig).unwrap();
    pig.hit_cause = Some(Cause::GENERIC_KILL);
    assert!(pig.damage(f32::MAX, None, &mut rng));
}

/// Hanging entities, projectiles, displays and markers, what is over in a
/// moment, and what the game hasn't got.
#[rustfmt::skip]
const LEFT_OUT: [&str; 42] = [
    "area_effect_cloud", "arrow", "block_display", "breeze_wind_charge", "dragon_fireball", "egg",
    "ender_dragon", "ender_pearl", "evoker_fangs", "experience_bottle", "experience_orb",
    "eye_of_ender", "falling_block", "fireball", "firework_rocket", "giant", "glow_item_frame",
    "ice_ball", "interaction", "item", "item_display", "item_frame", "leash_knot", "lightning_bolt",
    "llama_spit", "mannequin", "marker", "ominous_item_spawner", "painting", "splash_potion",
    "lingering_potion", "shulker_bullet", "small_fireball", "snowball", "spawner_minecart",
    "spectral_arrow", "text_display", "trident", "wind_charge", "wither_skull", "player",
    "fishing_bobber",
];
