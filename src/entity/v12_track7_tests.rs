//! v1.2 Track 7 (UX-02, PRO-07, PLY-03d): attack sounds that wait for the
//! hit, the dragon's cry, splashes, squid ink, and the game rules.
use super::*;
use crate::event_cues::Cue;
use glam::DVec3;

/// `Mob.doHurtTarget`: `playAttackSound` only after `hurtServer` said the
/// hit landed. A mob's bite on a mob that the hurt cooldown refuses (the
/// same damage again within 10 ticks) is silent.
#[test]
fn attack_sounds_on_mobs_wait_for_the_hit_to_land() {
    let mut e = Entities::new(3);
    e.spawn(MobKind::Zombie, DVec3::new(0.5, 0.0, 0.5));
    e.ensure_mob_ids();
    let target = e.mobs[0].uid;
    let bite = MobSound::Event(Cue::PandaBite);
    let strike = |e: &mut Entities| {
        let mut events = vec![
            EntityEvent::MobHit { target, attacker: 999, damage: 2.0, knockback: DVec3::ZERO, melee: false },
            EntityEvent::AttackSound { attacker: 999, target: nether::Foe::Mob(target), sound: bite, pos: DVec3::ZERO },
        ];
        e.resolve_mob_hits(&mut events);
        assert!(!events.iter().any(|ev| matches!(ev, EntityEvent::AttackSound { .. })), "resolved here");
        events.iter().filter(|ev| matches!(ev, EntityEvent::Sound { sound, .. } if *sound == bite)).count()
    };
    assert_eq!(strike(&mut e), 1, "the first bite lands and sounds");
    assert_eq!(strike(&mut e), 0, "the hurt cooldown refuses the same bite: no sound");
    // A sound for a player's hit goes on to the game, which resolves it.
    let mut events = vec![EntityEvent::AttackSound {
        attacker: 1,
        target: nether::Foe::Player(PlayerId::HOST),
        sound: bite,
        pos: DVec3::ZERO,
    }];
    e.resolve_mob_hits(&mut events);
    assert!(matches!(events[..], [EntityEvent::AttackSound { .. }]));
}

/// `EnderDragon.hurt` plays its hurt cry as the blow lands: a hit made
/// during an update (an arrow's, a blast's) sounds in that update's events
/// (`Entities::dragon_cries` at its end), once.
#[test]
fn the_dragons_cry_sounds_in_the_update_its_hit_landed() {
    let mut e = Entities::new(5);
    let id = e.wild_dragons.spawn(DVec3::new(0.0, 100.0, 0.0), 0.0);
    assert!(e.strike_blow(dragon::Hit::Wild(id, dragon::Part::Head), dragon::Blow::melee(10.0)));
    let mut events = Vec::new();
    e.dragon_cries(&mut events);
    let cries = |events: &[EntityEvent]| {
        events
            .iter()
            .filter(|ev| {
                matches!(ev, EntityEvent::Sound { sound: MobSound::EventWith(Cue::EnderDragonHurt, 5000, _), .. })
            })
            .count()
    };
    assert_eq!(cries(&events), 1);
    events.clear();
    e.dragon_cries(&mut events);
    assert_eq!(cries(&events), 0, "each cry once");
}

fn no_players() -> Ctx {
    Ctx {
        spawn_light: crate::simulation::lighting::SpawnLight::DAY,
        players: Vec::new(),
        daylight: 1.0,
        spawning: false,
        raining: false,
        dimension: crate::world::terrain::Dimension::Overworld,
    }
}

/// A pool of water three deep over stone, 9 × 9 round the origin.
fn pool() -> crate::physics::test_util::Grid {
    let mut g = crate::physics::test_util::Grid::flat(0);
    for x in -4..=4 {
        for z in -4..=4 {
            for y in 0..3 {
                g.set(glam::IVec3::new(x, y, z), crate::world::block::Block::WATER);
            }
        }
    }
    g
}

/// The splash sounds and the bubble and splash particles of `kind` dropped
/// into the pool from `y` (or put in it at y 1).
fn splashes(kind: MobKind, y: f64) -> (Vec<MobSound>, usize, usize) {
    let w = pool();
    let mut e = Entities::new(11);
    e.spawn(kind, DVec3::new(0.5, y, 0.5));
    e.ensure_mob_ids();
    let mut sounds = Vec::new();
    let (mut bubbles, mut drops) = (0, 0);
    // An onlooker (mobs move only with a player about).
    let ctx = Ctx { players: vec![Target::new(PlayerId::HOST, DVec3::new(3.5, 3.0, 3.5), false)], ..no_players() };
    for _ in 0..40 {
        for ev in e.update(0.05, &w, &ctx) {
            if let EntityEvent::Sound { sound, .. } = ev
                && matches!(
                    sound,
                    MobSound::Splash { .. }
                        | MobSound::EventWith(Cue::HostileSplash | Cue::DolphinSplash | Cue::AxolotlSplash, ..)
                )
            {
                sounds.push(sound);
            }
        }
        for r in e.particles.drain() {
            if let crate::particles::Request::Burst(b) = r {
                match b.kind {
                    crate::particles::Kind::Bubble => bubbles += 1,
                    crate::particles::Kind::Splash => drops += 1,
                    _ => {}
                }
            }
        }
    }
    (sounds, bubbles, drops)
}

/// `Entity.doWaterSplashEffect` for every mob: a zombie (a `Monster`)
/// splashes with `HOSTILE_SPLASH` when slow or `GENERIC_SPLASH` in its
/// `HOSTILE` category when fast, a cow with `GENERIC_SPLASH`, each with
/// `1 + width × 20` bubbles and splashes (a zombie's 0.6: 13); a mob that
/// starts in the water makes none (`firstTick`).
#[test]
fn every_mob_splashes_into_water() {
    let (sounds, bubbles, drops) = splashes(MobKind::Zombie, 8.0);
    assert!(!sounds.is_empty(), "the zombie splashed");
    assert!(
        matches!(sounds[0], MobSound::EventWith(Cue::HostileSplash, ..) | MobSound::Splash { hostile: true, .. }),
        "{sounds:?}"
    );
    assert_eq!((bubbles % 13, drops % 13, bubbles == drops), (0, 0, true), "13 of each a splash");
    let (sounds, ..) = splashes(MobKind::Cow, 8.0);
    assert!(
        !sounds.is_empty() && sounds.iter().all(|s| matches!(s, MobSound::Splash { hostile: false, .. })),
        "{sounds:?}"
    );
    let (sounds, bubbles, _) = splashes(MobKind::Zombie, 1.0);
    assert!(sounds.is_empty() && bubbles == 0, "already in the water: {sounds:?}");
}

/// `Squid.hurtServer`: a hit by a living attacker `spawnInk`s: 30 ink
/// particles (the glow squid's own) that override the limiter, each sent
/// with its motion (offset × 0.1: 0.03 to 0.25 a tick along the body's
/// downward axis); a hit with no attacker inks nothing.
#[test]
fn hurt_squid_squirt_their_ink() {
    for (kind, ink) in
        [(MobKind::Squid, crate::particles::Kind::SquidInk), (MobKind::GlowSquid, crate::particles::Kind::GlowSquidInk)]
    {
        let mut e = Entities::new(4);
        e.spawn(kind, DVec3::new(0.5, 60.0, 0.5));
        e.ensure_mob_ids();
        let mut rng = Rng::new(2);
        e.mobs[0].damage(1.0, None, &mut rng);
        e.squid_ink();
        assert_eq!(e.particles.drain().count(), 0, "no attacker, no ink");
        e.mobs[0].damage(2.0, Some(DVec3::X), &mut rng);
        e.squid_ink();
        let bursts: Vec<_> = e
            .particles
            .drain()
            .filter_map(|r| if let crate::particles::Request::Burst(b) = r { Some(b) } else { None })
            .collect();
        assert_eq!(bursts.len(), 30);
        for b in &bursts {
            assert!(b.kind == ink && b.forced && b.count == 1);
            let speed = b.velocity.length();
            assert!((0.03 - 1e-9..=0.25).contains(&speed), "{speed}");
        }
        e.squid_ink();
        assert_eq!(e.particles.drain().count(), 0, "once a hit");
    }
}

/// PLY-03d: `LivingEntity.pushEntities`' cramming for players: a player
/// meeting `maxEntityCramming` or more pushable entities takes cramming
/// damage one tick in four; one fewer, or the rule at 0, never; a
/// spectator never.
#[test]
fn players_are_crammed_over_the_rule() {
    let at = DVec3::new(0.5, 0.0, 0.5);
    let crammed = |mobs: usize, rule: i32, spectator: bool| {
        let mut e = Entities::new(8);
        for _ in 0..mobs {
            e.spawn(MobKind::Chicken, at);
        }
        e.ensure_mob_ids();
        e.max_entity_cramming = rule;
        let mut player = Target::new(PlayerId::HOST, at, true);
        player.spectator = spectator;
        let ctx = Ctx { players: vec![player], ..no_players() };
        let mut events = Vec::new();
        for _ in 0..200 {
            e.cram_players(0.05, &ctx, &mut events);
        }
        events.iter().filter(|ev| matches!(ev, EntityEvent::PlayerCrammed { player: PlayerId::HOST })).count()
    };
    let hits = crammed(24, 24, false);
    assert!((30..=70).contains(&hits), "about one tick in four: {hits}");
    assert_eq!(crammed(23, 24, false), 0, "under the limit");
    assert_eq!(crammed(24, 0, false), 0, "0 turns it off");
    assert_eq!(crammed(30, 24, true), 0, "spectators aren't crammed");
    assert!(crammed(5, 5, false) > 0, "the rule's own limit");
}

/// PLY-03d: `SnowGolem.aiStep` leaves snow at its feet only under
/// `mobGriefing`, from itself (`block_place`), where snow can stand.
#[test]
fn snow_golems_leave_snow_only_under_mob_griefing() {
    let w = crate::physics::test_util::Grid::flat(0);
    for griefing in [true, false] {
        let mut e = Entities::new(6);
        e.spawn(MobKind::SnowGolem, DVec3::new(0.5, 0.0, 0.5));
        e.ensure_mob_ids();
        e.villager_griefing = griefing;
        let uid = e.mobs[0].uid;
        let mut events = Vec::new();
        e.tick_animal_lifecycle(0.05, &w, &no_players(), &mut events);
        let snow: Vec<_> = events
            .iter()
            .filter_map(|ev| match *ev {
                EntityEvent::AnimalBlock { cell, from: crate::world::block::Block::AIR, to, by }
                    if to == crate::world::overworld_blocks::snow_layer(1) =>
                {
                    Some((cell, by))
                }
                _ => None,
            })
            .collect();
        if griefing {
            assert!(
                !snow.is_empty() && snow.iter().all(|&(c, by)| c == glam::IVec3::ZERO && by == Some(uid)),
                "{snow:?}"
            );
        } else {
            assert!(snow.is_empty());
        }
    }
}

/// PLY-03d: `TurtleEggBlock.canDestroyEgg`: a mob walking on turtle eggs
/// cracks them (1 in 100 a tick) only under `mobGriefing`; a bat or turtle
/// never.
#[test]
fn mobs_trample_turtle_eggs_only_under_mob_griefing() {
    let mut w = crate::physics::test_util::Grid::flat(0);
    let eggs = crate::world::overworld_blocks::turtle_eggs_stage(4, 0);
    w.set(glam::IVec3::ZERO, eggs);
    let trampled = |kind: MobKind, griefing: bool| {
        let mut e = Entities::new(12);
        e.spawn(kind, DVec3::new(0.5, 0.0, 0.5));
        e.ensure_mob_ids();
        e.villager_griefing = griefing;
        e.mobs[0].on_ground = true;
        let mut events = Vec::new();
        for _ in 0..2000 {
            e.tick_animal_lifecycle(0.05, &w, &no_players(), &mut events);
        }
        events.iter().filter(|ev| matches!(ev, EntityEvent::AnimalBlock { from, .. } if *from == eggs)).count()
    };
    assert!(trampled(MobKind::Zombie, true) > 0);
    assert_eq!(trampled(MobKind::Zombie, false), 0);
    assert_eq!(trampled(MobKind::Turtle, true), 0);
    assert_eq!(trampled(MobKind::Bat, true), 0);
}

/// PLY-03d: `TamableAnimal.die`: a tamed wolf's death message (its last
/// hit's, naming its killer as Java does) goes to its owner, once; a wild
/// wolf's goes nowhere.
#[test]
fn a_pets_death_is_told_to_its_owner() {
    use crate::simulation::damage::Cause;
    for tamed in [true, false] {
        let mut e = Entities::new(21);
        e.spawn(MobKind::Zombie, DVec3::new(3.5, 0.0, 0.5));
        e.spawn(MobKind::Wolf, DVec3::new(0.5, 0.0, 0.5));
        e.ensure_mob_ids();
        let zombie = e.mobs[0].uid;
        if tamed {
            e.mobs[1].animal.as_mut().unwrap().owner = Some(PlayerId::HOST);
        }
        let mut rng = Rng::new(1);
        e.mobs[1].hit_cause = Some(Cause::mob("was slain by a zombie").by(Some(trident::Owner::Mob(zombie))));
        e.mobs[1].damage(100.0, Some(DVec3::X), &mut rng);
        assert!(e.mobs[1].dying.is_some());
        e.tell_pet_deaths();
        e.tell_pet_deaths();
        if tamed {
            assert_eq!(e.pet_deaths.len(), 1, "once");
            let d = &e.pet_deaths[0];
            assert_eq!(
                (d.owner, d.name.as_str(), d.death.as_deref()),
                (PlayerId::HOST, "Wolf", Some("was slain by Zombie"))
            );
            assert_eq!(d.pending.as_ref().map(|p| p.owner), Some(trident::Owner::Mob(zombie)));
        } else {
            assert!(e.pet_deaths.is_empty());
        }
    }
}

/// UX-03c: `Minecraft.startUseItem`'s `itemUsed`: an item used in the air
/// dips the hand whatever it left; a block use only when the hand still
/// holds something whose count changed (or in creative); an entity use
/// never.
#[test]
fn item_uses_dip_the_hand_as_javas_start_use_item() {
    use crate::inventory::Stack;
    use crate::session::interact::Used;
    let blocks = |n: u8| Some(Stack::new(crate::item::Item::from_block(crate::world::block::Block::STONE), n));
    let pearl = Used::PearlThrown { from: DVec3::ZERO };
    assert!(pearl.dips_hand(Some(Stack::new(crate::item::Item::ENDER_PEARL, 1)), None, false), "the last pearl too");
    let placed = Used::Placed(crate::session::placement::Outcome::WaterEvaporated {
        player: PlayerId::HOST,
        cell: glam::IVec3::ZERO,
    });
    assert!(placed.dips_hand(blocks(5), blocks(4), false));
    assert!(!placed.dips_hand(blocks(1), None, false), "the hand emptied");
    assert!(!placed.dips_hand(blocks(5), blocks(5), false), "nothing spent");
    assert!(placed.dips_hand(blocks(5), blocks(5), true), "infinite materials");
    assert!(!Used::Animal.dips_hand(blocks(5), blocks(4), false), "entity uses never");
}

/// UX-02: `IllusionerRenderer`: an invisible illusioner is drawn as four
/// images at its illusion offsets; a hit shuffles them (on its last hurt
/// tick, `hurtTime == 1`) to new offsets up to 3 blocks across and 1 up,
/// gliding there over 3 ticks; a visible one is drawn once.
#[test]
fn invisible_illusioners_show_their_images() {
    use crate::simulation::effects::Effect;
    let w = crate::physics::test_util::Grid::flat(0);
    let mut e = Entities::new(30);
    e.spawn(MobKind::Illusioner, DVec3::new(0.5, 0.0, 0.5));
    e.ensure_mob_ids();
    assert_eq!(model::illusioner_images(&e.mobs[0], 1.0).iter().flatten().count(), 1, "visible: once");
    e.mobs[0].effects.add(Effect::Invisibility, 0, 2400);
    let mut rng = Rng::new(3);
    e.mobs[0].damage(1.0, Some(DVec3::X), &mut rng);
    let mut moved = false;
    for _ in 0..12 {
        e.update(0.05, &w, &no_players());
        if let Some(s) = e.mobs[0].illusion.as_deref()
            && s.offsets[1].iter().any(|o| *o != DVec3::ZERO)
        {
            moved = true;
            for o in s.offsets[1] {
                assert!(o.x.abs() <= 3.0 && o.z.abs() <= 3.0 && (0.0..=1.0).contains(&o.y), "{o}");
                assert_eq!((o.x * 2.0).fract(), 0.0, "half blocks");
            }
        }
    }
    assert!(moved, "the hit shuffled the images");
    for _ in 0..5 {
        e.update(0.05, &w, &no_players());
    }
    let images: Vec<_> = model::illusioner_images(&e.mobs[0], 1.0).into_iter().flatten().collect();
    assert_eq!(images.len(), 4);
    // Settled: each image at its offset, give or take its wobble.
    let s = e.mobs[0].illusion.as_deref().unwrap();
    assert_eq!(s.ticks, 0);
    for (image, o) in images.iter().zip(s.offsets[1]) {
        assert!((*image - o).abs().max_element() <= 0.025 + 1e-9);
    }
    // Moving: three ticks from the old offsets to the new.
    let moving = mob::Illusion { ticks: 3, offsets: [[DVec3::ZERO; 4], [DVec3::X * 2.0; 4]], shuffled: false };
    assert_eq!(moving.offsets(0.0)[0], DVec3::ZERO);
    assert!((moving.offsets(1.0)[0].x - 2.0 * (1.0 - (2.0f64 / 3.0).powf(0.25))).abs() < 1e-9);
}

/// v1.3 Track 3 (UX-02): shuffling an invisible illusioner emits 16 cloud
/// particles (`Illusioner.aiStep`).
#[test]
fn illusioner_shuffle_emits_sixteen_cloud_particles() {
    let w = crate::physics::test_util::Grid::flat(0);
    let mut e = Entities::new(47);
    e.spawn(MobKind::Illusioner, DVec3::new(0.5, 2.0, 0.5));
    e.mobs[0].effects.add(crate::simulation::effects::Effect::Invisibility, 0, 200);
    e.mobs[0].hurt = 0.06;
    while e.particles.pop().is_some() {}
    e.update(0.05, &w, &no_players());
    let clouds: usize = std::iter::from_fn(|| e.particles.pop())
        .filter_map(|r| match r {
            crate::particles::Request::Burst(b) if b.kind == crate::particles::Kind::Cloud => {
                Some(usize::from(b.count))
            }
            _ => None,
        })
        .sum();
    assert_eq!(clouds, 16);
}

/// v1.3 Track 3 (UX-02): flying mobs with custom movement (phantoms, vexes,
/// withers) also update `in_water` and emit splash sound & particles when
/// entering water.
#[test]
fn flying_mobs_splash_when_entering_water() {
    for kind in [MobKind::Phantom, MobKind::Vex, MobKind::Wither] {
        let mut w = crate::physics::test_util::Grid::flat(0);
        for x in -2..=2 {
            for z in -2..=2 {
                w.set(IVec3::new(x, 2, z), Block::WATER);
            }
        }
        let mut e = Entities::new(50);
        e.spawn(kind, DVec3::new(0.5, 5.0, 0.5));
        // First tick arms `splash_ready` in air.
        e.update(0.05, &w, &no_players());
        assert!(!e.mobs[0].in_water, "{kind:?} starts dry");
        while e.particles.pop().is_some() {}
        // Move into water on the next tick.
        e.mobs[0].pos = DVec3::new(0.5, 2.2, 0.5);
        e.mobs[0].vel = DVec3::new(0.0, -4.0, 0.0);
        let events = e.update(0.05, &w, &no_players());
        assert!(e.mobs[0].in_water, "{kind:?} is now in water");
        assert!(
            events.iter().any(|ev| matches!(
                ev,
                EntityEvent::Sound { sound: MobSound::Splash { .. } | MobSound::EventWith(Cue::HostileSplash, ..), .. }
            )),
            "{kind:?} splash sound"
        );
        assert!(
            std::iter::from_fn(|| e.particles.pop())
                .any(|r| matches!(r, crate::particles::Request::Burst(b) if b.kind == crate::particles::Kind::Splash)),
            "{kind:?} splash particles"
        );
    }
}

/// PRO-07 & UX-03c: every Java 26.3 model with its own `*_lefthand` display
/// (`trident_in_hand`, `trident_throwing`, `handheld`, `handheld_rod`,
/// `handheld_mace`, `bow`, `crossbow`, `shield`, `goat_horn`, `brush`,
/// `spear_in_hand`, and the block models) uses it; models without one
/// (`generated`) fall back to the right hand's.
#[test]
fn the_tridents_left_hand_uses_its_own_display() {
    use crate::content::item_display::{
        BLOCK, BOW, BRUSH, CROSSBOW, Context, GENERATED, GOAT_HORN, HANDHELD, MACE, ROD, SHIELD, SPEAR_IN_HAND, STAIRS,
        TRIDENT_IN_HAND, TRIDENT_THROWING, Transform, left_hand,
    };
    let (first, third) = (Context::FirstPersonRightHand, Context::ThirdPersonRightHand);
    let t = |r: [f32; 3], p: [f32; 3], s: f32| Transform::new(r, p, s);
    assert_eq!(left_hand(&TRIDENT_IN_HAND, third), t([0.0, 60.0, 0.0], [3.0, 17.0, 12.0], 1.0));
    assert_eq!(left_hand(&TRIDENT_IN_HAND, first), t([0.0, 90.0, -25.0], [13.0, 17.0, 1.0], 1.0));
    assert_eq!(left_hand(&TRIDENT_THROWING, third), t([0.0, 90.0, 180.0], [8.0, -17.0, -7.0], 1.0));
    assert_eq!(left_hand(&TRIDENT_THROWING, first), t([0.0, 90.0, -25.0], [13.0, 17.0, 1.0], 1.0));
    assert_eq!(left_hand(&HANDHELD, first), t([0.0, 90.0, -25.0], [1.13, 3.2, 1.13], 0.68));
    assert_eq!(left_hand(&HANDHELD, third), t([0.0, 90.0, -55.0], [0.0, 4.0, 0.5], 0.85));
    assert_eq!(left_hand(&ROD, third), t([0.0, -90.0, -55.0], [0.0, 4.0, 2.5], 0.85));
    assert_eq!(left_hand(&MACE, third), t([0.0, 90.0, -55.0], [0.0, 4.0, 1.0], 1.0));
    assert_eq!(left_hand(&BOW, third), t([-80.0, -280.0, 40.0], [-1.0, -2.0, 2.5], 0.9));
    assert_eq!(left_hand(&CROSSBOW, first), t([-90.0, 0.0, 35.0], [1.13, 3.2, 1.13], 0.68));
    assert_eq!(left_hand(&CROSSBOW, third), t([-90.0, 0.0, 30.0], [2.0, 0.1, -3.0], 0.9));
    assert_eq!(left_hand(&SHIELD, first), t([0.0, 180.0, 5.0], [10.0, 0.0, -10.0], 1.25));
    assert_eq!(left_hand(&SHIELD, third), t([0.0, 90.0, 0.0], [10.0, 6.0, 12.0], 1.0));
    assert_eq!(left_hand(&GOAT_HORN, third), t([0.0, 0.0, 0.0], [0.0, 3.0, 1.0], 0.55));
    assert_eq!(left_hand(&BRUSH, first), t([55.0, -85.0, 0.0], [8.0, 0.5, -5.5], 1.0));
    assert_eq!(left_hand(&BRUSH, third), t([0.0, 0.0, -45.0], [0.0, 4.0, 0.0], 0.9));
    // v1.14 Track 7: Java's transforms, half as thick as they are wide, on
    // the icon turned half round, which puts its point where the point of
    // Java's in-hand texture is.
    let java = |r: [f32; 3], p: [f32; 3], s: f32| Transform::scaled(r, p, [s, s, s / 2.0]);
    let turned = glam::Mat4::from_rotation_y(std::f32::consts::PI);
    for (ours, java) in [
        (SPEAR_IN_HAND.transform(first), java([-20.0, 90.0, -35.0], [3.13, 2.0, 0.13], 1.36)),
        (SPEAR_IN_HAND.transform(third), java([5.0, 270.0, -40.0], [0.0, 2.0, 2.0], 1.7)),
        (left_hand(&SPEAR_IN_HAND, first), java([-20.0, -90.0, 35.0], [3.13, 2.0, 0.13], 1.36)),
        (left_hand(&SPEAR_IN_HAND, third), java([5.0, -270.0, 40.0], [0.0, 2.0, 2.0], 1.7)),
    ] {
        assert!(ours.matrix().abs_diff_eq(java.matrix() * turned, 1e-5), "{ours:?}");
    }
    assert_eq!(left_hand(&BLOCK, first), t([0.0, 225.0, 0.0], [0.0, 0.0, 0.0], 0.4));
    assert_eq!(left_hand(&BLOCK, third), BLOCK.transform(third));
    assert_eq!(left_hand(&STAIRS, third), t([75.0, -135.0, 0.0], [0.0, 2.5, 0.0], 0.375));
    assert_eq!(left_hand(&GENERATED, third), GENERATED.transform(third));
    assert_eq!(left_hand(&GENERATED, first), GENERATED.transform(first));
}
