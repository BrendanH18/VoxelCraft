//! v1.0 second gap round R12: the dragon's wings and bite as Java 26.3's
//! `EnderDragon.aiStep` deals them (`knockBack`, `hurt`), on players and
//! mobs, and `EnderDragonFight.tick`'s 20-tick player scan.

use glam::{DVec3, IVec3};

use super::{Dragon, EndGen, Fight, Phase, Strike, TICK};
use crate::entity::crystal::Crystals;
use crate::entity::{Ctx, Entities, EntityEvent, Mob, MobKind, PlayerId, Rng, Target};
use crate::knockback::Push;
use crate::physics::BlockSource;
use crate::world::block::Block;

struct Air;
impl BlockSource for Air {
    fn block(&self, _p: IVec3) -> Option<Block> {
        Some(Block::AIR)
    }
}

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

/// Feet just under the first wing's box: inside its reach (grown 4
/// sideways and moved 2 down), outside the other wing's and the bite's.
fn under_wing(d: &Dragon) -> DVec3 {
    let (_, min, max) = d.parts[1];
    DVec3::new((min.x + max.x) / 2.0, min.y - 3.0, (min.z + max.z) / 2.0)
}

#[test]
fn the_wings_push_as_entity_push_then_hurt_with_javas_knockback() {
    let mut d = flying();
    let at = under_wing(&d);
    let mut events = Vec::new();
    d.hit_players(&ctx(vec![Target::new(PlayerId::HOST, at, true)]), FAR, &[], &mut events);
    let strike = d.strikes[0];
    // `entity.push(xd / dd * 4, 0.2F, zd / dd * 4)` from the body's centre.
    let centre = d.parts[0];
    let (xd, zd) = (at.x - (centre.1.x + centre.2.x) / 2.0, at.z - (centre.1.z + centre.2.z) / 2.0);
    let dd = (xd * xd + zd * zd).max(0.1);
    let push = DVec3::new(xd / dd * 4.0, f64::from(0.2f32), zd / dd * 4.0);
    assert!((strike.wing_push(at) - push).length() < 1e-12);
    assert_eq!(events.len(), 3, "{events:?}");
    assert_eq!(events[0], EntityEvent::PlayerPushed { player: PlayerId::HOST, motion: strike.wing_push(at) });
    let EntityEvent::PlayerHit { damage, java: Some(hit), .. } = &events[1] else { panic!("{events:?}") };
    assert_eq!(*damage, 5.0);
    // R12b: the hit makes the dragon the player's `lastHurtByMob`.
    assert_eq!(events[2], EntityEvent::OwnerHurt { player: PlayerId::HOST, attacker: super::DRAGON_UID });
    // `mobAttack(dragon)`: `hurtServer`'s 0.4 away from the dragon.
    assert_eq!(hit.pushes, [Some(Push::hurt(d.pos, at)), None]);

    // Perched, the wings only push.
    let mut perched = flying();
    perched.phase = Phase::SittingScanning;
    let mut events = Vec::new();
    perched.hit_players(&ctx(vec![Target::new(PlayerId::HOST, at, true)]), FAR, &[], &mut events);
    assert!(matches!(events[..], [EntityEvent::PlayerPushed { .. }]), "{events:?}");

    // Hurt recently (`wasHurtRecently`): nothing at all.
    let mut hurt = flying();
    hurt.immune = (5, 1.0);
    let mut events = Vec::new();
    hurt.hit_players(&ctx(vec![Target::new(PlayerId::HOST, at, true)]), FAR, &[], &mut events);
    assert!(events.is_empty() && hurt.strikes.is_empty());
}

#[test]
fn the_bite_lands_beside_the_wings_from_the_heads_last_place() {
    let mut d = flying();
    let at = under_wing(&d);
    // The head's box before this tick, around the player's feet.
    let bites = [(at - DVec3::splat(0.5), at + DVec3::splat(0.5)), FAR[0]];
    let mut events = Vec::new();
    d.hit_players(&ctx(vec![Target::new(PlayerId::HOST, at, true)]), bites, &[], &mut events);
    let damages: Vec<f32> = events
        .iter()
        .filter_map(|e| if let EntityEvent::PlayerHit { damage, .. } = e { Some(*damage) } else { None })
        .collect();
    // The wing's 5 first, then the head's 10 (which the hurt cooldown
    // turns into the 5 more), where the bite used to replace the wings.
    assert_eq!(damages, [5.0, 10.0]);
    assert!(matches!(events[0], EntityEvent::PlayerPushed { .. }));
}

#[test]
fn the_wings_reach_mobs() {
    let mut e = Entities::new(1);
    let id = e.wild_dragons.spawn(DVec3::new(0.5, 40.0, 0.5), 0.0);
    let d = &mut e.wild_dragons.dragons.iter_mut().find(|w| w.id == id).unwrap().dragon;
    d.phase = Phase::HoldingPattern;
    let at = under_wing(d);
    d.hit_players(&ctx(Vec::new()), FAR, &[], &mut Vec::new());
    let strike: Strike = d.strikes[0];
    let mut cow = Mob::new(MobKind::Cow, at, 0.0);
    cow.on_ground = false;
    e.mobs.push(cow);
    let mut shulker = Mob::new(MobKind::Shulker, at + DVec3::X * 0.1, 0.0);
    shulker.on_ground = false;
    e.mobs.push(shulker);
    let mut events = Vec::new();
    e.dragon_strikes(&mut events);
    assert!(e.wild_dragons.dragons[0].dragon.strikes.is_empty(), "drained");
    let m = &e.mobs[0];
    assert_eq!(m.health, 5.0, "the wing's 5");
    // The push added 4 / d sideways and 0.2 up, then `hurtServer`'s 0.4
    // halved it and pushed away from the dragon.
    let pushed = strike.wing_push(at);
    let mut jitter = || 0.5;
    let after = crate::knockback::apply(pushed, Push::hurt(strike.pos, at), 0.0, false, &mut jitter).unwrap();
    assert!((m.vel / crate::knockback::TICK_RATE - after).length() < 1e-9, "{:?} vs {after:?}", m.vel);
    // A shulker isn't moved, but is hurt.
    assert_eq!(e.mobs[1].vel, DVec3::ZERO);
    assert!(e.mobs[1].health < 30.0);
}

/// `EnderDragonFight.tick` lists its players every 20 ticks; the dragon
/// keeps ticking under the `DRAGON` ticket until the scan after the last
/// one left.
#[test]
fn the_fight_runs_on_until_its_next_player_scan() {
    let end = EndGen::new(5);
    let mut fight = Fight::new(&end);
    let mut crystals = Crystals::default();
    let mut rng = Rng::new(3);
    let mut events = Vec::new();
    let ticks = |f: &Fight| f.dragon.as_ref().unwrap().ticks;
    let here = ctx(vec![Target::new(PlayerId::HOST, DVec3::new(0.5, 70.0, 0.5), true)]);
    let gone = ctx(Vec::new());
    // No other ticket keeps the dragon's chunk ticking.
    fight.dragon_ticking = false;
    // A player arrives: nothing until the first scan, on the 20th tick.
    for _ in 0..19 {
        fight.update(TICK, &Air, &here, &mut rng, &mut crystals, &mut events);
    }
    assert_eq!(ticks(&fight), 0);
    fight.update(TICK, &Air, &here, &mut rng, &mut crystals, &mut events);
    assert_eq!(ticks(&fight), 1);
    for _ in 0..5 {
        fight.update(TICK, &Air, &here, &mut rng, &mut crystals, &mut events);
    }
    assert_eq!(ticks(&fight), 6);
    // The player leaves after the 25th tick: the list keeps them until the
    // scan on the 40th, through which the dragon ticks.
    for _ in 0..14 {
        fight.update(TICK, &Air, &gone, &mut rng, &mut crystals, &mut events);
    }
    assert_eq!(ticks(&fight), 20);
    for _ in 0..10 {
        fight.update(TICK, &Air, &gone, &mut rng, &mut crystals, &mut events);
    }
    assert_eq!(ticks(&fight), 20, "stopped at the scan that found no one");
    // A dragon outside the ticket's ticking chunks doesn't tick even then.
    fight.dragon.as_mut().unwrap().pos = DVec3::new(200.0, 70.0, 0.5);
    for _ in 0..40 {
        fight.update(TICK, &Air, &here, &mut rng, &mut crystals, &mut events);
    }
    assert_eq!(ticks(&fight), 20);
}

#[test]
fn a_far_player_doesnt_count() {
    let end = EndGen::new(5);
    let mut fight = Fight::new(&end);
    let mut crystals = Crystals::default();
    let mut rng = Rng::new(3);
    fight.dragon_ticking = false;
    // 192 blocks from (0, 128, 0), in three dimensions.
    let far = ctx(vec![Target::new(PlayerId::HOST, DVec3::new(0.0, 128.0 - 193.0, 0.0), true)]);
    for _ in 0..40 {
        fight.update(TICK, &Air, &far, &mut rng, &mut crystals, &mut Vec::new());
    }
    assert_eq!(fight.dragon.as_ref().unwrap().ticks, 0);
}
