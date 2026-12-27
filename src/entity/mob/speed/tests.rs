//! `movement_speed` on mobs: nothing changes for an ordinary mob, and a
//! changed attribute changes how far every kind gets.

use glam::DVec3;

use super::*;
use crate::entity::attributes::{Modifier, by_id};
use crate::entity::custom::tests::{define, name_all};
use crate::entity::intent::{Intent, Spot};
use crate::entity::{Ctx, Entities, PlayerId, Target};
use crate::physics::test_util::Grid;

const AT: DVec3 = DVec3::new(0.5, 0.0, 0.5);

fn one(kind: MobKind) -> Entities {
    let mut e = Entities::new(11);
    e.spawn(kind, AT);
    name_all(&mut e);
    e
}

/// The factors are exactly 1, not merely close, for a fresh mob of every
/// kind, so each mover computes what it did before the factor was there.
#[test]
fn an_ordinary_mobs_speed_is_unchanged_to_the_bit() {
    for kind in MobKind::ALL {
        let mut e = one(kind);
        let m = &mut e.mobs[0];
        for in_water in [false, true] {
            m.in_water = in_water;
            assert_eq!((m.changed_speed(), m.speed_ratio(), m.flying_ratio()), (1.0, 1.0, 1.0), "{kind:?}");
        }
        let add = f64::from(m.speed_add());
        let base = goals::movement_speed(kind);
        assert_eq!(m.based_speed_factor(), if base > 0.0 { (base + add) / base } else { 1.0 }, "{kind:?}");
        // Another attribute's change, or this one set to what it was.
        let mut health = Box::<crate::entity::attributes::Attributes>::default();
        health.set_base(by_id("max_health").unwrap(), 40.0);
        m.attributes = Some(health);
        assert_eq!(m.changed_speed(), 1.0, "{kind:?}");
        let own = m.speed_base();
        m.attributes.as_mut().unwrap().set_base(by_id("movement_speed").unwrap(), own);
        assert_eq!(m.changed_speed(), 1.0, "{kind:?}");
    }
}

/// Each kind's base is Java's (`attributes::kind_base`, from the 26.4 jar),
/// and where a mover's own table differs from it the difference is known.
#[test]
fn every_kinds_base_is_javas() {
    let d = by_id("movement_speed").unwrap();
    for kind in MobKind::ALL {
        let e = one(kind);
        let m = &e.mobs[0];
        let java = attributes::kind_base(kind.name(), d).unwrap_or(d.default);
        assert_eq!(kind_speed(kind), if is_sized(kind) { kind_speed(kind) } else { java }, "{kind:?}");
        let rolled =
            is_sized(kind) || crate::entity::mounts::equine(kind) || matches!(kind, MobKind::Panda | MobKind::Ravager);
        if !rolled {
            assert_eq!(m.speed_base(), java, "{kind:?}");
            assert_eq!(m.attribute_holder().default_base(d), Some(java), "{kind:?}");
        }
    }
}

/// How far a mob gets toward a place 60 blocks off in five seconds, once it
/// has started.
fn distance(e: &mut Entities, world: &Grid) -> f64 {
    let uuid = e.mobs[0].uuid;
    let from = e.mobs[0].pos;
    e.mobs[0].persistent = true;
    let to = DVec3::new(from.x + 60.0, from.y, from.z);
    // A villager and a trader stroll at half their attribute, and overshoot
    // their path's corners at more than all of it. A frog and a nautilus at
    // half would be under the 0.003 a tick Java rounds to nothing.
    let m = &e.mobs[0];
    let slow = matches!(m.kind, MobKind::Frog | MobKind::Nautilus | MobKind::ZombieNautilus);
    let speed = if m.speed_base() >= 0.5 && !slow { 0.5 } else { 1.0 };
    e.set_mob_intent(uuid, Intent::MoveTo { to: Spot::At(to), speed, within: 1.0 }).unwrap();
    let c = Ctx::overworld(vec![Target::new(PlayerId::HOST, DVec3::new(0.0, 0.0, 40.0), false)], 0.0);
    for _ in 0..20 {
        e.update(0.05, world, &c);
    }
    let start = e.mobs[0].pos;
    for _ in 0..100 {
        e.update(0.05, world, &c);
    }
    (e.mobs[0].pos - start).with_y(0.0).length()
}

/// Every kind with navigation goes further with its attribute raised by half
/// and less far with it halved. The kinds that move by another attribute, or
/// by their own numbers, don't.
#[test]
fn a_changed_attribute_changes_how_far_a_mob_gets() {
    use MobKind as K;
    let world = Grid::flat(0);
    let mut water = Grid::flat(-20);
    for x in -10..=70 {
        for z in -12..=12 {
            for y in -20..1 {
                water.set(glam::IVec3::new(x, y, z), crate::world::block::Block::WATER);
            }
        }
    }
    // Flyers and hoppers of their own, and the kinds intents refuse.
    let skip = |k: K| {
        matches!(
            k,
            K::Bat | K::Phantom | K::Vex | K::Squid | K::GlowSquid | K::Shulker | K::Wither | K::Ghast | K::HappyGhast
        )
    };
    let mut wrong = Vec::new();
    for kind in K::ALL.into_iter().filter(|&k| !skip(k)) {
        let swims = kind.is_aquatic() || crate::entity::nautilus::is_nautilus(kind);
        let world = if swims { &water } else { &world };
        let run = |factor: f64| {
            let mut e = one(kind);
            if swims {
                e.mobs[0].pos.y = -6.0;
            }
            if factor != 1.0 {
                let base = e.mobs[0].speed_base();
                let mut a = Box::<crate::entity::attributes::Attributes>::default();
                a.set_base(by_id("movement_speed").unwrap(), base * factor);
                e.mobs[0].attributes = Some(a);
            }
            distance(&mut e, world)
        };
        let (slow, own, fast) = (run(0.5), run(1.0), run(1.5));
        // Java flies by `flying_speed`.
        let right = if matches!(kind, K::Bee | K::Allay | K::Parrot) {
            (fast - own).abs() < own * 0.35
        } else {
            fast > own * 1.1 && slow < own * 0.9
        };
        if own <= 0.8 || !right {
            wrong.push(format!("{kind:?}: {slow} {own} {fast}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A modifier `/attribute` adds counts like the base, on top of Speed.
#[test]
fn modifiers_and_effects_combine_as_javas() {
    let mut e = one(MobKind::Zombie);
    let m = &mut e.mobs[0];
    let d = by_id("movement_speed").unwrap();
    let mut a = Box::<crate::entity::attributes::Attributes>::default();
    a.add_modifier(d, Modifier { id: "t:a".into(), amount: 0.23, operation: Operation::AddValue });
    a.add_modifier(d, Modifier { id: "t:b".into(), amount: 0.5, operation: Operation::AddMultipliedTotal });
    m.attributes = Some(a);
    assert!((m.changed_speed() - 3.0).abs() < 1e-6, "{}", m.changed_speed());
    // The top of Java's range moves it at the highest speed the game takes.
    m.attributes.as_mut().unwrap().set_base(d, 1024.0);
    assert_eq!(m.changed_speed(), MAX_SPEED / m.speed_base());
}

/// A custom mob's `speed` on land, in the air, on a horse and on a cube.
#[test]
fn a_definitions_speed_moves_it() {
    let world = Grid::flat(0);
    let run = |kind: MobKind, name: &str, speed: f64| {
        let id = format!("{name}_{}", (speed * 1000.0) as u32);
        let json = format!(r#"{{"name": "A", "base": "{}", "speed": {speed}}}"#, kind.name().replace(' ', "_"));
        let def = define(&id, &json);
        let mut e = Entities::new(11);
        let i = e.spawn_custom(def, AT);
        name_all(&mut e);
        // The same roll whatever the file says.
        let d = by_id("movement_speed").unwrap();
        let base = e.mobs[i].attribute_holder().default_base(d).unwrap();
        (distance(&mut e, &world), base)
    };
    for (kind, name) in
        [(MobKind::Zombie, "zombie"), (MobKind::Cow, "cow"), (MobKind::Horse, "horse"), (MobKind::Bee, "bee")]
    {
        let own = kind_speed(kind);
        let ((slow, _), (fast, base)) = (run(kind, name, own * 0.5), run(kind, name, own * 1.5));
        assert!((base - own * 1.5).abs() < 1e-9, "{kind:?}: {base}");
        assert!(fast > slow * 1.5, "{kind:?}: {slow} {fast}");
    }
    // A slime's number is for a large one: smaller pieces keep the ratio.
    let def = define("quick_slime", r#"{"name": "A", "base": "slime", "speed": 0.9}"#);
    let mut e = Entities::new(11);
    let i = e.spawn_custom(def, AT);
    for (size, speed) in [(4, 0.9), (2, 0.6), (1, 0.45)] {
        e.mobs[i].set_size(size);
        assert!((e.mobs[i].custom_speed_base() - speed).abs() < 1e-6, "{size}");
    }
    // A mob that stands still: 0 is allowed, and stops it.
    let (still, _) = run(MobKind::Zombie, "still", 0.0);
    assert_eq!(still, 0.0);
}
