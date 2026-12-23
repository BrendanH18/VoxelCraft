//! v1.14 Track 8: the bodies' trails and the events' wire form, against
//! Java 26.4.1. The blocks, and what players do, are in
//! `tests/particles.rs`.

use std::sync::Arc;

use glam::{DVec3, IVec3};

use super::*;
use crate::entity::{Entities, MobKind, fireball::Fireball};
use crate::world::World;
use crate::world::chunk::ChunkData;

const HERE: DVec3 = DVec3::new(8.5, 150.0, 8.5);

fn world() -> World {
    let mut w = World::new_remote(Arc::new(crate::world::terrain::Generator::new(1)), 2);
    w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    w
}

/// `n` ticks of what `entities` give off for a view at `HERE`.
fn motes(w: &World, entities: &Entities, n: usize) -> Vec<Particle> {
    let mut system = System::new(6);
    let mut out = Vec::new();
    for _ in 0..n {
        system.entities(w, entities, &[HERE], Setting::All);
        out.extend(system.pool.iter().copied());
        system.clear();
    }
    out
}

fn count(motes: &[Particle], kind: Kind) -> usize {
    motes.iter().filter(|p| p.style == kind).count()
}

/// `PrimedTnt.tick`, `AbstractHurtingProjectile.tick` and `AbstractArrow
/// .tick`: smoke half a block over TNT, fireballs and skulls; four sparks
/// along a critical arrow's way, two motes in a tipped one's colour, one
/// from a spectral one, none from a plain one.
#[test]
fn fuses_fireballs_and_arrows_leave_their_trails() {
    let w = world();
    let mut e = Entities::new(1);
    e.prime_tnt(HERE.floor().as_ivec3(), false, None);
    let tnt = e.tnt[0].pos;
    let smoke = motes(&w, &e, 1);
    assert_eq!(count(&smoke, Kind::Smoke), 1);
    assert_eq!(smoke[0].pos, tnt + DVec3::Y * 0.5);
    e.tnt.clear();
    e.fireballs.push(Fireball::new(HERE, DVec3::X));
    e.wither_skulls.push(crate::entity::wither::Skull::new(HERE, DVec3::X, false, None));
    assert_eq!(count(&motes(&w, &e, 1), Kind::Smoke), 2);
    e.fireballs.clear();
    e.wither_skulls.clear();
    // An arrow a block a tick to the east.
    e.shoot_arrow(HERE, DVec3::X, 1.0, false);
    let a = &mut e.arrows[0];
    (a.previous_pos, a.pos) = (HERE, HERE + DVec3::X);
    a.critical = false;
    assert!(motes(&w, &e, 1).is_empty(), "a plain arrow leaves nothing");
    e.arrows[0].critical = true;
    let crit = motes(&w, &e, 1);
    // `CritParticle` ticks once as it is made, so from where it began.
    assert_eq!(crit.iter().map(|p| p.origin.x - HERE.x).collect::<Vec<_>>(), [0.0, 0.25, 0.5, 0.75]);
    assert!(crit.iter().all(|p| p.style == Kind::Crit && p.velocity.x < 0.0), "thrown back");
    e.arrows[0].critical = false;
    e.arrows[0].potion = Some(crate::potion::Potion::from_id("poison").unwrap());
    let tipped = motes(&w, &e, 50);
    assert_eq!(count(&tipped, Kind::Effect), 100);
    let tint = e.arrows[0].tip_colour().unwrap().map(|c| f32::from(c) / 255.0);
    assert!(tipped.iter().all(|p| p.color[..3] == tint));
    e.arrows[0].potion = None;
    e.arrows[0].spectral = true;
    assert_eq!(count(&motes(&w, &e, 50), Kind::Effect), 50);
    // Out of sight, nothing.
    e.arrows[0].pos.z += 40.0;
    assert!(motes(&w, &e, 5).is_empty());
}

/// `Projectile.addBubbleParticles`: four bubbles behind anything thrown
/// through water.
#[test]
fn projectiles_leave_bubbles_in_water() {
    let mut w = world();
    let mut e = Entities::new(1);
    e.shoot_arrow(HERE, DVec3::X, 1.0, false);
    e.arrows[0].critical = false;
    (e.arrows[0].previous_pos, e.arrows[0].pos) = (HERE, HERE + DVec3::X * 0.4);
    assert_eq!(count(&motes(&w, &e, 1), Kind::Bubble), 0);
    w.set_block(HERE.floor().as_ivec3(), Block::WATER);
    assert_eq!(count(&motes(&w, &e, 1), Kind::Bubble), 4);
}

/// The mobs' own: `GlowSquid.aiStep`, `Witch.aiStep`, `Breeze.tick`,
/// `Warden.clientDiggingParticles` and `WitherBoss.aiStep`.
#[test]
fn mobs_give_off_their_own_motes() {
    let mut w = world();
    let ground = HERE.floor().as_ivec3() - IVec3::Y;
    w.set_block(ground, Block::STONE);
    let alone = |kind: MobKind| {
        let mut e = Entities::new(1);
        e.spawn(kind, HERE);
        e.mobs[0].previous_pos = HERE;
        e
    };
    // One a tick, within 0.6 of its width and up its height and more.
    let glow = motes(&w, &alone(MobKind::GlowSquid), 100);
    assert_eq!(count(&glow, Kind::Glow), 100);
    assert!(glow.iter().all(|p| (p.pos.x - HERE.x).abs() <= 0.48 + 1e-9));
    // One tick in 1,333, ten or more at once.
    let witch = motes(&w, &alone(MobKind::Witch), 20_000);
    let bursts = count(&witch, Kind::Witch) as f64 / 15.0;
    assert!((7.0..40.0).contains(&bursts), "{bursts}");
    // Three heads.
    assert_eq!(count(&motes(&w, &alone(MobKind::Wither), 1), Kind::Smoke), 3);
    // A crumb of the ground a tick, twenty sliding, none off the ground.
    let mut breeze = alone(MobKind::Breeze);
    assert_eq!(motes(&w, &breeze, 1).len(), 1);
    breeze.mobs[0].breeze.as_mut().unwrap().pose = crate::entity::breeze::Pose::Sliding;
    assert_eq!(motes(&w, &breeze, 1).len(), 20);
    breeze.mobs[0].pos.y += 2.0;
    breeze.mobs[0].previous_pos = breeze.mobs[0].pos;
    assert!(motes(&w, &breeze, 1).is_empty());
    // Thirty a tick over the first 4.5 seconds of digging in.
    use crate::entity::warden::{Action, DIGGING, STANDING};
    let mut warden = alone(MobKind::Warden);
    let dig = |e: &mut Entities, pose: u8, ticks: u16| {
        let s = e.mobs[0].warden.as_mut().unwrap();
        (s.pose, s.action) = (pose, Some((Action::Dig, ticks)));
    };
    dig(&mut warden, DIGGING, 89);
    assert_eq!(motes(&w, &warden, 1).len(), 30);
    dig(&mut warden, DIGGING, 90);
    assert!(motes(&w, &warden, 1).is_empty());
    dig(&mut warden, STANDING, 5);
    assert!(motes(&w, &warden, 1).is_empty());
}

/// `LivingEntity.tickEffects`: one tick in four a particle within the body,
/// thrown at (1, 1, 1): the coloured swirl, or the effect's own
/// (`MobEffect`'s `ParticleOptions` constructor): infested, slime, cobweb,
/// small gust, and the two omens.
#[test]
fn effects_with_a_particle_of_their_own_show_it() {
    use crate::item::Item;
    use crate::simulation::effects::{Effect, Effects};
    let crumb = |item: Item| item.icon_layer().map_or(Texture::Block(Block::COBWEB), Texture::Item);
    let slime = crumb(Item::SLIME_BALL);
    let web = crumb(Item::from_block(Block::COBWEB));
    for (effect, kind, texture) in [
        (Effect::Speed, Some(Kind::Effect), None),
        (Effect::Infested, Some(Kind::Infested), None),
        (Effect::WindCharged, Some(Kind::SmallGust), None),
        (Effect::RaidOmen, Some(Kind::RaidOmen), None),
        (Effect::TrialOmen, Some(Kind::TrialOmen), None),
        (Effect::Oozing, None, Some(slime)),
        (Effect::Weaving, None, Some(web)),
    ] {
        let mut effects = Effects::default();
        effects.add(effect, 0, 20_000);
        let mut system = System::new(4);
        let mut seen = Vec::new();
        for _ in 0..2000 {
            system.effects(HERE, &effects, Setting::All);
            seen.extend(system.pool.iter().copied());
            system.clear();
        }
        assert!((420..580).contains(&seen.len()), "{effect:?}: {} in 2000 ticks", seen.len());
        for p in &seen {
            let off = p.pos - HERE;
            assert!(off.x.abs() <= 0.3 && off.z.abs() <= 0.3 && (0.0..=1.8).contains(&off.y), "{effect:?} {off}");
            assert!(kind.is_none_or(|k| p.style == k), "{effect:?} {:?}", p.style);
            assert!(texture.is_none_or(|t| p.texture == t), "{effect:?}");
        }
        // Given a motion, a swirl spreads at its full speed; a crumb keeps
        // all of a particle's own (`SlimeProvider`), not an item's tenth.
        let quick = seen.iter().map(|p| p.velocity.with_y(0.0).length()).sum::<f64>() / seen.len() as f64;
        match effect {
            Effect::WindCharged => assert_eq!(quick, 0.0),
            _ => assert!((0.04..0.2).contains(&quick), "{effect:?} {quick}"),
        }
    }
}

/// The order guests are sent, and every event through their wire form.
#[test]
fn events_reach_a_guest_as_they_were() {
    for (i, event) in Event::ALL.into_iter().enumerate() {
        assert_eq!(event as usize, i, "{event:?}");
        let sent = Request::Event { pos: HERE, event, data: 0x1_ff40 };
        let wire: serde_json::Value = serde_json::from_str(&sent.to_json().unwrap().to_string()).unwrap();
        let Some(Request::Event { pos, event: back, data }) = Request::from_json(&wire) else { panic!("{wire}") };
        assert_eq!((pos, back, data), (HERE, event, 0x1_ff40));
    }
    use serde_json::json;
    // Nothing unknown, out of range or endless gets in.
    let at = [8.5, 150.0, 8.5];
    assert!(Request::from_json(&json!({"t": "ev", "p": at, "k": Event::ALL.len(), "d": 0})).is_none());
    assert!(Request::from_json(&json!({"t": "ev", "p": at, "k": 0, "d": -1})).is_none());
    assert!(Request::from_json(&json!({"t": "ev", "p": [1.0e9, 0.0, 0.0], "k": 0, "d": 0})).is_none());
    let blocks = json!({"t": "bs", "p": at, "b": 1, "n": 60_000, "s": [900.0, 0.0, 0.0], "v": 900.0});
    match Request::from_json(&blocks) {
        None => {}
        Some(Request::Blocks { count, spread, speed, .. }) => {
            assert!(count <= 375 && spread.x <= 16.0 && speed <= 4.0, "{count} {spread} {speed}");
        }
        other => panic!("{other:?}"),
    }
}

/// Every type's options as guests are sent them, and nothing outside Java's
/// codecs' bounds.
#[test]
fn options_reach_a_guest_as_they_were() {
    let far = DVec3::new(1.5, 2.5, -3.5);
    for detail in [
        Detail::Dust { color: [1.0, 0.5, 0.0], to: None, scale: 2.0 },
        Detail::Dust { color: [1.0, 0.5, 0.0], to: Some([0.0, 0.25, 1.0]), scale: 0.5 },
        Detail::Roll(1.5),
        Detail::Delay(20),
        Detail::Power(0.5),
        Detail::Target { to: far, ticks: 40 },
        Detail::Geyser { water: 4, burst: 1.5 },
        Detail::Pop(0.5),
        Detail::Radius(0.5),
    ] {
        let sent = Request::Burst(Burst::new(Kind::Smoke, HERE, 1).with(detail));
        let wire: serde_json::Value = serde_json::from_str(&sent.to_json().unwrap().to_string()).unwrap();
        let Some(Request::Burst(back)) = Request::from_json(&wire) else { panic!("{wire}") };
        assert_eq!(back.detail, Some(detail));
    }
    let bent = |x: serde_json::Value| {
        let mut wire = Request::Burst(Burst::new(Kind::GeyserPlume, HERE, 1)).to_json().unwrap();
        wire["x"] = x;
        match Request::from_json(&wire) {
            Some(Request::Burst(b)) => b.detail,
            _ => None,
        }
    };
    use serde_json::json;
    assert_eq!(bent(json!(["g", 5_000_000, 900.0])), Some(Detail::Geyser { water: 64, burst: 16.0 }));
    assert_eq!(bent(json!(["o", 7.0])), Some(Detail::Pop(1.0)));
    assert_eq!(bent(json!(["g", -1, 1.0])), None);
}

/// `BubbleColumnUpParticle.tick`: as it leaves the water a bubble pops as
/// often as its option says, with its own sound (`HALF_POP` in a column).
#[test]
fn a_columns_bubbles_pop_at_the_surface() {
    use crate::event_cues::Cue;
    let mut w = world();
    let cell = HERE.floor().as_ivec3();
    w.set_block(cell, Block::WATER);
    for (chance, few, many) in [(0.0, 0, 0), (0.5, 15, 45), (1.0, 60, 60)] {
        let mut system = System::new(8);
        let mut b = Burst::new(Kind::BubbleColumnUp, cell.as_dvec3() + DVec3::new(0.5, 0.8, 0.5), 60);
        b.velocity = DVec3::Y * 0.04;
        system.burst(b.with(Detail::Pop(chance)), Setting::All);
        let (mut pops, mut sounds) = (0, 0);
        for _ in 0..200 {
            system.tick(&w, Setting::All);
            pops += system.pool.iter().filter(|p| p.style == Kind::BubblePop && p.age == 0).count();
            for s in system.block_sounds.drain(..) {
                assert_eq!((s.cue, s.volume, s.pitch), (Cue::BubbleColumnBubblePop, 1.0, 1.0));
                assert!((s.pos.y - f64::from(cell.y + 1)).abs() < 0.1, "at the surface: {}", s.pos);
                sounds += 1;
            }
        }
        assert!((few..=many).contains(&pops), "{chance}: {pops}");
        assert!(sounds <= pops && (sounds > 0) == (pops > 0));
        assert_eq!(system.pool.iter().count(), 0);
    }
}

/// However much data an event carries, what it makes is bounded.
#[test]
fn no_event_makes_more_than_java_does() {
    let mut w = world();
    let cell = HERE.floor().as_ivec3();
    w.set_block(cell, Block::STONE);
    for event in Event::ALL {
        for data in [0, 1, 200, 0xff_ffff, u32::MAX] {
            let mut system = System::new(3);
            system.request(Request::event(cell, event, data), Setting::All, &w);
            assert!(system.pool.iter().count() <= 750, "{event:?} {data}: {}", system.pool.iter().count());
            // A geyser goes on for a second: its water is bounded too.
            for _ in 0..25 {
                system.tick(&w, Setting::All);
            }
            assert!(system.pool.iter().count() <= 2000, "{event:?} {data}: {}", system.pool.iter().count());
        }
    }
}

/// A sampled cell that gives nothing off costs a look in a table: a whole
/// tick's samples over plain stone and air, and none of them allocates or
/// touches the pool.
#[test]
fn cells_with_nothing_to_give_make_nothing() {
    let mut w = world();
    let cell = HERE.floor().as_ivec3();
    let mut system = System::new(3);
    for b in [Block::STONE, Block::AIR, Block::DIRT, Block::GLASS, Block::PLANKS] {
        w.set_block(cell, b);
        for _ in 0..2000 {
            system.animate_block(&w, cell, Setting::All);
        }
        assert_eq!(system.pool.iter().count(), 0, "{b:?}");
    }
}
