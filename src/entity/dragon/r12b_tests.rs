//! v1.0 second gap round R12b: the wings' `getLastHurtByMobTimestamp() <
//! tickCount - 2` rule on players and mobs, and the breath cloud
//! (`AreaEffectCloud.serverTick`) on mobs as well as players.

use glam::DVec3;

use super::{BreathCloud, DRAGON_UID, Dragon, Phase};
use crate::entity::{Ctx, Entities, EntityEvent, Mob, MobKind, PlayerId, Rng, Target};

fn ctx(players: Vec<Target>) -> Ctx {
    Ctx {
        spawn_light: crate::simulation::lighting::SpawnLight::NIGHT,
        players,
        daylight: 0.0,
        spawning: false,
        raining: false,
        dimension: crate::world::terrain::Dimension::End,
    }
}

fn flying() -> Dragon {
    let mut d = Dragon::new(DVec3::new(0.5, 40.0, 0.5));
    d.phase = Phase::HoldingPattern;
    d
}

/// Where nothing of the dragon reaches.
const FAR: [(DVec3, DVec3); 2] = [(DVec3::splat(1e6), DVec3::splat(1e6 + 1.0)); 2];

/// Feet just under the first wing's box.
fn under_wing(d: &Dragon) -> DVec3 {
    let (_, min, max) = d.parts[1];
    DVec3::new((min.x + max.x) / 2.0, min.y - 3.0, (min.z + max.z) / 2.0)
}

fn hits(events: &[EntityEvent]) -> Vec<f32> {
    events
        .iter()
        .filter_map(|e| if let EntityEvent::PlayerHit { damage, .. } = e { Some(*damage) } else { None })
        .collect()
}

#[test]
fn the_wings_spare_a_player_a_mob_hurt_in_the_last_two_ticks() {
    let mut d = flying();
    let at = under_wing(&d);
    let here = || ctx(vec![Target::new(PlayerId::HOST, at, true)]);
    // Listed as hurt by a living attacker in the last two ticks: pushed only.
    let mut events = Vec::new();
    d.hit_players(&here(), FAR, &[PlayerId::HOST], &mut events);
    assert!(matches!(events[..], [EntityEvent::PlayerPushed { .. }]), "{events:?}");
    // A mob's hit earlier this tick counts too, if the player's hurt
    // cooldown takes it (R12c).
    let zombie_hit = |damage: f32| EntityEvent::PlayerHit {
        java: None,
        player: PlayerId::HOST,
        damage,
        knockback: glam::Vec3::ZERO,
        cause: crate::simulation::damage::Cause::mob("was slain by a zombie"),
    };
    let owner = EntityEvent::OwnerHurt { player: PlayerId::HOST, attacker: 7 };
    let mut events = vec![zombie_hit(3.0), owner];
    d.hit_players(&here(), FAR, &[], &mut events);
    assert_eq!(hits(&events), [3.0], "{events:?}");
    // R12c: a hit the cooldown refused (no harder than the last) doesn't.
    let mut cooling = Target::new(PlayerId::HOST, at, true);
    cooling.last_hurt = Some(4.0);
    let mut events = vec![zombie_hit(3.0), owner];
    d.hit_players(&ctx(vec![cooling]), FAR, &[], &mut events);
    assert_eq!(hits(&events), [3.0, 5.0], "{events:?}");
    // Otherwise the wing hurts, and the dragon is stamped as the attacker.
    let mut events = Vec::new();
    d.hit_players(&here(), FAR, &[], &mut events);
    assert_eq!(hits(&events), [5.0]);
    assert!(events.contains(&EntityEvent::OwnerHurt { player: PlayerId::HOST, attacker: DRAGON_UID }));
    // A refused hit (inside the hurt cooldown, no harder) stamps nothing.
    let mut cooling = Target::new(PlayerId::HOST, at, true);
    cooling.last_hurt = Some(10.0);
    let mut events = Vec::new();
    d.hit_players(&ctx(vec![cooling]), FAR, &[], &mut events);
    assert!(!events.iter().any(|e| matches!(e, EntityEvent::OwnerHurt { .. })), "{events:?}");

    // The list the entities hand the dragons: a `lastHurtByMobTimestamp`
    // two ticks old still spares the player, three ticks old doesn't. R12c:
    // only an accepted hit stamps it (the game calls
    // `note_player_mob_hurt_accepted`); a mob's aimed hit alone doesn't.
    let mut e = Entities::new(1);
    e.mob_hurt_player(PlayerId::HOST, 7);
    assert!(e.recent_mob_hurt().is_empty(), "refused hits don't stamp the timestamp");
    e.note_player_mob_hurt_accepted(PlayerId::HOST);
    assert_eq!(e.recent_mob_hurt(), [PlayerId::HOST]);
    for age in 1..=3 {
        *e.player_mob_hurt_age.get_mut(&PlayerId::HOST).unwrap() = age;
        assert_eq!(e.recent_mob_hurt().is_empty(), age > 2, "{age}");
    }
    // A PvP hit that landed stamps it too.
    let mut e = Entities::new(1);
    e.note_player_hurt_by_player(PlayerId::HOST, PlayerId(2));
    assert_eq!(e.recent_mob_hurt(), [PlayerId::HOST]);
}

#[test]
fn the_wings_spare_a_mob_a_mob_hurt_in_the_last_two_ticks() {
    let mut e = Entities::new(1);
    let id = e.wild_dragons.spawn(DVec3::new(0.5, 40.0, 0.5), 0.0);
    let d = &mut e.wild_dragons.dragons.iter_mut().find(|w| w.id == id).unwrap().dragon;
    d.phase = Phase::HoldingPattern;
    let at = under_wing(d);
    d.hit_players(&ctx(Vec::new()), FAR, &[], &mut Vec::new());
    // Two cows a mob hit for 1 (inside their hurt cooldown): one two ticks
    // ago, one three. Only the second takes the wing's 5 (4 more than the
    // 1 within the cooldown, which is why the cooldown alone didn't spare
    // the first).
    let mut rng = Rng::new(4);
    for (dx, ticks) in [(0.1, 2), (-0.1, 3)] {
        let mut cow = Mob::new(MobKind::Cow, at + DVec3::X * dx, 0.0);
        cow.on_ground = false;
        cow.damage(1.0, None, &mut rng);
        cow.hurt_by_mob_ticks = ticks;
        e.mobs.push(cow);
    }
    let mut events = Vec::new();
    e.dragon_strikes(&mut events);
    assert_eq!(e.mobs[0].health, 9.0, "spared");
    assert_eq!(e.mobs[1].health, 5.0, "hurt");
    assert_eq!(e.mobs[1].hurt_by_mob_ticks, 0, "the dragon is its `lastHurtByMob` now");
    assert_eq!(e.mobs[0].hurt_by_mob_ticks, 2);
}

/// Dragon's breath from a fireball (`INSTANT_DAMAGE` amplifier 1 at the
/// cloud's 0.5 scale): 6 to a cow, 15% of it to a witch, 4 health back to a
/// zombie; nothing during the 20-tick wait, and then only on ticks that
/// are multiples of 5.
#[test]
fn the_breath_harms_mobs_and_heals_the_undead_on_javas_cadence() {
    let mut e = Entities::new(2);
    let centre = DVec3::new(0.5, 10.0, 0.5);
    e.wild_dragons.clouds.push(BreathCloud::new(centre, 3.0, 0.0, 100, 6.0));
    for (uid, (kind, dx)) in [(MobKind::Cow, 1.0), (MobKind::Witch, -1.0), (MobKind::Zombie, 0.0), (MobKind::Cow, 8.0)]
        .into_iter()
        .enumerate()
    {
        let mut m = Mob::new(kind, centre + DVec3::X * dx, 0.0);
        m.on_ground = false;
        m.uid = 100 + uid as u32;
        e.mobs.push(m);
    }
    e.mobs[2].health = 10.0;
    let player = Target::new(PlayerId::HOST, centre + DVec3::Z, true);
    let mut first = None;
    for tick in 1..=24u32 {
        let mut events = Vec::new();
        let c = &mut e.wild_dragons.clouds[0];
        assert!(c.tick(&ctx(vec![player]), &mut events));
        e.breath_on_mobs(&mut events);
        if !hits(&events).is_empty() {
            first.get_or_insert(tick);
            assert!(tick.is_multiple_of(5), "{tick}");
        }
    }
    assert_eq!(first, Some(20), "Java's 20-tick wait");
    assert_eq!(e.mobs[0].health, 4.0, "a cow takes the 6");
    assert!((e.mobs[1].health - (26.0 - 0.9)).abs() < 1e-4, "a witch 15%: {}", e.mobs[1].health);
    assert_eq!(e.mobs[2].health, 14.0, "a zombie is healed 4");
    assert_eq!(e.mobs[3].health, 10.0, "outside the radius");
    assert_eq!(e.mobs[0].hurt_by_mob_ticks, 0);
    // Discarded `duration` ticks after the wait.
    let c = &mut e.wild_dragons.clouds[0];
    let mut alive = 24;
    while c.tick(&ctx(Vec::new()), &mut Vec::new()) {
        alive += 1;
    }
    assert_eq!(alive, 119, "ticks 1 to 119 of 20 + 100");
}

struct Air;
impl crate::physics::BlockSource for Air {
    fn block(&self, _p: glam::IVec3) -> Option<crate::world::block::Block> {
        Some(crate::world::block::Block::AIR)
    }
}

/// The dragon's server-side draws come from its own `LegacyRandomSource` in
/// `EnderDragon`'s order: `Mob.baseTick`'s `nextInt(1000)` (ambient sound),
/// `checkCrystals`' `nextInt(10)`, then the holding pattern's
/// `findNewTarget` (`nextInt(8)` for the turn, `nextFloat() * 20` for the
/// node's height).
#[test]
fn the_dragons_draws_follow_javas_order_from_its_own_random() {
    use crate::enchant::JavaRandom;
    let mut d = Dragon::seeded(DVec3::new(0.0, 100.0, 0.0), 42);
    let (mut fireballs, mut clouds) = (Vec::new(), Vec::new());
    let mut arena = super::Arena {
        fight: false,
        alive_crystals: 0,
        previously_killed: true,
        podium: glam::IVec3::ZERO,
        fireballs: &mut fireballs,
        clouds: &mut clouds,
        top: 256,
        floor: 0,
        griefing: true,
        recent_mob_hurt: &[],
        body: super::Hit::Dragon(super::Part::Body),
    };
    let mut shared = Rng::new(7);
    d.tick(
        &mut arena,
        &Air,
        &ctx(Vec::new()),
        &mut shared,
        &crate::entity::crystal::Crystals::default(),
        &mut Vec::new(),
    );
    assert!(d.path.is_some(), "a path round the ring");
    let mut java = JavaRandom::new(42);
    java.next_bounded(1000);
    java.next_bounded(10);
    let turned = java.next_bounded(8) == 0;
    java.next_float();
    assert_eq!(d.random.next_float(), java.next_float(), "four draws, in Java's order (turned: {turned})");
}

/// A fight's dragon flies the same way whatever the shared random stream
/// does (only its client-side growl draws from that): its choices are
/// seeded per fight, by the End's seed.
#[test]
fn a_fights_dragon_is_seeded_by_the_fight() {
    use crate::world::end::EndGen;
    let fly = |end_seed: u64, shared: u64| {
        let end = EndGen::new(end_seed);
        let mut fight = super::Fight::new(&end);
        fight.watchers = true;
        let mut crystals = crate::entity::crystal::Crystals::default();
        let mut rng = Rng::new(shared);
        let mut events = Vec::new();
        let here = ctx(vec![Target::new(PlayerId::HOST, DVec3::new(0.5, 70.0, 0.5), true)]);
        let mut track = Vec::new();
        for _ in 0..600 {
            fight.update(super::TICK, &Air, &here, &mut rng, &mut crystals, &mut events);
            events.clear();
            track.push(fight.dragon.as_ref().unwrap().pos);
        }
        track
    };
    assert_eq!(fly(5, 1), fly(5, 2), "the shared stream doesn't steer it");
    assert_ne!(fly(5, 1), fly(6, 1), "another End's seed does");
}
