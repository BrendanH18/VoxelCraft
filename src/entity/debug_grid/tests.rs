//! A debug world's entities: `DebugLevelSource.spawnOriginalMobs` in Java
//! 26.4.1.

use glam::DVec3;

use super::*;
use crate::color::DyeColor;
use crate::entity::{Ctx, PlayerId, Target, targets::Key};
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
    let mut giants = e.mobs.iter().filter(|m| m.kind == MobKind::Giant);
    let giant = giants.next().unwrap();
    assert_eq!(giant.pos, DVec3::new(-40.0, 70.0, -80.0));
    assert_eq!(giant.shown_name(), "Giant");
    assert_eq!((giant.body_yaw, giant.head_yaw), (portal_travel::yaw_of_java(0.0), 0.0));
    assert!(!giant.baby && giants.next().is_none());
}

/// A mob's coat, by kind, and what it wears and holds.
fn dress(m: &Mob) -> String {
    let coats = (
        m.animal.as_ref().map(|a| a.variant),
        m.aquatic.as_ref().map(|a| a.variant),
        m.mount.as_ref().map(|s| (s.variant, s.marking)),
        m.wool_color,
    );
    format!("{coats:?} {} {:?} {}", m.size, m.weapon_item(), m.equipment.is_empty())
}

/// `EntityType.create` runs no `finalizeSpawn`: those of the lower row are
/// all grown, nobody has arms or armor, and each is in its kind's default
/// coat (`defineSynchedData`; a cat's is black), whatever the world's seed.
#[test]
fn they_are_as_their_type_makes_them() {
    let made = |seed| {
        let mut e = Entities::new(seed);
        e.place_debug_grid();
        for m in &e.mobs {
            assert_eq!(m.baby, m.pos.y == 76.0, "{:?}", m.kind);
            assert!(m.equipment.is_empty() && m.weapon_item().is_none(), "{:?}", m.kind);
        }
        let of = |kind| e.mobs.iter().find(|m| m.kind == kind).unwrap();
        assert_eq!(of(MobKind::Horse).mount.as_ref().map(|s| (s.variant, s.marking)), Some((0, 0)));
        assert_eq!(of(MobKind::Cat).animal.as_ref().map(|a| CAT_VARIANTS[a.variant as usize]), Some("black"));
        assert_eq!(of(MobKind::Axolotl).aquatic.as_ref().map(|a| a.variant), Some(0));
        // A white kob, though this game's old fish of variant 0 is another.
        let kob = of(MobKind::TropicalFish).aquatic.as_ref().and_then(|a| a.tropical);
        assert_eq!(kob, Some(crate::content::fish_variant::Tropical::default()));
        assert_eq!((of(MobKind::Horse).health, of(MobKind::SkeletonHorse).health), (53.0, 15.0));
        assert_eq!((of(MobKind::Sheep).wool_color, of(MobKind::Slime).size), (DyeColor::White, 1));
        e.mobs.iter().map(dress).collect::<Vec<_>>()
    };
    let first = made(1);
    for seed in 2..12 {
        assert_eq!(made(seed), first);
    }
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
                    "{:?} {} {} {} {} {} {} {}",
                    m.kind,
                    dress(m),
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

/// A world whose chunks all run, a survival player standing among the grid.
fn running() -> (crate::physics::test_util::Grid, Ctx) {
    let player = Target::new(PlayerId::HOST, DVec3::new(-26.0, 70.0, -44.0), false);
    let ctx = Ctx {
        players: vec![player],
        daylight: 1.0,
        spawn_light: crate::simulation::lighting::SpawnLight::DAY,
        spawning: false,
        raining: false,
        dimension: crate::world::terrain::Dimension::Overworld,
    };
    (crate::physics::test_util::Grid::flat(1), ctx)
}

/// `LivingEntity.baseTick` runs `tickDeath` whatever its AI: what `/kill`
/// ended lies down and is gone after 20 ticks, once time runs again.
#[test]
fn what_a_kill_ends_is_gone_a_second_later() {
    let (world, ctx) = running();
    let mut e = Entities::new(1);
    e.place_debug_grid();
    let (all, places) = (e.mobs.len(), |e: &Entities| {
        let mut all: Vec<_> = e.mobs.iter().map(|m| format!("{:?} {} {}", m.kind, m.pos, m.health)).collect();
        all.sort();
        all
    });
    let i = e.mobs.iter().position(|m| m.kind == MobKind::Cow && !m.baby).unwrap();
    let at = e.mobs[i].pos;
    let mut expected = places(&e);
    expected.retain(|m| *m != format!("Cow {at} 10"));
    assert!(e.kill_target(Key::Mob(i)));
    for _ in 0..19 {
        e.update(0.05, &world, &ctx);
    }
    // Still falling over, where it stood.
    let cow = e.mobs.iter().find(|m| m.kind == MobKind::Cow && !m.baby).expect("not gone yet");
    assert!(cow.pos == at && cow.dying.is_some_and(|t| t > 0.9), "{:?}", cow.dying);
    for _ in 0..3 {
        e.update(0.05, &world, &ctx);
    }
    assert_eq!((e.mobs.len(), places(&e)), (all - 1, expected));
}

/// So does the red of a hit nothing is safe from, and the cooldown after it
/// (`invulnerableTime`).
#[test]
fn a_hit_that_lands_wears_off() {
    let (world, ctx) = running();
    let mut e = Entities::new(1);
    e.place_debug_grid();
    let i = e.mobs.iter().position(|m| m.kind == MobKind::Cow && !m.baby).unwrap();
    let at = e.mobs[i].pos;
    let cause = Cause::new(crate::simulation::damage::DamageType::OutOfWorld, "fell out of the world");
    assert!(!e.hurt_target(Key::Mob(i), 1.0, Cause::MAGIC));
    assert!(e.hurt_target(Key::Mob(i), 1.0, cause));
    assert!(e.mobs[i].hurt > 0.0 && e.mobs[i].damage_cooldown > 0);
    for _ in 0..21 {
        e.update(0.05, &world, &ctx);
    }
    let cow = &e.mobs[i];
    assert_eq!((cow.kind, cow.pos, cow.health), (MobKind::Cow, at, 9.0));
    assert_eq!((cow.hurt, cow.damage_cooldown), (0.0, 0));
}

/// `setNoAi` and `setPermanentlyInvulnerable`: a minute beside a player
/// leaves all of them as they were.
#[test]
fn time_does_nothing_to_them() {
    let (world, ctx) = running();
    let mut e = Entities::new(1);
    e.place_debug_grid();
    let state = |e: &Entities| {
        let mut all: Vec<_> = e
            .mobs
            .iter()
            .map(|m| {
                let looks = (m.yaw, m.head_yaw, m.baby, m.age, m.size, m.dying, m.persistent);
                format!("{:?} {} {} {} {looks:?}", m.kind, m.pos, m.health, m.shown_name())
            })
            .collect();
        all.sort();
        all
    };
    let before = state(&e);
    for _ in 0..1_200 {
        e.update(0.05, &world, &ctx);
    }
    assert_eq!(state(&e), before);
}

#[test]
fn debug_map_entities_are_named_invulnerable_and_start_empty() {
    let mut e = Entities::new(1);
    e.place_debug_grid();
    assert_eq!(e.displays.len(), 5);
    for (id, pos) in debug_world::entity_grid() {
        let Some(kind) = crate::entity::display::Kind::from_id(id) else { continue };
        let d = e.displays.iter().find(|d| d.kind() == kind).unwrap();
        assert_eq!(d.pos, pos);
        assert_eq!(d.rotation, [0.; 2]);
        assert_eq!(d.tag(false).boolean("Invulnerable"), Some(true));
        assert_eq!(d.name.as_ref().unwrap().as_str().to_lowercase().replace(' ', "_"), id);
        assert!(!d.name_visible());
    }
}

/// Hanging entities, projectiles, what is over in a
/// moment, and what the game hasn't got.
#[rustfmt::skip]
const LEFT_OUT: [&str; 36] = [
    "area_effect_cloud", "arrow", "breeze_wind_charge", "dragon_fireball", "egg",
    "ender_dragon", "ender_pearl", "evoker_fangs", "experience_bottle", "experience_orb",
    "eye_of_ender", "falling_block", "fireball", "firework_rocket", "glow_item_frame",
    "ice_ball", "item", "item_frame", "leash_knot", "lightning_bolt",
    "llama_spit", "mannequin", "ominous_item_spawner", "painting", "splash_potion",
    "lingering_potion", "shulker_bullet", "small_fireball", "snowball", "spawner_minecart",
    "spectral_arrow", "trident", "wind_charge", "wither_skull", "player",
    "fishing_bobber",
];
