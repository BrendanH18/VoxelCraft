//! v1.0 second gap round R13: the villager POI behaviours against Java
//! 26.3's `AcquirePoi`, `GoToPotentialJobSite`, `AssignProfessionFromJobSite`,
//! `YieldJobSite`, `PoiCompetitorScan` and `ValidateNearbyPoi`.
use super::*;
use crate::physics::BlockSource;
use crate::world::terrain::Dimension;
use rustc_hash::FxHashMap;

/// Stone below y 0, air above, and the blocks set.
struct Village {
    blocks: FxHashMap<IVec3, Block>,
}

impl BlockSource for Village {
    fn block(&self, p: IVec3) -> Option<Block> {
        Some(self.blocks.get(&p).copied().unwrap_or(if p.y < 0 { Block::STONE } else { Block::AIR }))
    }
}

impl MobWorld for Village {
    fn loaded(&self, _: IVec3) -> bool {
        true
    }
    fn surface(&self, _: i32, _: i32) -> Option<i32> {
        Some(-1)
    }
    fn exposed(&self, _: IVec3) -> bool {
        true
    }
    fn village_pois(&self, visit: &mut dyn FnMut(IVec3, Block)) {
        let mut pois: Vec<_> = self.blocks.iter().filter(|(_, b)| super::super::villager::is_poi(**b)).collect();
        pois.sort_by_key(|(p, _)| p.to_array());
        for (&p, &b) in pois {
            visit(p, b);
        }
    }
    fn village_homes(&self, _: &mut dyn FnMut(IVec3, IVec3)) {}
}

fn village(blocks: &[(IVec3, Block)]) -> Village {
    Village { blocks: blocks.iter().copied().collect() }
}

fn villager(e: &mut Entities, at: DVec3) -> usize {
    e.spawn(MobKind::Villager, at);
    // R13b: the sensor's list holds uids, as the entity pass gives them.
    e.ensure_mob_ids();
    e.mobs.len() - 1
}

fn v(e: &Entities, i: usize) -> &super::super::villager::Villager {
    e.mobs[i].villager.as_ref().unwrap()
}

/// Ticks the POI pass `n` times, a tick each.
fn run(e: &mut Entities, w: &Village, n: usize) {
    for _ in 0..n {
        e.villager_poi_tick(w, 1);
    }
}

#[test]
fn acquire_poi_waits_for_its_schedule_then_claims_a_reachable_bed() {
    let bed = IVec3::new(3, 0, 0);
    let w = village(&[(bed, Block::BED_HEAD)]);
    let mut e = Entities::new(1);
    let i = villager(&mut e, DVec3::new(0.5, 0.0, 0.5));
    // The first call only schedules (`nextScheduledStart = time + nextInt(20)`).
    run(&mut e, &w, 1);
    assert_eq!(v(&e, i).home, None);
    let next = v(&e, i).acquire[Memory::Home as usize].next_start;
    assert!((1..=20).contains(&(next - 1)), "{next}");
    // It starts within 20 ticks and claims the bed a path reaches.
    run(&mut e, &w, 20);
    assert_eq!(v(&e, i).home, Some(bed));
    assert!(e.claimed_beds.contains(&bed));
    // The next start is 20 to 39 ticks after the run.
    let a = &v(&e, i).acquire[Memory::Home as usize];
    assert!(a.cache.is_empty());
}

#[test]
fn an_occupied_bed_is_not_claimed_and_a_claimed_one_is_given_up_when_another_sleeps_in_it() {
    let bed = IVec3::new(3, 0, 0);
    let w = village(&[(bed, Block::BED_HEAD)]);
    let mut e = Entities::new(2);
    e.player_beds = vec![bed];
    let i = villager(&mut e, DVec3::new(0.5, 0.0, 0.5));
    run(&mut e, &w, 60);
    assert_eq!(v(&e, i).home, None, "`validateBedPoi`: an occupied bed is skipped");
    e.player_beds.clear();
    run(&mut e, &w, 60);
    assert_eq!(v(&e, i).home, Some(bed));
    // `ValidateNearbyPoi` (the rest package's): someone else sleeping in
    // it within 16 blocks.
    e.mobs[i].villager.as_mut().unwrap().activity = super::super::villager::Activity::Rest;
    e.player_beds = vec![bed];
    run(&mut e, &w, 1);
    assert_eq!(v(&e, i).home, None);
}

#[test]
fn an_unreachable_bed_gets_a_jittered_retry_marker() {
    let bed = IVec3::new(6, 0, 0);
    let mut blocks = vec![(bed, Block::BED_HEAD)];
    // A bedrock box around the bed.
    for x in 5..=7 {
        for z in -1..=1 {
            for y in 0..=2 {
                let p = IVec3::new(x, y, z);
                if p != bed {
                    blocks.push((p, Block::BEDROCK));
                }
            }
        }
    }
    let w = village(&blocks);
    let mut e = Entities::new(3);
    let i = villager(&mut e, DVec3::new(0.5, 0.0, 0.5));
    run(&mut e, &w, 21);
    assert_eq!(v(&e, i).home, None);
    let cache = v(&e, i).acquire[Memory::Home as usize].cache.clone();
    assert_eq!(cache.len(), 1);
    let r = cache[0];
    assert_eq!(r.pos, bed);
    assert!((40..80).contains(&r.delay), "{}", r.delay);
    assert_eq!(r.next, r.previous + i64::from(r.delay));
    // Forgotten 400 ticks after the last attempt.
    run(&mut e, &w, 800);
    let cache = &v(&e, i).acquire[Memory::Home as usize].cache;
    assert!(cache.iter().all(|r| e.poi_clock - r.previous < 400 + 40));
}

#[test]
fn a_job_site_is_a_potential_one_until_the_villager_reaches_it() {
    let lectern = IVec3::new(4, 0, 0);
    let w = village(&[(lectern, Block::LECTERN)]);
    let mut e = Entities::new(4);
    let i = villager(&mut e, DVec3::new(0.5, 0.0, 0.5));
    run(&mut e, &w, 40);
    assert_eq!(v(&e, i).potential_job, Some(lectern));
    assert_eq!(v(&e, i).job, None);
    assert_eq!(v(&e, i).profession, Profession::None, "no profession before arriving");
    assert!(e.claimed_jobs.contains(&lectern), "the ticket is taken");
    // `GoToPotentialJobSite` runs in the idle activity.
    assert_eq!(v(&e, i).job_walk.map(|t| t <= JOB_WALK_TICKS), Some(true));
    // Within 2 blocks of the site's centre it becomes the job site.
    e.mobs[i].pos = DVec3::new(3.0, 0.0, 0.5);
    run(&mut e, &w, 1);
    assert_eq!((v(&e, i).job, v(&e, i).potential_job), (Some(lectern), None));
    assert_eq!(v(&e, i).profession, Profession::Librarian);
    // Its trade set is due for the world pass.
    assert_eq!(v(&e, i).trades_due, 1);
}

#[test]
fn the_walk_to_a_potential_job_site_gives_up_after_1200_ticks() {
    let lectern = IVec3::new(4, 0, 0);
    let w = village(&[(lectern, Block::LECTERN)]);
    let mut e = Entities::new(5);
    let i = villager(&mut e, DVec3::new(0.5, 0.0, 0.5));
    run(&mut e, &w, 40);
    assert_eq!(v(&e, i).potential_job, Some(lectern));
    let left = v(&e, i).job_walk.unwrap();
    run(&mut e, &w, left as usize - 1);
    assert_eq!(v(&e, i).potential_job, Some(lectern));
    run(&mut e, &w, 1);
    assert_eq!(v(&e, i).potential_job, None, "`stop` releases it");
    assert!(!e.claimed_jobs.contains(&lectern));
}

#[test]
fn walking_to_a_potential_job_site_waits_for_the_idle_work_or_play_activity() {
    let lectern = IVec3::new(4, 0, 0);
    let w = village(&[(lectern, Block::LECTERN)]);
    let mut e = Entities::new(6);
    let i = villager(&mut e, DVec3::new(0.5, 0.0, 0.5));
    e.mobs[i].villager.as_mut().unwrap().activity = super::super::villager::Activity::Rest;
    run(&mut e, &w, 40);
    assert_eq!(v(&e, i).potential_job, Some(lectern));
    assert_eq!(v(&e, i).job_walk, None);
}

#[test]
fn an_unemployed_villager_yields_its_potential_job_site_to_a_nearby_librarian() {
    let lectern = IVec3::new(4, 0, 0);
    let w = village(&[(lectern, Block::LECTERN)]);
    let mut e = Entities::new(7);
    let a = villager(&mut e, DVec3::new(0.5, 0.0, 0.5));
    let b = villager(&mut e, DVec3::new(0.5, 0.0, 3.5));
    {
        let lib = e.mobs[b].villager.as_mut().unwrap();
        lib.set_profession(Profession::Librarian);
        lib.xp = 5;
    }
    // The librarian has no job site; the unemployed one claims it first.
    e.mobs[a].villager.as_mut().unwrap().potential_job = Some(lectern);
    // R13b: `NearestLivingEntitySensor` scans on this tick.
    e.mobs[a].villager.as_mut().unwrap().sense_in = Some(1);
    run(&mut e, &w, 1);
    assert_eq!(v(&e, a).potential_job, None);
    assert_eq!(v(&e, b).potential_job, Some(lectern));
}

#[test]
fn the_most_experienced_villager_keeps_a_shared_job_site() {
    let lectern = IVec3::new(4, 0, 0);
    let w = village(&[(lectern, Block::LECTERN)]);
    let mut e = Entities::new(8);
    let a = villager(&mut e, DVec3::new(0.5, 0.0, 0.5));
    let b = villager(&mut e, DVec3::new(0.5, 0.0, 3.5));
    for (i, xp) in [(a, 3), (b, 12)] {
        let s = e.mobs[i].villager.as_mut().unwrap();
        s.set_profession(Profession::Librarian);
        s.job = Some(lectern);
        s.xp = xp;
        // R13b: `NearestLivingEntitySensor` scans on this tick.
        s.sense_in = Some(1);
    }
    run(&mut e, &w, 1);
    assert_eq!((v(&e, a).job, v(&e, b).job), (None, Some(lectern)));
}

#[test]
fn a_lost_job_site_resets_only_a_villager_that_never_traded() {
    let w = village(&[]);
    let mut e = Entities::new(9);
    let a = villager(&mut e, DVec3::new(0.5, 0.0, 0.5));
    let b = villager(&mut e, DVec3::new(30.5, 0.0, 0.5));
    for i in [a, b] {
        let job = e.mobs[i].pos.floor().as_ivec3() + IVec3::X;
        let s = e.mobs[i].villager.as_mut().unwrap();
        s.set_profession(Profession::Mason);
        s.job = Some(job);
    }
    e.mobs[b].villager.as_mut().unwrap().xp = 1;
    run(&mut e, &w, 1);
    assert_eq!(v(&e, a).profession, Profession::None);
    assert_eq!(v(&e, b).profession, Profession::Mason);
    assert_eq!(v(&e, b).job, None);
}

#[test]
fn validation_reaches_only_16_blocks_and_this_dimension() {
    let w = village(&[]);
    let mut e = Entities::new(10);
    let i = villager(&mut e, DVec3::new(0.5, 0.0, 0.5));
    let far = IVec3::new(20, 0, 0);
    let near = IVec3::new(3, 0, 0);
    let s = e.mobs[i].villager.as_mut().unwrap();
    s.home = Some(far);
    s.meeting = Some(near);
    s.dims[Memory::Meeting as usize] = Some(Dimension::Nether);
    run(&mut e, &w, 1);
    // Neither block is there, but the bed is too far to check and the bell
    // is in another dimension.
    assert_eq!((v(&e, i).home, v(&e, i).meeting), (Some(far), Some(near)));
    e.mobs[i].pos = DVec3::new(15.5, 0.0, 0.5);
    // The rest package validates the home.
    e.mobs[i].villager.as_mut().unwrap().activity = super::super::villager::Activity::Rest;
    run(&mut e, &w, 1);
    assert_eq!(v(&e, i).home, None);
    assert_eq!(v(&e, i).meeting, Some(near));
    // A memory of another dimension holds no ticket here and blocks
    // `AcquirePoi` (the memory isn't absent).
    assert!(!e.claimed_meetings.contains_key(&near));
}

#[test]
fn meeting_points_take_the_first_bell_in_javas_stream_order() {
    // Two bells the same distance away: the stream reaches the lower chunk
    // row (z) first. (A villager's 16-block follow range bounds the path
    // `AcquirePoi` needs, as in Java.)
    let low = IVec3::new(5, 0, -12);
    let high = IVec3::new(-5, 0, 12);
    let w = village(&[(low, Block::BELL), (high, Block::BELL)]);
    let mut e = Entities::new(11);
    let i = villager(&mut e, DVec3::new(0.5, 0.0, 0.5));
    run(&mut e, &w, 40);
    assert_eq!(v(&e, i).meeting, Some(low));
    assert_eq!(e.claimed_meetings.get(&low), Some(&1));
}

#[test]
fn pois_past_the_follow_range_are_retried_not_claimed() {
    // 20 blocks away: no path within the villager's 16-block follow range.
    let bed = IVec3::new(20, 0, 0);
    let w = village(&[(bed, Block::BED_HEAD)]);
    let mut e = Entities::new(14);
    let i = villager(&mut e, DVec3::new(0.5, 0.0, 0.5));
    run(&mut e, &w, 40);
    assert_eq!(v(&e, i).home, None);
    assert_eq!(v(&e, i).acquire[Memory::Home as usize].cache.len(), 1);
}

#[test]
fn potential_job_sites_and_foreign_memories_survive_a_save() {
    let mut e = Entities::new(12);
    let i = villager(&mut e, DVec3::new(0.5, 0.0, 0.5));
    let s = e.mobs[i].villager.as_mut().unwrap();
    s.potential_job = Some(IVec3::new(4, 0, 0));
    s.home = Some(IVec3::new(9, 64, 9));
    s.dims[Memory::Home as usize] = Some(Dimension::Overworld);
    s.job = Some(IVec3::new(1, 64, 2));
    s.dims[JOB] = Some(Dimension::End);
    let saved = e.villagers_to_string();
    let mut loaded = Entities::new(13);
    loaded.load_villagers(&saved);
    let l = loaded.mobs[0].villager.as_ref().unwrap();
    assert_eq!(l.potential_job, Some(IVec3::new(4, 0, 0)));
    assert_eq!(l.home, Some(IVec3::new(9, 64, 9)));
    assert_eq!(l.dims, [None, Some(Dimension::Overworld), None, Some(Dimension::End)]);
    assert_eq!(l.job, Some(IVec3::new(1, 64, 2)));
}

/// v1.2 Track 6 (MOB-05a): `PoiTypes` registers every state of each job
/// site block (`getBlockStates`), so a lectern holding a book or powered is
/// still the librarian's job site, as are wall and ceiling grindstones,
/// barrels facing up or down, lit smokers and blast furnaces, brewing
/// stands with bottles and composters at every level.
#[test]
fn every_state_of_a_job_site_block_is_its_poi() {
    use crate::world::{block::Facing, mount_states, village_blocks, workstations};
    let states: Vec<(Block, Profession)> = Facing::ALL
        .into_iter()
        .flat_map(|f| {
            [(false, false), (true, false), (false, true), (true, true)]
                .map(|(book, powered)| (workstations::lectern_state(f, book, powered), Profession::Librarian))
        })
        .chain(
            [mount_states::AttachFace::Floor, mount_states::AttachFace::Wall, mount_states::AttachFace::Ceiling]
                .into_iter()
                .flat_map(|a| Facing::ALL.map(|f| (mount_states::grindstone_block(a, f), Profession::Weaponsmith))),
        )
        .chain([
            (village_blocks::BARREL_UP, Profession::Fisherman),
            (village_blocks::BARREL_DOWN, Profession::Fisherman),
            (Block::LIT_SMOKER, Profession::Butcher),
            (Block::LIT_BLAST_FURNACE, Profession::Armorer),
            (Block::SMITHING_TABLE, Profession::Toolsmith),
        ])
        .chain((0..8u8).map(|bits| (crate::world::model_states::brewing_stand(bits), Profession::Cleric)))
        .chain((0..=8u8).map(|level| (crate::world::composter::state(level), Profession::Farmer)))
        // `PoiTypes.CAULDRONS`: empty, water, lava and powder snow.
        .chain((0..8u16).map(|i| (Block(crate::world::utilities::CAULDRON.0 + i), Profession::Leatherworker)))
        .collect();
    assert!(states.len() >= 16 + 12 + 5 + 8 + 9 + 8, "{}", states.len());
    for (b, p) in states {
        assert!(super::super::villager::is_poi(b), "{b:?} ({}) is a POI", b.name());
        assert_eq!(Profession::of(b), Some(p), "{b:?}");
    }
    // A lectern that takes a book keeps its claimed ticket and its librarian.
    let lectern = IVec3::new(4, 0, 0);
    let mut w = village(&[(lectern, Block::LECTERN)]);
    let mut e = Entities::new(21);
    let i = villager(&mut e, DVec3::new(3.0, 0.0, 0.5));
    run(&mut e, &w, 40);
    run(&mut e, &w, 1);
    assert_eq!((v(&e, i).job, v(&e, i).profession), (Some(lectern), Profession::Librarian));
    w.blocks.insert(lectern, workstations::lectern_state(Facing::South, true, true));
    run(&mut e, &w, 200);
    assert_eq!((v(&e, i).job, v(&e, i).profession), (Some(lectern), Profession::Librarian));
    assert!(e.claimed_jobs.contains(&lectern));
}
