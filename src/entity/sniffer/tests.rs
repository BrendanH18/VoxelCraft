use super::*;
use crate::{
    entity::PlayerId,
    world::{chunk::ChunkData, terrain::Generator},
};
use std::sync::Arc;
const P: IVec3 = IVec3::new(12, 145, 12);
fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
    w.set_block(P - IVec3::Y, Block::DIRT);
    w
}
/// R11d: a dirt floor five blocks deep under the sniffer and its head
/// (2.25 blocks ahead), across the loaded chunk.
fn floor(w: &mut World) {
    for x in 0..32 {
        for z in 0..32 {
            for y in P.y - 5..P.y {
                w.set_block(IVec3::new(x, y, z), Block::DIRT);
            }
        }
    }
}
/// A sniffer standing at `P`, facing +X.
fn standing(e: &mut Entities) {
    e.spawn(MobKind::Sniffer, P.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
    let m = e.mobs.last_mut().unwrap();
    m.yaw = 0.0;
    m.on_ground = true;
}
fn ctx() -> Ctx {
    Ctx {
        players: Vec::new(),
        daylight: 1.,
        spawn_light: crate::simulation::lighting::SpawnLight::DAY,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}
#[test]
fn attributes_food_egg_breeding_and_wire_reservation() {
    assert_eq!(MobKind::Sniffer.max_health(), 14.);
    assert_eq!(MobKind::Sniffer.lan_index(), 71);
    assert_eq!(MobKind::from_lan_index(71), Some(MobKind::Sniffer));
    assert_eq!(MobKind::from_name("sniffer"), Some(MobKind::Sniffer));
    assert!(!MobKind::Sniffer.spawns_in(Dimension::Overworld));
    assert!(MobKind::Sniffer.loot().is_empty());
    for seed in [Item::TORCHFLOWER_SEEDS, Item::PITCHER_POD] {
        assert!(MobKind::Chicken.breeding_food(seed));
        assert!(super::super::animals::seeds(seed));
    }
    let mut e = Entities::new(7);
    e.spawn(MobKind::Sniffer, P.as_dvec3());
    e.spawn(MobKind::Sniffer, P.as_dvec3() + DVec3::X);
    for i in 0..2 {
        assert_eq!(e.use_animal(i, Some(Stack::new(Item::TORCHFLOWER_SEEDS, 1)), PlayerId::HOST), Some(true));
    }
    e.ensure_mob_ids();
    let uid = e.mobs[1].uid;
    e.mobs[0].animal.as_mut().unwrap().breed_now = Some(uid);
    e.resolve_breeding();
    assert_eq!(e.mobs.len(), 2);
    assert_eq!(e.items.len(), 1);
    assert_eq!(e.items[0].stack.item, Item::SNIFFER_EGG);
    assert!(e.mobs.iter().all(|m| m.age == 6000));
}
#[test]
fn digging_drops_once_persists_and_remembers_dimension() {
    let mut w = world();
    floor(&mut w);
    let mut e = Entities::new(7);
    standing(&mut e);
    e.mob_loot = false; // Gifts are not death loot in Java.
    let c = ctx();
    let s = e.mobs[0].sniffer.as_mut().unwrap();
    s.start_dig(160);
    s.elapsed = 119;
    s.left = 41;
    e.tick_sniffers(0.05, &mut w, &c);
    assert_eq!(e.items.len(), 1);
    assert!([Item::TORCHFLOWER_SEEDS, Item::PITCHER_POD].contains(&e.items[0].stack.item));
    // `dropSeed`: at the head block's corner, 2.25 ahead.
    let head = IVec3::new(P.x + 2, P.y, P.z);
    assert!(e.items[0].pos.distance(head.as_dvec3()) < 0.6, "{:?}", e.items[0].pos);
    assert!(e.mobs[0].sniffer.as_ref().unwrap().dropped);
    for _ in 0..100 {
        e.tick_sniffers(0.05, &mut w, &c);
    }
    assert_eq!(e.items.len(), 1);
    let s = e.mobs[0].sniffer.as_ref().unwrap();
    // `onDiggingComplete`: the block under its feet (`getOnPos`).
    assert_eq!(s.explored, vec![(Dimension::Overworld, P - IVec3::Y)]);
    assert!(s.cooldown > 9500);
    assert!(s.happy && s.pose == HAPPY, "FeelingHappy follows the rise: {}", s.pose);
    // Java saves `SNIFF_COOLDOWN` and the explored positions only: a loaded
    // sniffer starts idle.
    let saved = super::super::nether::save_mob(&e.mobs[0]);
    let loaded = super::super::nether::load_mob(&saved).unwrap();
    let l = loaded.sniffer.as_ref().unwrap();
    assert_eq!((l.pose, l.digging, l.happy, l.target), (IDLE, false, false, None));
    assert_eq!(l.explored, s.explored);
    assert_eq!(l.cooldown, s.cooldown);
    assert!(!valid(&w, l, P - IVec3::Y, Dimension::Overworld));
    assert!(valid(&w, l, P - IVec3::Y, Dimension::Nether));
}
#[test]
fn a_dig_stops_where_its_head_cant_dig() {
    let mut w = world();
    let mut e = Entities::new(9);
    standing(&mut e);
    let c = ctx();
    // Only the block under its feet is dirt: the head's block isn't
    // diggable, so `Digging.canStillUse` fails and resets the sniffing.
    e.mobs[0].sniffer.as_mut().unwrap().start_dig(160);
    e.tick_sniffers(0.05, &mut w, &c);
    let s = e.mobs[0].sniffer.as_ref().unwrap();
    assert_eq!((s.pose, s.digging, s.cooldown), (IDLE, false, 0));
    // With dirt there, it digs on.
    floor(&mut w);
    let s = e.mobs[0].sniffer.as_mut().unwrap();
    s.start_dig(160);
    for _ in 0..20 {
        e.tick_sniffers(0.05, &mut w, &c);
    }
    assert_eq!(e.mobs[0].sniffer.as_ref().unwrap().pose, DIGGING);
    // A gift needs no air over the dug block (Java navigates to it).
    w.set_block(IVec3::new(P.x + 2, P.y, P.z), Block::TALL_GRASS);
    for _ in 0..20 {
        e.tick_sniffers(0.05, &mut w, &c);
    }
    assert_eq!(e.mobs[0].sniffer.as_ref().unwrap().pose, DIGGING);
}
#[test]
fn a_finished_sniff_searches_then_digs_at_its_head() {
    let mut w = world();
    floor(&mut w);
    let mut e = Entities::new(11);
    standing(&mut e);
    let c = ctx();
    let s = e.mobs[0].sniffer.as_mut().unwrap();
    s.start(SNIFFING, 40);
    s.elapsed = 39;
    e.tick_sniffers(0.05, &mut w, &c);
    let m = &e.mobs[0];
    let s = m.sniffer.as_ref().unwrap();
    assert_eq!(s.pose, IDLE);
    let target = s.target.expect("calculateDigPosition found a spot");
    assert!(diggable(w.get_block(target).unwrap()));
    let walk = m.walking.walk.expect("a walk target at 1.25");
    assert_eq!(walk.speed, 1.25);
    assert_eq!(walk.close, 0);
    // `SNIFF` starts `Searching`.
    e.tick_sniffers(0.05, &mut w, &c);
    assert_eq!(e.mobs[0].sniffer.as_ref().unwrap().pose, SEARCHING);
    // The walk ends (`MoveToTargetSink` erased it): `Searching.stop` sets
    // `SNIFFER_DIGGING` as its head can dig, and `DIG` starts `Digging`.
    e.mobs[0].set_walk(None);
    e.tick_sniffers(0.05, &mut w, &c);
    let s = e.mobs[0].sniffer.as_ref().unwrap();
    assert!(s.digging && s.target.is_none());
    e.tick_sniffers(0.05, &mut w, &c);
    assert_eq!(e.mobs[0].sniffer.as_ref().unwrap().pose, DIGGING);
}
#[test]
fn egg_hatching_boost_timing_scheduled_save_and_snifflet_age() {
    use crate::world::sniffer_egg as egg;
    let mut w = world();
    let mut e = Entities::new(7);
    w.set_block(P - IVec3::Y, crate::world::overworld_blocks::MOSS_BLOCK);
    w.set_block(P, egg::EGG);
    let schedule = w.redstone_to_string();
    let entry = schedule.split('|').find(|s| s.starts_with("t,12,145,12,")).unwrap();
    let delay = entry.split(',').nth(4).unwrap().parse::<u64>().unwrap();
    assert!((4000..4300).contains(&delay));
    for _ in 0..3 {
        w.load_redstone("v1,0,1|t,12,145,12,1,0,0,15120");
        w.tick_redstone();
    }
    e.tick_sniffers(0.05, &mut w, &ctx());
    assert_eq!(e.mobs.len(), 1);
    assert!(e.mobs[0].baby);
    assert_eq!(e.mobs[0].age, -48000);
    let mut restored = Entities::new(7);
    restored.load_nether_mobs(&e.nether_mobs_to_string());
    assert_eq!(restored.mobs.iter().find(|m| m.kind == MobKind::Sniffer).unwrap().age, -48000);
    for hatch in 0..=2 {
        assert_eq!(Block(egg::EGG.0 + hatch).drop(), Some(Item::SNIFFER_EGG));
    }
}
#[test]
fn independent_reference_data_and_look_round_trip() {
    let facts: Value = serde_json::from_str(include_str!("../../../tests/fixtures/java/26.3/sniffers.json")).unwrap();
    assert_eq!(MobKind::Sniffer.max_health(), facts["constants"]["sniffer_health"].as_f64().unwrap() as f32);
    for (name, count) in [("torchflower_crop", 2), ("pitcher_crop", 10), ("pitcher_plant", 2), ("sniffer_egg", 3)] {
        assert_eq!(facts["blockstate_keys"][name].as_array().unwrap().len(), count);
    }
    let mut m = Mob::new(MobKind::Sniffer, DVec3::ZERO, 0.);
    let s = m.sniffer.as_mut().unwrap();
    s.pose = DIGGING;
    s.elapsed = 123;
    assert!((m.shape().height - 1.35).abs() < 1e-6);
    let mut copy = Mob::new(MobKind::Sniffer, DVec3::ZERO, 0.);
    copy.apply_look(&m.look());
    assert_eq!(copy.sniffer.as_ref().unwrap().pose, DIGGING);
    assert_eq!(copy.sniffer.as_ref().unwrap().elapsed, 123);
    assert!(!diggable(crate::world::overworld_blocks::MYCELIUM));
    assert!(!diggable(Block::SAND));
    assert!(!diggable(Block::FARMLAND));
}
#[test]
fn saved_scheduled_cracking_resumes_and_replacement_cancels_hatch() {
    use crate::world::sniffer_egg as egg;
    let mut w = world();
    w.set_block(P, egg::EGG);
    let pending = w.redstone_to_string();
    let entry = pending.split('|').find(|s| s.starts_with("t,12,145,12,")).unwrap();
    let delay = entry.split(',').nth(4).unwrap().parse::<u64>().unwrap();
    assert!((8000..8300).contains(&delay));
    w.load_redstone("v1,0,1|t,12,145,12,2,0,0,15120");
    w.tick_redstone();
    let pending = w.redstone_to_string();
    let mut loaded = world();
    loaded.set_block(P, egg::EGG);
    loaded.load_redstone(&pending);
    loaded.tick_redstone();
    assert_eq!(loaded.get_block(P), Some(Block(15121)));
    assert!(loaded.redstone_to_string().contains("t,12,145,12,"));
    loaded.set_block(P, Block::STONE);
    loaded.load_redstone("v1,0,1|t,12,145,12,1,0,0,15120");
    loaded.tick_redstone();
    // Only the earlier crack: the replaced egg's stale tick adds nothing.
    assert_eq!(loaded.sniffer_egg_events, vec![(P, false)]);
    assert_eq!(loaded.get_block(P), Some(Block::STONE));
}
fn cues(e: &mut Entities) -> Vec<MobSound> {
    e.pending_sounds
        .drain(..)
        .filter_map(|ev| match ev {
            EntityEvent::Sound { sound, .. } => Some(sound),
            _ => None,
        })
        .collect()
}
#[test]
fn digging_cycle_plays_java_cues_and_sprays_the_dug_block() {
    use crate::particles::Request;
    let mut w = world();
    let mut e = Entities::new(7);
    floor(&mut w);
    standing(&mut e);
    let c = ctx();
    let s = e.mobs[0].sniffer.as_mut().unwrap();
    s.start_dig(160);
    w.particles.drain().for_each(drop);
    // R18: the dig's start begins `SnifferSoundInstance` (event 63), which
    // plays on while it digs.
    assert_eq!(e.mobs[0].sniffer_digging_sound(), Some(true));
    for _ in 0..159 {
        e.tick_sniffers(0.05, &mut w, &c);
    }
    assert_eq!(e.mobs[0].sniffer_digging_sound(), Some(false));
    let heard = cues(&mut e);
    let count = |want: MobSound| heard.iter().filter(|&&s| s == want).count();
    assert_eq!(count(MobSound::Sniffer(Cue::DropSeed)), 1);
    assert_eq!(count(MobSound::Sniffer(Cue::Digging)), 0, "an instance, not repeated cues: {heard:?}");
    // Hit sounds every 10 ticks inside the 1.7 s – 6 s particle window.
    assert_eq!(count(MobSound::SnifferDigHit(Block::DIRT)), 8);
    // R11d: 30 particles a tick at the head, as Java sprays them.
    let sprays =
        w.particles.drain().filter(|r| matches!(r, Request::Terrain { block: Block::DIRT, count: 30, .. })).count();
    assert_eq!(sprays, 85);
    for _ in 0..45 {
        e.tick_sniffers(0.05, &mut w, &c);
    }
    let heard = cues(&mut e);
    // `Digging` stops on time, `FinishedDigging` starts on the next brain
    // tick, as in Java; rising stops the digging sound.
    assert_eq!(e.mobs[0].sniffer_digging_sound(), None);
    let at = |want: Cue| heard.iter().position(|&s| s == MobSound::Sniffer(want));
    assert!(at(Cue::DiggingStop).is_some_and(|i| at(Cue::Happy).is_some_and(|j| i < j)), "{heard:?}");
    // Interruptions return to idle silently.
    let s = e.mobs[0].sniffer.as_mut().unwrap();
    s.switch(SNIFFING, 60);
    s.entered = None;
    e.mobs[0].hurt = 0.5;
    e.tick_sniffers(0.05, &mut w, &c);
    assert!(cues(&mut e).is_empty());
}
#[test]
fn egg_crack_hatch_and_plop_cues_with_boost_particles() {
    use crate::{particles::Request, world::sniffer_egg as egg};
    let mut w = world();
    let mut e = Entities::new(7);
    w.set_block(P - IVec3::Y, crate::world::overworld_blocks::MOSS_BLOCK);
    w.particles.drain().for_each(drop);
    w.set_block(P, egg::EGG);
    // v1.1 Track 4: level event 3009's `egg_crack` particles, 3 to 6 a
    // face, 0.55 out from the centre on the face's axis and moving only
    // along the face.
    let specks: Vec<_> = w
        .particles
        .drain()
        .filter_map(|r| match r {
            Request::Burst(b) if b.kind == crate::particles::Kind::EggCrack => Some(b),
            _ => None,
        })
        .collect();
    assert!((18..=36).contains(&specks.len()), "{}", specks.len());
    let centre = P.as_dvec3() + DVec3::splat(0.5);
    for b in &specks {
        let off = b.pos - centre;
        let out = (0..3).filter(|&a| (off[a].abs() - 0.55).abs() < 1e-9).collect::<Vec<_>>();
        assert_eq!(out.len(), 1, "on one face: {off:?}");
        assert_eq!(b.velocity[out[0]], 0.0, "no speed off the face");
        assert!((0..3).all(|a| a == out[0] || off[a].abs() <= 0.5 && b.velocity[a].abs() <= 0.5));
    }
    for _ in 0..3 {
        w.load_redstone("v1,0,1|t,12,145,12,1,0,0,15120");
        w.tick_redstone();
    }
    assert!(w.particles.drain().any(|r| matches!(r, Request::Break { block: Block(egg::LAST), .. })));
    e.tick_sniffers(0.05, &mut w, &ctx());
    let crack = MobSound::Sniffer(Cue::EggCrack);
    assert_eq!(cues(&mut e), vec![crack, crack, MobSound::Sniffer(Cue::EggHatch)]);
    // Without moss, placement is silent and speckless.
    let mut plain = world();
    plain.particles.drain().for_each(drop);
    plain.set_block(P, egg::EGG);
    assert_eq!(plain.particles.drain().filter(|r| matches!(r, Request::Hit { .. } | Request::Burst(_))).count(), 0);
    let mut e = Entities::new(7);
    e.spawn(MobKind::Sniffer, P.as_dvec3());
    e.spawn(MobKind::Sniffer, P.as_dvec3() + DVec3::X);
    for i in 0..2 {
        e.use_animal(i, Some(Stack::new(Item::TORCHFLOWER_SEEDS, 1)), PlayerId::HOST);
    }
    e.ensure_mob_ids();
    e.mobs[0].animal.as_mut().unwrap().breed_now = Some(e.mobs[1].uid);
    cues(&mut e);
    e.resolve_breeding();
    assert!(cues(&mut e).contains(&MobSound::Sniffer(Cue::EggPlop)));
}

#[test]
fn sniffers_float_and_keep_out_of_water_like_java() {
    use crate::entity::path::PathType;
    assert!(MobKind::Sniffer.floats());
    let caps = MobKind::Sniffer.nav_caps(1.9, 1.75);
    for t in [PathType::Water, PathType::OnTopOfPowderSnow, PathType::DamageCautious] {
        assert_eq!(caps.malus.get(t), -1.0, "{t:?}");
    }
}
