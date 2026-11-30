//! v1.0 second gap round R13b: villagers draw their offers when Java's
//! `getOffers` first reads them, `NearestLivingEntitySensor`'s 20-tick
//! scans, the bed and closest-home batches, `GoToClosestVillage`'s
//! section scores, tickets held from another dimension, the gaze lock and
//! the bone meal in the hand.
use super::*;
use crate::world::loot::RandomSequences;

fn plain(id: &str) -> Offer {
    trades::TRADES
        .iter()
        .map(|(_, _, d)| d)
        .find(|d| d.id == id)
        .unwrap()
        .offer(&mut crate::enchant::JavaRandom::new(0), "plains")
        .unwrap()
}

fn offers(e: &Entities, i: usize) -> Vec<Offer> {
    e.mobs[i].villager.as_ref().unwrap().offers.iter().flatten().copied().collect()
}

/// Three new farmers draw from the world's `trade_set/farmer/level_1`
/// sequence in the order their offers are first read (Java's lazy
/// `getOffers`), not in the entity list's order; one never read stays due
/// through a save and draws next when it is. The picks are Java's for
/// world seed 0 (`R13Trades.java`, R13's record).
#[test]
fn offers_are_drawn_when_java_first_reads_them() {
    let java = [
        ["carrot_emerald", "beetroot_emerald"],
        ["emerald_bread", "beetroot_emerald"],
        ["emerald_bread", "potato_emerald"],
    ];
    let want = |n: usize| -> Vec<Offer> { java[n].iter().map(|p| plain(&format!("farmer/1/{p}"))).collect() };
    let mut e = Entities::new(3);
    for x in 0..3 {
        e.spawn(MobKind::Villager, DVec3::new(f64::from(x) * 3.0, 0.0, 0.0));
        e.mobs[x as usize].villager.as_mut().unwrap().set_profession(Profession::Farmer);
    }
    // Without the world's sequences a read only asks for them.
    e.read_offers(2);
    assert!(offers(&e, 2).is_empty());
    assert!(e.mobs[2].villager.as_ref().unwrap().offers_wanted);
    e.mobs[2].villager.as_mut().unwrap().offers_wanted = false;
    e.trade_sequences = Some((RandomSequences::default(), 0));
    e.read_offers(2);
    e.read_offers(0);
    assert_eq!(offers(&e, 2), want(0), "the first read takes the first draw");
    assert_eq!(offers(&e, 0), want(1));
    assert!(offers(&e, 1).is_empty(), "never read: still due");
    // A save in between: the sequence and the due offers come back.
    let (sequences, _) = e.trade_sequences.take().unwrap();
    let saved = e.villagers_to_string();
    let mut back = Entities::new(4);
    back.load_villagers(&saved);
    assert_eq!(back.mobs[1].villager.as_ref().unwrap().trades_due, 1);
    back.trade_sequences = Some((RandomSequences::load(&sequences.serialize()).unwrap(), 0));
    back.read_offers(1);
    assert_eq!(offers(&back, 1), want(2));
    // A second read draws nothing more.
    back.read_offers(1);
    assert_eq!(offers(&back, 1), want(2));
}

/// `NearestLivingEntitySensor`: the first scan comes within 20 ticks, then
/// one every 20; between scans the list stands, so a villager that came
/// near isn't in it until the next.
#[test]
fn the_nearest_living_list_is_rescanned_every_twenty_ticks() {
    let mut e = Entities::new(5);
    e.spawn(MobKind::Villager, DVec3::ZERO);
    e.spawn(MobKind::Villager, DVec3::new(3.0, 0.0, 0.0));
    e.ensure_mob_ids();
    e.mob_index.rebuild(&e.mobs);
    let mut first = None;
    for t in 1..=20 {
        e.sense_nearest_living(0, 1);
        if !e.mobs[0].villager.as_ref().unwrap().nearest_living.is_empty() {
            first = Some(t);
            break;
        }
    }
    assert!(first.is_some(), "the first scan comes within 20 ticks");
    let uid = e.mobs[1].uid;
    assert_eq!(e.mobs[0].villager.as_ref().unwrap().nearest_living, vec![uid]);
    e.spawn(MobKind::Villager, DVec3::new(0.0, 0.0, 2.0));
    e.ensure_mob_ids();
    e.mob_index.rebuild(&e.mobs);
    let near = e.mobs[2].uid;
    for _ in 0..19 {
        e.sense_nearest_living(0, 1);
        assert_eq!(e.mobs[0].villager.as_ref().unwrap().nearest_living, vec![uid], "no scan yet");
    }
    e.sense_nearest_living(0, 1);
    assert_eq!(e.mobs[0].villager.as_ref().unwrap().nearest_living, vec![near, uid], "nearest first");
}

/// `NearestBedSensor`'s and `SetClosestHomeAsWalkTarget`'s batch: four
/// homes at most from the stream, each cached for 40 ticks after the
/// update; the fifth and later count but aren't taken.
#[test]
fn home_batches_take_four_uncached_homes_and_cache_them() {
    let stream: Vec<IVec3> = (0..7).map(|x| IVec3::new(x, 64, 0)).collect();
    let mut cache = vec![(stream[1], 100)];
    let (batch, tried) = home_batch(&stream, &mut cache, 70);
    assert_eq!(batch, vec![stream[0], stream[2], stream[3], stream[4]]);
    assert_eq!(tried, 6, "every uncached home counts");
    assert_eq!(cache.len(), 5);
    assert!(cache[1..].iter().all(|&(_, t)| t == 110));
    let (batch, tried) = home_batch(&stream, &mut cache, 80);
    assert_eq!((batch, tried), (vec![stream[5], stream[6]], 2));
}

/// The homes `getInRange` streams: only those within the radius, in Java's
/// chunk order (x fastest from the square's low corner).
#[test]
fn homes_in_range_follow_javas_chunk_order() {
    struct Beds(Vec<IVec3>);
    impl crate::physics::BlockSource for Beds {
        fn block(&self, _: IVec3) -> Option<Block> {
            None
        }
    }
    impl MobWorld for Beds {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            None
        }
        fn exposed(&self, _: IVec3) -> bool {
            true
        }
        fn village_pois(&self, visit: &mut dyn FnMut(IVec3, Block)) {
            for &p in &self.0 {
                visit(p, Block::BED_HEAD);
            }
        }
    }
    let beds = Beds(vec![IVec3::new(20, 64, 0), IVec3::new(-20, 64, 0), IVec3::new(0, 64, -20), IVec3::new(60, 64, 0)]);
    let got = homes_in_range(&beds, IVec3::new(0, 64, 0), 48);
    assert_eq!(got, vec![IVec3::new(0, 64, -20), IVec3::new(-20, 64, 0), IVec3::new(20, 64, 0)]);
}

/// `sectionsToVillage` around a section, as `GoToClosestVillage` scores
/// its spots, matches the section-by-section search.
#[test]
fn the_village_distance_grid_matches_sections_to_village() {
    let mut v = super::super::raid::VillageSections::default();
    v.insert(IVec3::new(40, 64, 8));
    v.insert(IVec3::new(-30, 70, 100));
    let base = IVec3::new(0, 4, 1);
    let grid = v.distance_grid(base);
    for (i, d) in grid.iter().enumerate() {
        let c = base + IVec3::new(i as i32 % 5 - 2, i as i32 / 5 % 5 - 2, i as i32 / 25 - 2);
        assert_eq!(i32::from(*d), v.sections_to_village(c * 16), "section {c}");
    }
}

/// R13b: a villager in the Nether still holds its Overworld home's ticket
/// there: no Overworld villager takes the bed while it remembers it.
#[test]
fn a_home_remembered_from_another_dimension_stays_taken() {
    let mut e = Entities::new(6);
    e.spawn(MobKind::Villager, DVec3::new(0.5, 0.0, 0.5));
    let bed = IVec3::new(2, 0, 0);
    let mut away = Entities::new(7);
    away.dimension = crate::world::terrain::Dimension::Nether;
    away.spawn(MobKind::Villager, DVec3::new(9.5, 0.0, 9.5));
    {
        let v = away.mobs[0].villager.as_mut().unwrap();
        v.home = Some(bed);
        v.dims[super::super::villager_poi::Memory::Home as usize] = Some(crate::world::terrain::Dimension::Overworld);
    }
    let claims = away.away_claims();
    assert_eq!(claims.len(), 1);
    e.set_foreign_claims(claims.iter().map(|(_, c)| *c));
    e.rebuild_poi_claims();
    assert!(e.claimed_beds.contains(&bed));
}

/// `lockGazeAndWalkToEachOther`: the partner's look and walk are set as the
/// locking villager's tick ends.
#[test]
fn a_trading_partner_takes_the_gaze_lock_at_once() {
    let mut e = Entities::new(8);
    e.spawn(MobKind::Villager, DVec3::ZERO);
    e.spawn(MobKind::Villager, DVec3::new(3.0, 0.0, 0.0));
    e.ensure_mob_ids();
    let b = e.mobs[1].uid;
    e.mobs[0].walking.lock_with = Some(b);
    e.apply_gaze_lock(0);
    assert!(e.mobs[0].walking.lock_with.is_none());
    let w = e.mobs[1].walking.walk.expect("the partner walks to it");
    assert_eq!(w.close, 2);
}
