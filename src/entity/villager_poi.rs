//! v1.0 second gap round R13: the villager brain's point-of-interest
//! behaviours from `VillagerGoalPackages.getCorePackage`, run every tick:
//!
//! - `ValidateNearbyPoi` for the job site and potential job site (core),
//!   the home (rest activity) and the meeting point (meet activity), only
//!   within 16 blocks of the villager and for a memory of this dimension,
//!   including the occupied-bed check;
//! - `ResetProfession`, `AssignProfessionFromJobSite` (within 2 blocks of
//!   the potential job site), `GoToPotentialJobSite` (1200 ticks at most in
//!   the idle, work and play activities, then the site is released),
//!   `YieldJobSite` and `PoiCompetitorScan`;
//! - `AcquirePoi` for the potential job site, the home (any age, a bed
//!   that isn't occupied) and the meeting point (adults): each instance
//!   starts `nextInt(20)` ticks after it is first asked and then every
//!   `20 + nextInt(20)`, takes the five closest free POIs within 48 blocks
//!   (Java's stream order for ties) that its jittered retry markers allow,
//!   and claims the one a path reaches; when none is reached each
//!   candidate gets a `JitteredLinearRetry` (40 to 80 ticks more each
//!   attempt, at most 400, forgotten 400 ticks after the last).
//!
//! POI tickets are the villagers' memories: a bed, job site or potential
//! job site is taken while a villager here (or stored with its chunk)
//! remembers it, and a bell has 32 tickets. None of the behaviour state is
//! saved, as Java saves none.
use glam::{DVec3, IVec3};

use super::villager::{MEETING_TICKETS, Profession, block_dist_sqr, poi_stream_order};
use super::{Entities, MobKind, MobWorld, Rng};
use crate::particles::{Kind, about_body};
use crate::physics::Shape;
use crate::world::block::Block;

/// A POI's place in Java's stream ([`poi_stream_order`]).
type StreamOrder = (i32, i32, i32, u32, [i32; 3]);

/// `AcquirePoi.SCAN_RANGE`.
const SCAN_RANGE: i32 = 48;
/// `AcquirePoi`'s batch.
const BATCH: usize = 5;
/// `ValidateNearbyPoi.MAX_DISTANCE`.
const VALIDATE_DISTANCE: f64 = 16.0;
/// `GoToPotentialJobSite.TICKS_UNTIL_TIMEOUT`.
const JOB_WALK_TICKS: i32 = 1200;
/// `NearestLivingEntitySensor`'s box: 16 blocks each way.
const NEARBY: f64 = 16.0;

/// The index of the job site's dimension in [`super::villager::Villager`]'s
/// `dims` (the other three are [`Memory`]'s).
pub(crate) const JOB: usize = 3;

/// The memories `AcquirePoi` fills, in the core package's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Memory {
    PotentialJob = 0,
    Home = 1,
    Meeting = 2,
}

/// R13b: a POI ticket a villager in another dimension holds here (Java's
/// tickets stay with the `PoiManager` of the memory's dimension until the
/// memory is forgotten): the kind (0 home, 1 job site or potential job site,
/// 2 meeting point) and the POI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AwayClaim {
    pub kind: u8,
    pub pos: IVec3,
}

/// R13b: the memories of villager `v` that belong to another dimension, as
/// the tickets they hold there.
pub(crate) fn away_claims(
    v: &super::villager::Villager,
) -> impl Iterator<Item = (crate::world::terrain::Dimension, AwayClaim)> + '_ {
    let memories = [
        (Memory::PotentialJob as usize, v.potential_job, 1),
        (Memory::Home as usize, v.home, 0),
        (Memory::Meeting as usize, v.meeting, 2),
        (JOB, v.job, 1),
    ];
    memories.into_iter().filter_map(move |(k, pos, kind)| Some((v.dims[k]?, AwayClaim { kind, pos: pos? })))
}

/// `AcquirePoi.JitteredLinearRetry`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Retry {
    pos: IVec3,
    previous: i64,
    next: i64,
    delay: i32,
}

impl Retry {
    fn new(pos: IVec3, rng: &mut Rng, now: i64) -> Self {
        let mut r = Self { pos, previous: 0, next: 0, delay: 0 };
        r.mark(rng, now);
        r
    }
    /// `markAttempt`: the delay grows by `nextInt(40) + 40`, to 400 at most.
    fn mark(&mut self, rng: &mut Rng, now: i64) {
        self.previous = now;
        self.delay = (self.delay + rng.next_int(40) as i32 + 40).min(400);
        self.next = now + i64::from(self.delay);
    }
}

/// One `AcquirePoi` instance: `nextScheduledStart` and `batchCache`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Acquire {
    next_start: i64,
    cache: Vec<Retry>,
}

/// `BlockPos.closerToCenterThan`.
fn closer_to_centre(block: IVec3, pos: DVec3, d: f64) -> bool {
    (block.as_dvec3() + 0.5).distance_squared(pos) < d * d
}

/// The job site type a block is (`PoiTypes` of the professions).
fn job_type(b: Block) -> Option<Profession> {
    Profession::of(b)
}

/// `VillagerProfession.acquirableJobSite`: any job site for the
/// unemployed, none for nitwits, the profession's own otherwise.
fn acquirable(profession: Profession, site: Profession) -> bool {
    match profession {
        Profession::None => true,
        Profession::Nitwit => false,
        p => p == site,
    }
}

impl Entities {
    /// The core package's POI behaviours for every villager, once per
    /// village pass call; `ticks` is how many game ticks the call stands
    /// for (one in play).
    pub(super) fn villager_poi_tick<W: MobWorld + ?Sized>(&mut self, world: &W, ticks: i64) {
        self.poi_clock += ticks.max(1);
        let now = self.poi_clock;
        self.mob_index.rebuild(&self.mobs);
        self.rebuild_poi_claims();
        let occupied: Vec<IVec3> = self
            .mobs
            .iter()
            .filter(|m| m.alive() && m.kind == MobKind::Villager)
            .filter_map(|m| m.villager.as_ref().filter(|v| v.sleeping).and_then(|v| v.home))
            .chain(self.player_beds.iter().copied())
            .collect();
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if !m.alive() || m.kind != MobKind::Villager || m.villager.is_none() {
                continue;
            }
            if !world.entity_ticking(m.pos.floor().as_ivec3()) {
                continue;
            }
            // `WorkAtPoi.start` (the work package's `RunOne` started it, v1.0
            // gap Track 2f): the villager restocks when `shouldRestock`
            // allows, on the tick the behaviour starts.
            let (game_time, day) = (self.game_time, self.village_day);
            let m = &mut self.mobs[i];
            let v = m.villager.as_mut().unwrap();
            if std::mem::take(&mut m.walking.work_due)
                && v.activity == super::villager::Activity::Work
                && !v.fleeing
                && !v.sleeping
            {
                // R13b: `shouldRestock` is the first `getOffers` of a new
                // profession's villager.
                if v.restock_reads_offers(game_time, day) {
                    self.read_offers(i);
                }
                self.mobs[i].villager.as_mut().unwrap().restock(game_time, day);
            }
            // The brain starts its behaviours in priority order, then ticks
            // the running ones: `ValidateNearbyPoi` (0), `PoiCompetitorScan`
            // (2), `AcquirePoi` for the job site (6), `GoToPotentialJobSite`'s
            // start (7), `YieldJobSite` (8), `AcquirePoi` for the home and
            // meeting point, `AssignProfessionFromJobSite` and
            // `ResetProfession` (10); then the walk's tick and timeout.
            // R13b: the brain's sensors tick before its behaviours.
            self.sense_nearest_living(i, ticks);
            self.validate_pois(world, i, &occupied);
            self.compete_for_job_site(world, i);
            self.acquire_poi(world, i, Memory::PotentialJob, now, &occupied);
            self.start_job_walk(i);
            self.yield_job_site(world, i);
            self.acquire_poi(world, i, Memory::Home, now, &occupied);
            self.acquire_poi(world, i, Memory::Meeting, now, &occupied);
            self.reset_and_assign(world, i);
            self.walk_to_potential_job(i, ticks);
        }
    }

    /// A level whose villagers hold tickets elsewhere needs to report them
    /// even if it has no chunks to tick. Check the two optional markers
    /// written by `villagers_to_string` and `stored_index_to_string` so startup
    /// needn't deserialize every level's mobs to decide which levels to open.
    pub fn has_saved_away_claims(props: &std::collections::BTreeMap<String, String>) -> bool {
        props.get("villagers").is_some_and(|v| v.contains("\"memory_dims\":"))
            || props.get("stored_index").is_some_and(|index| index.split('|').any(|entry| entry.starts_with('A')))
    }

    /// R13b: the tickets this level's villagers (loaded and stored) hold in
    /// other dimensions, for the game to hand to those levels.
    pub fn away_claims(&self) -> Vec<(crate::world::terrain::Dimension, AwayClaim)> {
        let mut out: Vec<_> = self
            .mobs
            .iter()
            .filter(|m| m.alive() && m.kind == MobKind::Villager)
            .filter_map(|m| m.villager.as_deref())
            .flat_map(away_claims)
            .collect();
        out.extend(self.storage.away_claims());
        out
    }

    /// R13b: the tickets villagers in other dimensions hold on this level's
    /// POIs (`away_claims` of the other levels); they count as claims here.
    pub fn set_foreign_claims(&mut self, claims: impl IntoIterator<Item = AwayClaim>) {
        self.foreign_claims.clear();
        self.foreign_claims.extend(claims);
    }

    /// Every remembered POI of this dimension holds a ticket (stored
    /// villagers' through the storage index; R13b: villagers' in other
    /// dimensions through [`Entities::set_foreign_claims`]).
    pub(super) fn rebuild_poi_claims(&mut self) {
        self.claimed_beds.clear();
        self.claimed_jobs.clear();
        self.claimed_meetings.clear();
        for c in &self.foreign_claims {
            match c.kind {
                0 => {
                    self.claimed_beds.insert(c.pos);
                }
                1 => {
                    self.claimed_jobs.insert(c.pos);
                }
                _ => *self.claimed_meetings.entry(c.pos).or_default() += 1,
            }
        }
        for m in &self.mobs {
            if !m.alive() || m.kind != MobKind::Villager {
                continue;
            }
            let Some(v) = &m.villager else { continue };
            if let Some(p) = v.home.filter(|_| v.local(Memory::Home)) {
                self.claimed_beds.insert(p);
            }
            if let Some(p) = v.job.filter(|_| v.job_local()) {
                self.claimed_jobs.insert(p);
            }
            if let Some(p) = v.potential_job.filter(|_| v.local(Memory::PotentialJob)) {
                self.claimed_jobs.insert(p);
            }
            if let Some(p) = v.meeting.filter(|_| v.local(Memory::Meeting)) {
                *self.claimed_meetings.entry(p).or_default() += 1;
            }
        }
    }

    // Combine the live and cross-dimension tickets from rebuild_poi_claims
    // with stored villagers' tickets, looking up only the POI being tested.
    pub(super) fn bed_claimed(&self, p: IVec3) -> bool {
        self.claimed_beds.contains(&p) || self.storage.claims_bed(p)
    }

    pub(super) fn job_claimed(&self, p: IVec3) -> bool {
        self.claimed_jobs.contains(&p) || self.storage.claims_job(p)
    }

    pub(super) fn meeting_claims(&self, p: IVec3) -> u32 {
        u32::from(self.claimed_meetings.get(&p).copied().unwrap_or(0)) + self.storage.meeting_claims(p)
    }

    /// `ValidateNearbyPoi` for each memory: a POI of this dimension within
    /// 16 blocks that is gone (or of the wrong type) is forgotten, and so
    /// is a home bed someone else sleeps in while this villager doesn't.
    fn validate_pois<W: MobWorld + ?Sized>(&mut self, world: &W, i: usize, occupied: &[IVec3]) {
        let m = &mut self.mobs[i];
        let pos = m.pos;
        let v = m.villager.as_mut().unwrap();
        let near = |p: IVec3| closer_to_centre(p, pos, VALIDATE_DISTANCE) && world.loaded(p);
        if let Some(p) = v.job
            && v.job_local()
            && near(p)
            && world.block(p).and_then(job_type) != Some(v.profession)
        {
            v.job = None;
            self.claimed_jobs.remove(&p);
        }
        if let Some(p) = v.potential_job
            && v.local(Memory::PotentialJob)
            && near(p)
            && !world.block(p).and_then(job_type).is_some_and(|t| acquirable(v.profession, t))
        {
            v.potential_job = None;
            self.claimed_jobs.remove(&p);
        }
        use super::villager::Activity;
        // The rest package validates the home (3), the meet package the
        // meeting point (3).
        if let Some(p) = v.home
            && v.activity == Activity::Rest
            && v.local(Memory::Home)
            && near(p)
        {
            let bed = world.block(p).filter(|b| b.is_bed_head());
            let taken = bed.is_some_and(super::villager::sleepable) && !v.sleeping && occupied.contains(&p);
            if bed.is_none() || taken {
                v.home = None;
                self.claimed_beds.remove(&p);
            }
        }
        if let Some(p) = v.meeting
            && v.activity == Activity::Meet
            && v.local(Memory::Meeting)
            && near(p)
            && world.block(p).is_none_or(|b| b.base() != Block::BELL)
        {
            v.meeting = None;
            if let Some(n) = self.claimed_meetings.get_mut(&p) {
                *n = n.saturating_sub(1);
            }
        }
    }

    /// `ResetProfession` (no job site, a profession, never traded: back to
    /// none) and `AssignProfessionFromJobSite` (within 2 blocks of the
    /// potential job site's centre it becomes the job site, with entity
    /// event 14, and an unemployed villager takes the site's profession).
    fn reset_and_assign<W: MobWorld + ?Sized>(&mut self, world: &W, i: usize) {
        let m = &mut self.mobs[i];
        let pos = m.pos;
        let height = m.shape().height;
        let v = m.villager.as_mut().unwrap();
        let reset = |v: &mut super::villager::Villager| {
            if v.job.is_none()
                && !matches!(v.profession, Profession::None | Profession::Nitwit)
                && v.xp == 0
                && v.level <= 1
            {
                v.set_profession(Profession::None);
            }
        };
        let Some(p) = v.potential_job.filter(|&p| closer_to_centre(p, pos, 2.0)) else {
            reset(v);
            return;
        };
        v.potential_job = None;
        v.job_walk = None;
        v.job = Some(p);
        v.dims[JOB] = v.dims[Memory::PotentialJob as usize].take();
        if v.profession == Profession::None
            && let Some(site) = world.block(p).and_then(job_type)
        {
            v.set_profession(site);
        }
        reset(v);
        self.happy_villager(pos, height);
    }

    /// `GoToPotentialJobSite`: starts in the idle, work or play activity
    /// with a potential job site, walks to it, and after 1200 ticks gives
    /// it up (`stop` releases it).
    fn walk_to_potential_job(&mut self, i: usize, ticks: i64) {
        let v = self.mobs[i].villager.as_mut().unwrap();
        if v.potential_job.is_none() {
            v.job_walk = None;
            return;
        }
        if let Some(left) = &mut v.job_walk {
            *left -= ticks as i32;
            if *left <= 0 {
                v.job_walk = None;
                if let Some(p) = v.potential_job.take() {
                    self.claimed_jobs.remove(&p);
                }
            }
        }
    }

    /// `GoToPotentialJobSite`'s start: with a potential job site, in the
    /// idle, work or play activity.
    fn start_job_walk(&mut self, i: usize) {
        use super::villager::{Activity, RaidActivity};
        let v = self.mobs[i].villager.as_mut().unwrap();
        if v.potential_job.is_some()
            && v.job_walk.is_none()
            && matches!(v.activity, Activity::Idle | Activity::Work | Activity::Play)
            && !v.fleeing
            && v.raid_activity == RaidActivity::None
        {
            v.job_walk = Some(JOB_WALK_TICKS);
        }
    }

    /// R13b: `NearestLivingEntitySensor`'s tick for villager `i`: its first
    /// scan comes `nextInt(20)` ticks after the sensor starts, then one
    /// every 20 ticks: the living entities whose boxes meet its box grown by
    /// 16 each way, nearest first (the villagers among them, which is all
    /// its readers here use).
    pub(super) fn sense_nearest_living(&mut self, i: usize, ticks: i64) {
        let first = self.rng.next_int(20) as i32;
        let v = self.mobs[i].villager.as_mut().unwrap();
        let left = v.sense_in.get_or_insert(first);
        *left -= ticks as i32;
        if *left > 0 {
            return;
        }
        *left = 20;
        let m = &self.mobs[i];
        let (pos, (lo, hi)) = (m.pos, m.aabb());
        let (lo, hi) = (lo - DVec3::splat(NEARBY), hi + DVec3::splat(NEARBY));
        let mut near: Vec<(f64, u32)> = Vec::new();
        self.mob_index.visit(pos, NEARBY + 4.0, |j| {
            let o = &self.mobs[j];
            let (a, b) = o.aabb();
            if j != i
                && o.alive()
                && o.kind == MobKind::Villager
                && o.villager.is_some()
                && a.cmplt(hi).all()
                && b.cmpgt(lo).all()
            {
                near.push((o.pos.distance_squared(pos), o.uid));
            }
        });
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.mobs[i].villager.as_mut().unwrap().nearest_living = near.into_iter().map(|(_, u)| u).collect();
    }

    /// Villagers of villager `i`'s `NEAREST_LIVING_ENTITIES` (R13b: the
    /// sensor's last scan) still alive, nearest first.
    fn nearby_villagers(&self, i: usize) -> Vec<usize> {
        let v = self.mobs[i].villager.as_ref().unwrap();
        v.nearest_living
            .iter()
            .filter_map(|&u| self.mobs.iter().position(|o| o.uid == u))
            .filter(|&j| j != i && self.mobs[j].alive() && self.mobs[j].villager.is_some())
            .collect()
    }

    /// `YieldJobSite`: an unemployed adult with a potential job site gives
    /// it to the nearest villager whose profession works it and who has no
    /// job site and can reach it (or already has it as its job site).
    fn yield_job_site<W: MobWorld + ?Sized>(&mut self, world: &W, i: usize) {
        let m = &self.mobs[i];
        let v = m.villager.as_ref().unwrap();
        if m.age < 0 || v.profession != Profession::None || v.job.is_some() {
            return;
        }
        let Some(p) = v.potential_job.filter(|_| v.local(Memory::PotentialJob)) else { return };
        let Some(site) = world.block(p).and_then(job_type) else { return };
        let taker = self.nearby_villagers(i).into_iter().find(|&j| {
            let o = &self.mobs[j];
            let ov = o.villager.as_ref().unwrap();
            ov.potential_job.is_none()
                && ov.profession == site
                && match ov.job {
                    None => {
                        let start = super::path::Start { pos: o.pos, on_ground: o.on_ground, in_water: o.in_water };
                        super::path::find_path(world, &o.caps(false), start, &[p], 1).is_some_and(|path| path.reached)
                    }
                    Some(job) => job == p,
                }
        });
        let Some(j) = taker else { return };
        let v = self.mobs[i].villager.as_mut().unwrap();
        v.potential_job = None;
        v.job_walk = None;
        v.goal = None;
        let o = self.mobs[j].villager.as_mut().unwrap();
        if o.job.is_none() {
            o.potential_job = Some(p);
            o.dims[Memory::PotentialJob as usize] = None;
        }
    }

    /// `PoiCompetitorScan`: of the villagers nearby whose job site is this
    /// villager's and whose profession works it, the one with the most
    /// experience keeps it (`selectWinner`: the later one on a tie).
    fn compete_for_job_site<W: MobWorld + ?Sized>(&mut self, world: &W, i: usize) {
        let v = self.mobs[i].villager.as_ref().unwrap();
        let Some(p) = v.job.filter(|_| v.job_local()) else { return };
        let Some(site) = world.block(p).and_then(job_type) else { return };
        let rivals: Vec<usize> = self
            .nearby_villagers(i)
            .into_iter()
            .filter(|&j| {
                let o = self.mobs[j].villager.as_ref().unwrap();
                o.job == Some(p) && o.profession == site
            })
            .collect();
        let mut winner = i;
        for j in rivals {
            let (wx, jx) =
                (self.mobs[winner].villager.as_ref().unwrap().xp, self.mobs[j].villager.as_ref().unwrap().xp);
            let loser = if wx > jx { j } else { std::mem::replace(&mut winner, j) };
            self.mobs[loser].villager.as_mut().unwrap().job = None;
        }
    }

    /// One `AcquirePoi` instance for `memory`.
    fn acquire_poi<W: MobWorld + ?Sized>(&mut self, world: &W, i: usize, memory: Memory, now: i64, occupied: &[IVec3]) {
        let m = &self.mobs[i];
        let v = m.villager.as_ref().unwrap();
        let adult = m.age >= 0;
        let wanted = match memory {
            Memory::PotentialJob => adult && v.job.is_none() && v.potential_job.is_none(),
            Memory::Home => v.home.is_none(),
            Memory::Meeting => adult && v.meeting.is_none(),
        };
        if !wanted {
            return;
        }
        let profession = v.profession;
        let from = m.pos.floor().as_ivec3();
        let k = memory as usize;
        {
            let a = &mut self.mobs[i].villager.as_mut().unwrap().acquire[k];
            if a.next_start == 0 {
                a.next_start = now + i64::from(self.rng.next_int(20));
                return;
            }
            if now < a.next_start {
                return;
            }
            a.next_start = now + 20 + i64::from(self.rng.next_int(20));
            a.cache.retain(|r| now - r.previous < 400);
        }
        // `findAllClosestFirstWithType(type, cacheTest, pos, 48, HAS_SPACE)`.
        let mut all: Vec<(IVec3, Block)> = Vec::new();
        world.village_pois(&mut |p, b| {
            let fits = match memory {
                Memory::Home => b.is_bed_head() && super::villager::sleepable(b),
                Memory::Meeting => b.base() == Block::BELL,
                Memory::PotentialJob => job_type(b).is_some_and(|t| acquirable(profession, t)),
            };
            if fits {
                all.push((p, b));
            }
        });
        let same = |a: Block, b: Block| match memory {
            Memory::PotentialJob => job_type(a) == job_type(b),
            _ => true,
        };
        let section = |p: IVec3| p.div_euclid(IVec3::splat(16));
        let mut found: Vec<(i64, StreamOrder, IVec3)> = Vec::new();
        for &(p, b) in &all {
            if (p.x - from.x).abs() > SCAN_RANGE
                || (p.z - from.z).abs() > SCAN_RANGE
                || block_dist_sqr(p, from) > i64::from(SCAN_RANGE * SCAN_RANGE)
            {
                continue;
            }
            let free = match memory {
                Memory::Home => !self.bed_claimed(p),
                Memory::Meeting => self.meeting_claims(p) < u32::from(MEETING_TICKETS),
                Memory::PotentialJob => !self.job_claimed(p),
            };
            if !free {
                continue;
            }
            // `cacheTest`: a retry marker passes only when due, and marks it.
            let cache = &mut self.mobs[i].villager.as_mut().unwrap().acquire[k].cache;
            if let Some(r) = cache.iter_mut().find(|r| r.pos == p) {
                if now < r.next {
                    continue;
                }
                r.mark(&mut self.rng, now);
            }
            let in_section = all.iter().filter(|(q, c)| section(*q) == section(p) && same(*c, b)).count();
            found.push((block_dist_sqr(p, from), poi_stream_order(from, SCAN_RANGE, p, in_section), p));
        }
        found.sort_by_key(|&(d, order, _)| (d, order));
        // `.limit(5).filter(validPoi)`: a bed must not be occupied.
        let batch: Vec<IVec3> = found
            .into_iter()
            .take(BATCH)
            .map(|(_, _, p)| p)
            .filter(|p| memory != Memory::Home || !occupied.contains(p))
            .collect();
        if batch.is_empty() {
            return;
        }
        // `findPathToPois`: one path to any of them, within the types'
        // largest `validRange` (6 for a bell, 1 for a bed or job site).
        let reach = if memory == Memory::Meeting { 6 } else { 1 };
        let m = &self.mobs[i];
        let start = super::path::Start { pos: m.pos, on_ground: m.on_ground, in_water: m.in_water };
        let path = super::path::find_path(world, &m.caps(false), start, &batch, reach);
        match path.filter(|p| p.reached).map(|p| p.target).filter(|t| batch.contains(t)) {
            Some(target) => {
                let (pos, height) = (self.mobs[i].pos, self.mobs[i].shape().height);
                let v = self.mobs[i].villager.as_mut().unwrap();
                v.dims[k] = None;
                match memory {
                    Memory::Home => {
                        v.home = Some(target);
                        self.claimed_beds.insert(target);
                    }
                    Memory::Meeting => {
                        v.meeting = Some(target);
                        *self.claimed_meetings.entry(target).or_default() += 1;
                    }
                    Memory::PotentialJob => {
                        v.potential_job = Some(target);
                        self.claimed_jobs.insert(target);
                    }
                }
                v.acquire[k].cache.clear();
                // Home and meeting point: entity event 14.
                if memory != Memory::PotentialJob {
                    self.happy_villager(pos, height);
                }
            }
            None => {
                for p in batch {
                    let cache = &mut self.mobs[i].villager.as_mut().unwrap().acquire[k].cache;
                    if !cache.iter().any(|r| r.pos == p) {
                        cache.push(Retry::new(p, &mut self.rng, now));
                    }
                }
            }
        }
    }

    /// Entity event 14: `addParticlesAroundSelf(HAPPY_VILLAGER)`, five
    /// particles around the villager, a block up.
    fn happy_villager(&mut self, pos: DVec3, height: f64) {
        let shape = Shape { height, ..MobKind::Villager.shape() };
        self.particles.push(about_body(Kind::HappyVillager, pos, shape, 5, 1.0));
    }
}

#[cfg(test)]
mod tests;
