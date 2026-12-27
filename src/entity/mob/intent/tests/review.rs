//! What the review of the merged v1.13 branch found (2026-12-22).

use std::sync::Arc;

use glam::IVec2;

use super::*;
use crate::world::World;
use crate::world::terrain::Generator;

/// `docs/mods.md`: an intent ends when the mob leaves, also when it waits in
/// memory with its chunk (one that loads again before its record is
/// written).
#[test]
fn a_mob_that_left_with_its_chunk_is_its_own_again() {
    let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
    let columns: Vec<IVec2> = (-1..=2).flat_map(|x| (-1..=1).map(move |z| IVec2::new(x, z))).collect();
    for &c in &columns {
        w.load_test_column(c, 64);
    }
    let mut e = Entities::new(6);
    e.spawn(MobKind::Zombie, DVec3::new(80.5, 65.0, 8.5));
    (e.mobs[0].persistent, e.mobs[0].on_ground) = (true, true);
    name_all(&mut e);
    let id = e.mobs[0].uuid;
    let player = |x: f64| Ctx::overworld(vec![Target::new(PlayerId::HOST, DVec3::new(x, 65.0, 8.5), true)], 0.0);
    e.sync_chunk_entities(&mut w);
    e.set_mob_intent(id, Intent::Attack { target: Who::Player(PlayerId::HOST), speed: 1.0 }).unwrap();
    for _ in 0..10 {
        e.update(0.05, &w, &player(84.5));
        e.sync_chunk_entities(&mut w);
    }
    for c in columns.iter().filter(|c| c.x == 2) {
        w.unload_test_column(*c);
    }
    for _ in 0..10 {
        e.sync_chunk_entities(&mut w);
        e.update(0.05, &w, &player(10.5));
    }
    assert!(e.mobs.is_empty(), "it is away");
    for c in columns.iter().filter(|c| c.x == 2) {
        w.load_test_column(*c, 64);
    }
    e.sync_chunk_entities(&mut w);
    assert_eq!(e.mobs.len(), 1);
    let mut hits = Vec::new();
    for tick in 0..400 {
        let events = e.update(0.05, &w, &player(10.5));
        if events.iter().any(|ev| matches!(ev, EntityEvent::PlayerHit { .. })) {
            hits.push((tick, e.mobs[0].pos.x));
        }
    }
    assert!(hits.is_empty(), "it hits a player 70 blocks away: {hits:?}");
    assert_eq!(e.mob_intent(id), None);
}
