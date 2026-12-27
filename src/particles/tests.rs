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

#[test]
fn invisible_blocks_have_no_mining_or_landing_dust() {
    let mut w = world();
    let cell = HERE.floor().as_ivec3();
    let mut system = System::new(31);
    for block in [Block::BARRIER, Block::LIGHT, Block::STRUCTURE_VOID] {
        w.set_block(cell, block);
        system.request(Request::Hit { cell, block, face: IVec3::Y }, Setting::All, &w);
        system.request(Request::Break { cell, block }, Setting::All, &w);
        assert_eq!(system.pool.iter().count(), 0);
        assert!(bodies::landing_dust(Some(block), HERE, 5.0).is_none());
    }
    system.request(Request::Break { cell, block: Block::STONE }, Setting::All, &w);
    assert!(system.pool.iter().next().is_some());
}

#[test]
fn held_markers_keep_the_viewer_and_actual_state_for_eighty_ticks() {
    use crate::entity::PlayerId;
    let mut w = World::new_remote(Arc::new(crate::world::terrain::Generator::new(1)), 2);
    let viewer = PlayerId(8);
    let center = DVec3::new(16.5, 144.5, 16.5);
    for b in [Block::BARRIER.with_water(true), Block(32712).with_water(true)] {
        w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(b)));
        let mut system = System::new(183);
        let other = if b.is_light() { Block::BARRIER } else { Block::LIGHT };
        system.animate_blocks_for(&w, center, Setting::Minimal, Some((viewer, other)), false);
        assert_eq!(system.pool.iter().count(), 0);
        system.animate_blocks_for(&w, center, Setting::Minimal, Some((viewer, b.base())), false);
        // The radius-16 samples all land inside this chunk. Some of
        // the radius-32 samples must land inside and some outside.
        assert!((668..1334).contains(&system.pool.iter().count()));
        for p in system.pool.iter() {
            assert_eq!(p.texture, Texture::Marker { block: b, viewer });
            assert_eq!(p.pos, p.origin + DVec3::splat(0.5));
            assert_eq!((p.size, p.lifetime, p.velocity, p.gravity, p.physics), (0.5, 80, DVec3::ZERO, 0.0, false));
        }
        for _ in 0..80 {
            system.pool.tick(&w);
        }
        assert!(system.pool.iter().next().is_some_and(|p| p.age == 80 && p.pos == p.previous));
        system.pool.tick(&w);
        assert_eq!(system.pool.iter().count(), 0);
    }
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

/// `Bee.tick` requests the same falling drop as `/particle falling_nectar`.
/// Its tiny collision box is independent of the sprite's size.
#[test]
fn bee_nectar_starts_falling_and_vanishes_on_landing() {
    let mut w = world();
    w.set_block(HERE.floor().as_ivec3() - IVec3::Y, Block::STONE);
    let mut system = System::new(11);
    let pos = HERE + DVec3::Y * 0.01;
    system.request(Request::Nectar { pos }, Setting::Minimal, &w);
    assert_eq!(system.pool.iter().count(), 0);
    system.request(Request::Nectar { pos }, Setting::All, &w);
    let p = system.pool.iter().next().unwrap();
    assert_eq!(p.style, Kind::FallingNectar);
    assert_eq!(p.texture, Texture::Cell(sheet::Set::Drip, 1));
    assert!((0.1..=0.2).contains(&p.size));
    assert_eq!(p.collision_size, 0.01);
    assert_eq!(p.color, [0.92, 0.782, 0.72, 1.0]);
    assert!((16..=80).contains(&p.lifetime));
    system.tick(&w, Setting::All);
    assert!((system.pool.iter().next().unwrap().pos.y - (pos.y - 0.007)).abs() < 1e-8);
    system.tick(&w, Setting::All);
    assert_eq!(system.pool.iter().count(), 0, "no landing sprite or splash");
}

/// `DripParticle.isGlowing`, set by the lava and tear providers only: what
/// hangs, falls or lies of them is lit as a full light would, honey's,
/// nectar's and water's by where they are.
#[test]
fn molten_drips_glow_and_the_others_do_not() {
    let mut system = System::new(4);
    let mut lit = |kind: Kind| system.make(kind, HERE, DVec3::ZERO).block_light(0.5);
    for kind in [Kind::LavaDrip, Kind::FallingLava, Kind::LandingLava, Kind::ObsidianTear, Kind::LandingTear] {
        assert_eq!(lit(kind), 1.0, "{kind:?}");
    }
    let dull = [Kind::DrippingWater, Kind::FallingWater, Kind::DrippingHoney, Kind::FallingHoney, Kind::LandingHoney];
    for kind in dull.into_iter().chain([Kind::FallingNectar, Kind::SporeFall]) {
        assert_eq!(lit(kind), 0.0, "{kind:?}");
    }
    let w = world();
    system.request(Request::Nectar { pos: HERE }, Setting::All, &w);
    assert_eq!(system.pool.iter().next().unwrap().block_light(0.5), 0.0, "a bee's");
}

/// `ParticleTypes.GLOW` and `VAULT_CONNECTION` are made whatever the
/// setting and from past 32 blocks (`overrideLimiter`); the rest of what the
/// same mobs and blocks give off isn't.
#[test]
fn types_that_ignore_the_setting_show_on_minimal_and_far_off() {
    let mut w = world();
    let mut e = Entities::new(1);
    let made = |e: &Entities, w: &World, from: DVec3, setting: Setting| {
        let mut system = System::new(6);
        for _ in 0..20 {
            system.entities(w, e, &[from], setting);
        }
        system.pool.iter().copied().collect::<Vec<_>>()
    };
    e.spawn(MobKind::GlowSquid, HERE);
    let far = HERE + DVec3::X * 60.0;
    for (from, setting) in [(HERE, Setting::Minimal), (far, Setting::All), (far, Setting::Minimal)] {
        assert_eq!(count(&made(&e, &w, from, setting), Kind::Glow), 20, "{from} {setting:?}");
    }
    assert!(made(&e, &w, HERE + DVec3::X * 140.0, Setting::All).is_empty());
    e.mobs.clear();
    e.spawn(MobKind::Wither, HERE);
    assert!(made(&e, &w, HERE, Setting::Minimal).is_empty());
    assert!(made(&e, &w, far, Setting::All).is_empty());
    // A vault with someone it is open for at hand.
    let cell = HERE.floor().as_ivec3() + IVec3::X * 2;
    use crate::world::{block::Facing, trial};
    w.set_block(cell, trial::vault_block(Facing::West, trial::VaultState::Active, false));
    let mut system = System::new(6);
    for _ in 0..60 {
        system.tick(&w, Setting::Minimal);
        system.block_entities(&w, &[HERE], Setting::Minimal);
    }
    let styles: Vec<Kind> = system.pool.iter().map(|p| p.style).collect();
    assert!(!styles.is_empty() && styles.iter().all(|&k| k == Kind::VaultConnection), "{styles:?}");
}

/// Level events whose particles ignore the 32-block limit are asked for
/// from as far.
#[test]
fn events_of_far_types_are_seen_from_afar() {
    for event in [Event::Cobweb, Event::OminousItem, Event::WaxOn, Event::Geyser] {
        assert_eq!(event.range(), 128.0, "{event:?}");
    }
    for event in [Event::Dispense, Event::Smash, Event::LeverOn] {
        assert_eq!(event.range(), 32.0, "{event:?}");
    }
}

/// `DragonDeathPhase.doClientTick`: an `EXPLOSION_EMITTER` every ten ticks
/// while a beaten dragon, its health held at 1, flies back to die.
#[test]
fn a_beaten_dragon_explodes_all_the_way_to_the_podium() {
    let w = world();
    let mut e = Entities::new(1);
    let made = |e: &Entities| {
        let mut system = System::new(6);
        let mut out = 0;
        for tick in 0..60 {
            if tick < 50 {
                system.entities(&w, e, &[HERE], Setting::All);
            }
            system.tick(&w, Setting::All);
            out += system.pool.iter().filter(|p| p.style == Kind::Explosion && p.age == 0).count();
        }
        out
    };
    let dragon = |phase: u8| format!(r#"[{{"pos": [8.5, 150.0, 8.5], "yaw": 0.0, "health": 1.0, "phase": {phase}}}]"#);
    // Six a tick for the eight ticks each of the five lasts.
    e.wild_dragons = crate::entity::dragon::Wild::load(&dragon(9));
    assert_eq!(e.wild_dragons.dragons.len(), 1);
    assert_eq!(made(&e), 5 * 48);
    e.wild_dragons = crate::entity::dragon::Wild::load(&dragon(0));
    assert_eq!(made(&e), 0);
}

/// `Breeze.emitJumpTrailParticles`: three crumbs a tick over the first five
/// ticks of a leap only, and again for the next.
#[test]
fn a_breeze_leaves_crumbs_as_it_leaps_off() {
    use crate::entity::breeze::Pose;
    let mut w = world();
    w.set_block(HERE.floor().as_ivec3() - IVec3::Y, Block::STONE);
    let mut e = Entities::new(1);
    e.spawn(MobKind::Breeze, HERE);
    let mut system = System::new(6);
    let mut leap = |e: &mut Entities, pose: Pose, ticks: usize| {
        e.mobs[0].breeze.as_mut().unwrap().pose = pose;
        for _ in 0..ticks {
            system.entities(&w, e, &[HERE], Setting::All);
        }
        let made = system.pool.iter().count();
        system.clear();
        made
    };
    assert_eq!(leap(&mut e, Pose::LongJumping, 3), 9);
    assert_eq!(leap(&mut e, Pose::LongJumping, 30), 6);
    assert_eq!(leap(&mut e, Pose::Standing, 1), 1);
    assert_eq!(leap(&mut e, Pose::LongJumping, 30), 15);
}

/// `Entity.canSpawnSprintParticle` with `Cat.isSprinting`: cats and
/// ocelots on the run throw up the ground like anyone.
#[test]
fn a_running_cat_kicks_up_the_ground() {
    let mut w = world();
    w.set_block(HERE.floor().as_ivec3() - IVec3::Y, Block::STONE);
    for kind in [MobKind::Ocelot, MobKind::Cat] {
        for running in [true, false] {
            let mut e = Entities::new(1);
            e.spawn(kind, HERE);
            e.mobs[0].previous_pos = HERE - DVec3::X * 0.2;
            // As a guest is told.
            e.mobs[0].apply_lan_look(&serde_json::json!({"look": {"feline": {"sprint": running}}}));
            assert_eq!(motes(&w, &e, 20).len(), if running { 20 } else { 0 }, "{kind:?}");
        }
    }
}

/// `HoneyHangProvider` and `ObsidianTearHangProvider`: a hundredth of the
/// weight of hanging water, so they hold still for their hundred ticks.
#[test]
fn honey_and_tears_hang_without_sinking() {
    let w = world();
    let mut system = System::new(4);
    for (kind, ticks, most, least) in [
        (Kind::DrippingWater, 40, 0.05, 0.04),
        (Kind::LavaDrip, 40, 0.05, 0.04),
        (Kind::DrippingHoney, 100, 0.0015, 0.001),
        (Kind::ObsidianTear, 100, 0.0015, 0.001),
    ] {
        let mut p = system.make(kind, HERE, DVec3::ZERO);
        assert_eq!(p.lifetime, ticks);
        for _ in 0..ticks {
            assert!(p.tick(&w));
        }
        let sunk = HERE.y - p.pos.y;
        assert!((least..most).contains(&sunk), "{kind:?}: {sunk}");
    }
}

/// `drip_hang`, `drip_fall` and `drip_land`: water, lava, honey and tears
/// have a sprite for each part of the way down.
#[test]
fn a_drip_changes_shape_as_it_lets_go_and_lands() {
    let mut w = world();
    w.set_block(HERE.floor().as_ivec3() - IVec3::Y, Block::STONE);
    let mut system = System::new(4);
    for (kind, parts) in [
        (Kind::DrippingWater, 2),
        (Kind::WaterDrip, 2),
        (Kind::LavaDrip, 3),
        (Kind::DrippingHoney, 3),
        (Kind::ObsidianTear, 3),
    ] {
        let mut p = system.make(kind, HERE + DVec3::Y * 0.5, DVec3::ZERO);
        let mut seen = vec![p.texture];
        while p.tick(&w) {
            if seen.last() != Some(&p.texture) {
                seen.push(p.texture);
            }
        }
        let want: Vec<Texture> = (0..parts).map(|n| Texture::Cell(sheet::Set::Drip, n)).collect();
        assert_eq!(seen, want, "{kind:?}");
    }
}

/// `WaterDropParticle.Provider` and `SplashParticle.Provider`: each drop
/// thrown up is one of the four splash sprites (`SpriteSet.get(random)`).
#[test]
fn drops_thrown_up_take_one_of_four_sprites() {
    let mut system = System::new(4);
    for kind in [Kind::Splash, Kind::Rain] {
        let mut seen = [0; 4];
        for _ in 0..400 {
            match system.make(kind, HERE, DVec3::ZERO).texture {
                Texture::Cell(sheet::Set::Splash, cell) => seen[usize::from(cell)] += 1,
                other => panic!("{kind:?}: {other:?}"),
            }
        }
        assert!(seen.iter().all(|n| (60..140).contains(n)), "{kind:?}: {seen:?}");
    }
}

/// `WakeParticle.tick`: `sprites.get(life % 4, 4)` of four sprites, `life`
/// counted from 60 as it was before the tick: the last is never shown.
#[test]
fn a_fishs_wake_goes_through_three_sprites() {
    let w = world();
    let mut p = System::new(4).make(Kind::Fishing, HERE, DVec3::ZERO);
    p.lifetime = 12;
    p.age = 0;
    let mut shown = Vec::new();
    for _ in 0..9 {
        assert!(p.tick(&w));
        let Texture::Cell(sheet::Set::Splash, cell) = p.texture else { panic!("{:?}", p.texture) };
        shown.push(cell);
    }
    assert_eq!(shown, [0, 0, 1, 2, 0, 0, 1, 2, 0]);
}

/// Only `FlameParticle` moves through blocks (`FlameParticle.move`); the
/// souls, which rise the same way, are held by a ceiling.
#[test]
fn souls_stop_under_a_ceiling_and_flames_do_not() {
    let mut w = world();
    let cell = HERE.floor().as_ivec3();
    w.set_block(cell + IVec3::Y, Block::STONE);
    let mut system = System::new(4);
    for (kind, held) in [(Kind::Soul, true), (Kind::SculkSoul, true), (Kind::Flame, false), (Kind::SoulFlame, false)] {
        let mut p = system.make(kind, HERE + DVec3::Y * 0.3, DVec3::Y * 0.2);
        p.lifetime = 60;
        for _ in 0..12 {
            p.tick(&w);
        }
        assert_eq!(p.pos.y < f64::from(cell.y + 1), held, "{kind:?}: {}", p.pos);
    }
}

/// `FallAndLandParticle`: `falling_water`, `falling_lava` and
/// `falling_honey` leave a splash or a drop lying where they land.
#[test]
fn falling_drops_leave_something_where_they_land() {
    use crate::event_cues::Cue;
    let mut w = world();
    w.set_block(HERE.floor().as_ivec3() - IVec3::Y, Block::STONE);
    for (kind, ticks, sound) in [
        (Kind::FallingWater, 60, None),
        (Kind::FallingLava, 60, None),
        (Kind::FallingHoney, 60, Some(Cue::BeehiveDrip)),
    ] {
        let mut system = System::new(4);
        let mut p = system.make(kind, HERE + DVec3::Y, DVec3::ZERO);
        p.lifetime = 60;
        system.pool.spawn(p);
        let (mut left, mut heard) = (false, Vec::new());
        for _ in 0..ticks {
            system.tick(&w, Setting::All);
            left |= match kind {
                Kind::FallingWater => system.pool.iter().any(|p| p.style == Kind::Splash),
                _ => system.pool.iter().any(|p| p.motion == Motion::Stationary && p.pos.y < HERE.y + 0.01),
            };
            heard.extend(system.block_sounds.drain(..).map(|s| s.cue));
        }
        assert!(left, "{kind:?}");
        assert_eq!(heard, Vec::from_iter(sound), "{kind:?}");
        assert!(system.drip_sounds.is_empty());
    }
}

/// `ServerExplosion.isSmall` and `HugeExplosionParticle`, whose size the
/// explosion packet halves; and `ClientExplosionTracker`: a puff or a
/// smoke for each cell the blast reached, 512 a tick for all of them, out
/// from the middle and only in air, with every particle shown.
#[test]
fn a_blast_throws_out_smoke_and_puffs() {
    let mut w = world();
    let cell = HERE.floor().as_ivec3();
    for x in 0..32 {
        for z in 0..32 {
            for y in 1..=4 {
                w.set_block(IVec3::new(x, cell.y - y, z), Block::STONE);
            }
        }
    }
    let thrown = |blasts: &[(DVec3, f32, usize)], setting: Setting| {
        let mut system = System::new(4);
        for &(centre, radius, cells) in blasts {
            system.request(super::blast(centre, radius, cells), setting, &w);
        }
        system.tick(&w, setting);
        let first: Vec<Particle> = system.pool.iter().copied().collect();
        system.clear();
        system.tick(&w, setting);
        assert_eq!(system.pool.iter().count(), 0, "once");
        first
    };
    let high = HERE + DVec3::Y * 4.0;
    let out = thrown(&[(high, 3.0, 300)], Setting::All);
    assert_eq!(out.len(), 300);
    let (puffs, smoke) = (count(&out, Kind::Poof), count(&out, Kind::Smoke));
    assert!(puffs + smoke == 300 && (110..190).contains(&puffs), "{puffs} {smoke}");
    for p in &out {
        let from = p.origin - high;
        // `scaling`: puffs start within half the radius.
        let reach = if p.style == Kind::Poof { 1.5 } else { 3.0 };
        assert!(from.length() <= reach + 0.2, "{:?} {from}", p.style);
        assert!(p.velocity.length() > 0.2, "{}", p.velocity);
    }
    let apart = out.iter().filter(|p| (p.origin - high).dot(p.velocity) > 0.0).count();
    assert!(apart > 285, "outward: {apart}");
    assert_eq!(thrown(&[(high, 3.0, 400), (high, 3.0, 9_000)], Setting::All).len(), 512);
    // Half of a blast on the floor has none to start in.
    let floor = thrown(&[(HERE, 3.0, 400)], Setting::All);
    assert!((150..260).contains(&floor.len()), "{}", floor.len());
    for setting in [Setting::Decreased, Setting::Minimal] {
        assert!(thrown(&[(high, 3.0, 300)], setting).is_empty(), "{setting:?}");
    }
    let mut system = System::new(4);
    system.request(super::explosion(HERE, false), Setting::Minimal, &w);
    let small: Vec<f32> = system.pool.iter().filter(|p| p.style == Kind::Explosion).map(|p| p.size).collect();
    assert_eq!(small, [1.0]);
}

/// `AreaEffectCloud.updateParticle`: the motes have `potionContents.getColor`,
/// so a potion in a colour or with effects of its own leaves a cloud of that
/// colour, for the thrower and for a guest.
#[test]
fn a_cloud_gives_off_the_colour_of_its_own_contents() {
    use crate::entity::{Ctx, PlayerId};
    let mut w = world();
    let floor = HERE.floor().as_ivec3() - IVec3::Y;
    w.set_block(floor, Block::STONE);
    let ctx = Ctx::overworld(Vec::new(), 0.0);
    let pink = [255, 0, 255];
    let healing = crate::potion::Potion::from_id("healing").unwrap().colour();
    for (contents, colour) in [
        ("{custom_color:16711935,custom_effects:[{id:\"glowing\"}]}", pink),
        ("{potion:\"healing\",custom_color:16711935}", pink),
        ("{potion:\"healing\"}", healing),
    ] {
        let stack = crate::agent::item_argument::parse(&format!("lingering_potion[potion_contents={contents}]"));
        let mut host = Entities::new(3);
        let (from, down) = (HERE + DVec3::Y, DVec3::NEG_Y);
        host.throw_potion_stack(PlayerId::HOST, &stack.unwrap(), from, down, DVec3::ZERO);
        for _ in 0..20 {
            host.update(0.05, &w, &ctx);
        }
        let mut guest = Entities::new(4);
        guest.apply_replica_extras(&host.replica_extras(HERE, 64.0));
        let want = colour.map(|c| f32::from(c) / 255.0);
        for (who, e) in [("host", &host), ("guest", &guest)] {
            assert_eq!(e.clouds.len(), 1, "{who}: {contents}");
            let motes = motes(&w, e, 20);
            assert!(count(&motes, Kind::Effect) > 20, "{who}: {contents}");
            let wrong = motes.iter().find(|p| p.color[..3] != [1.0; 3] && p.color[..3] != want);
            assert!(wrong.is_none(), "{who}: {contents}: {:?}", wrong.map(|p| p.color));
            assert!(motes.iter().any(|p| p.color[..3] == want), "{who}: {contents}");
        }
    }
}
